//! A paired device acts only for its routed account. The control database
//! holds relationships and grants; only the grantor's workspace supplies bots.

mod snapshot;

use std::marker::PhantomData;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::de::value::MapAccessDeserializer;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::PgConnection;

use super::database::valid_id;
use super::directory::{self, Writer};
use crate::http::{self, AppState};
use crate::{Fault, api, people};

const MAX_ROOM_BOTS: usize = 8;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Request {
        username: String,
    },
    Accept {
        user: String,
    },
    Reject {
        user: String,
    },
    Remove {
        user: String,
    },
    Block {
        user: String,
    },
    Unblock {
        user: String,
    },
    Grant {
        user: String,
        bot_ids: Vec<i64>,
    },
    Share {
        user: String,
        sharing: Vec<Object<Grant>>,
    },
    Chat {
        members: Vec<Object<Member>>,
        #[serde(deserialize_with = "Option::deserialize")]
        bot_id: Option<i64>,
        #[serde(default, deserialize_with = "nonempty")]
        bot_ids: Vec<i64>,
        title: String,
        #[serde(default, deserialize_with = "explicit_true")]
        direct: bool,
        #[serde(default, deserialize_with = "explicit_true")]
        fresh: bool,
        #[serde(default, deserialize_with = "api::optional_object")]
        share: Option<ChatShare>,
        #[serde(default, deserialize_with = "nonempty")]
        shares: Vec<Object<BotShare>>,
    },
    Suggest {
        members: Vec<Object<Seat>>,
    },
    Roster {
        room: String,
    },
    Expand {
        room: String,
        known: Vec<Object<Seat>>,
        members: Vec<Object<Seat>>,
        grants: Vec<Object<RoomGrant>>,
        history: bool,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Seat {
    user: String,
    bot_ids: Vec<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoomGrant {
    bot_id: i64,
    users: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChatShare {
    users: Vec<String>,
    rules: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BotShare {
    bot_id: i64,
    users: Vec<String>,
    rules: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    bot_id: i64,
    allow_bots: bool,
    rules: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Member {
    user: String,
    #[serde(deserialize_with = "Option::deserialize")]
    bot_id: Option<i64>,
    #[serde(default, deserialize_with = "nonempty")]
    bot_ids: Vec<i64>,
}

// Only absence selects the legacy behavior. Never downgrade a malformed choice.
fn explicit_true<'de, D: Deserializer<'de>>(de: D) -> Result<bool, D::Error> {
    if !bool::deserialize(de)? {
        return Err(serde::de::Error::custom("expected true"));
    }
    Ok(true)
}

// Only an omitted list can fall back to the legacy single-bot form.
fn nonempty<'de, D: Deserializer<'de>, T: Deserialize<'de>>(de: D) -> Result<Vec<T>, D::Error> {
    let items = Vec::deserialize(de)?;
    if items.is_empty() {
        return Err(serde::de::Error::custom("expected a nonempty array"));
    }
    Ok(items)
}

/// A derived struct also accepts a positional array. Require objects inside
/// lists just as api::read_json_within does for their enclosing body.
#[derive(Eq, PartialEq)]
pub(crate) struct Object<T>(pub(crate) T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        struct Map<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for Map<T> {
            type Value = Object<T>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }

        de.deserialize_map(Map(PhantomData))
    }
}

#[derive(Serialize, sqlx::FromRow)]
struct Suggestion {
    id: String,
    title: String,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Receipt {
    Room { room: String },
    Suggestion { room: Option<Suggestion> },
    Roster { members: Vec<Seat> },
    Done {},
}

pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match snapshot::load(&state, &headers).await {
        Ok(response) => response,
        Err(fault) => http::fault(fault),
    }
}

pub(crate) async fn post(State(state): State<AppState>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let change = match api::read_json_within(request, http::MAX_SOCIAL_BYTES).await {
        Ok(change) => change,
        Err(response) => return response,
    };
    match apply(&state, device, change).await {
        Ok(receipt) => api::respond(StatusCode::OK, &receipt),
        Err(fault) => http::fault(fault),
    }
}

async fn apply(state: &AppState, device: i64, change: Change) -> Result<Receipt, Fault> {
    let _pass = state.drain().interactive()?;
    let me = state.accounts.id().await?;
    let mut writer = directory::writer(state, device).await?;
    let mut receipt = Receipt::Done {};
    match change {
        Change::Request { username } => {
            request(writer.control(), &me, &directory::username(&username)?).await?;
        }
        Change::Accept { user } => edit(writer.control(), &me, &user, ACCEPT).await?,
        Change::Reject { user } => edit(writer.control(), &me, &user, REJECT).await?,
        Change::Remove { user } => edit(writer.control(), &me, &user, REMOVE).await?,
        Change::Block { user } => edit(writer.control(), &me, &user, BLOCK).await?,
        Change::Unblock { user } => edit(writer.control(), &me, &user, UNBLOCK).await?,
        Change::Grant { user, mut bot_ids } => {
            validate_bots(&mut bot_ids)?;
            lock_pair(writer.control(), &me, Some(&user), None).await?;
            let names = bot_names(&mut writer, &bot_ids).await?;
            grant(writer.control(), &me, &[user], &bot_ids, &names, "").await?;
        }
        Change::Share { user, sharing } => share(&mut writer, &me, &user, sharing).await?,
        Change::Chat {
            members,
            bot_id,
            bot_ids,
            title,
            direct,
            fresh,
            share,
            mut shares,
        } => {
            let mode = if direct {
                if fresh || share.is_some() || !shares.is_empty() {
                    return Err(Fault::Invalid);
                }
                people::ChatMode::Direct
            } else if fresh {
                people::ChatMode::Fresh
            } else {
                people::ChatMode::Shared
            };
            let bots = selected_bots(bot_id, bot_ids)?;
            let members = audience(&me, members, bots.len())?;
            if !shares.is_empty() && bots.len() < 2 {
                return Err(Fault::Invalid);
            }
            if let Some(ChatShare { users, rules }) = share {
                shares.push(Object(BotShare {
                    bot_id: bot_id.ok_or(Fault::Invalid)?,
                    users,
                    rules,
                }));
            }
            if !shares.is_empty() {
                share_for_chat(&mut writer, &me, &members, &bots, shares).await?;
            }
            let room =
                people::chat_bots(state, writer.control(), members, bots, title, mode).await?;
            receipt = Receipt::Room { room };
        }
        Change::Suggest { members } => {
            let members = room_roster(members)?;
            if !members.iter().any(|(user, _)| user == &me) {
                return Err(Fault::Invalid);
            }
            // Compare the full normalized roster, including numeric IDs for
            // lone bots. A private Ask delivery seat is never a shared chat.
            let room = sqlx::query_as(
                "SELECT r.id, r.timeline->>'title' AS title \
                 FROM croffle.local_members actor JOIN croffle.local_rooms r ON r.id = actor.room \
                 JOIN croffle.local_members m ON m.room = r.id \
                 WHERE actor.user_id = $1 AND r.status = 'active' AND r.timeline->>'direct' IS NULL \
                 GROUP BY r.id \
                 HAVING jsonb_agg(jsonb_build_array(m.user_id, m.bot_ids) \
                                  ORDER BY m.user_id COLLATE \"C\") = $2 \
                 ORDER BY r.created_at DESC, r.id DESC LIMIT 1",
            )
            .bind(&me)
            .bind(sqlx::types::Json(&members))
            .fetch_optional(&mut **writer.control())
            .await?;
            receipt = Receipt::Suggestion { room };
        }
        Change::Roster { room } => {
            if !valid_id(&room) {
                return Err(Fault::Invalid);
            }
            let members = people::roster(writer.control(), &room, &me)
                .await?
                .into_iter()
                .map(|(user, bot_ids)| Seat { user, bot_ids })
                .collect();
            receipt = Receipt::Roster { members };
        }
        Change::Expand {
            room,
            known,
            members,
            grants,
            history,
        } => {
            if !history || !valid_id(&room) {
                return Err(Fault::Invalid);
            }
            let known = room_roster(known)?;
            let members = room_roster(members)?;
            if !grants.is_empty() {
                // Check the caller's access before touching grants. Do not lock
                // the room ahead of users: expand rechecks under the room lock.
                if people::roster(writer.control(), &room, &me).await? != known {
                    return Err(Fault::Conflict);
                }
                let (_, bots) = members
                    .iter()
                    .find(|(user, _)| user == &me)
                    .ok_or(Fault::Invalid)?;
                let shares = grants
                    .into_iter()
                    .map(|Object(RoomGrant { bot_id, users })| {
                        Object(BotShare {
                            bot_id,
                            users,
                            rules: String::new(),
                        })
                    })
                    .collect();
                share_for_chat(&mut writer, &me, &members, bots, shares).await?;
            }
            people::expand(state, writer.control(), &room, known, members).await?;
            receipt = Receipt::Room { room };
        }
    }
    writer.commit().await?;
    Ok(receipt)
}

fn room_roster(seats: Vec<Object<Seat>>) -> Result<Vec<(String, Vec<i64>)>, Fault> {
    let mut members: Vec<_> = seats
        .into_iter()
        .map(|Object(Seat { user, bot_ids })| (user, bot_ids))
        .collect();
    people::normalize_roster(&mut members)?;
    Ok(members)
}

fn selected_bots(bot_id: Option<i64>, mut ids: Vec<i64>) -> Result<Vec<i64>, Fault> {
    if ids.is_empty() {
        return match bot_id {
            None => Ok(ids),
            Some(id) if id > 0 => Ok(vec![id]),
            _ => Err(Fault::Invalid),
        };
    }
    if bot_id.is_some() || ids.len() < 2 {
        return Err(Fault::Invalid);
    }
    validate_bots(&mut ids)?;
    Ok(ids)
}

fn validate_bots(ids: &mut [i64]) -> Result<(), Fault> {
    if !(1..=MAX_ROOM_BOTS).contains(&ids.len()) {
        return Err(Fault::Invalid);
    }
    ids.sort_unstable();
    if ids[0] <= 0 || ids.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(Fault::Invalid);
    }
    Ok(())
}

/// The room transaction checks every pair of friends and every bot grant,
/// not just the initiator's. The initiator is never supplied by the device.
fn audience(
    me: &str,
    members: Vec<Object<Member>>,
    mut bot_count: usize,
) -> Result<Vec<(String, Vec<i64>)>, Fault> {
    if !(1..=7).contains(&members.len()) {
        return Err(Fault::Invalid);
    }
    let mut others = Vec::with_capacity(members.len() + 1);
    for Object(member) in members {
        let bots = selected_bots(member.bot_id, member.bot_ids)?;
        bot_count += bots.len();
        if bot_count > MAX_ROOM_BOTS
            || !valid_id(&member.user)
            || member.user == me
            || others.iter().any(|(user, _)| *user == member.user)
        {
            return Err(Fault::Invalid);
        }
        others.push((member.user, bots));
    }
    Ok(others)
}

/// Serialize both directions, including two first requests or a request
/// racing a block. A username is resolved under the same lock as the write.
async fn lock_pair(
    db: &mut PgConnection,
    me: &str,
    user: Option<&str>,
    username: Option<&str>,
) -> Result<String, Fault> {
    if user.is_some_and(|id| !valid_id(id) || id == me) {
        return Err(Fault::Invalid);
    }
    let mut ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM croffle.users WHERE provisioned AND NOT suspended \
         AND (id = $1 OR id = $2 OR username = $3) ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(me)
    .bind(user)
    .bind(username)
    .fetch_all(db)
    .await?;
    let own = ids.iter().position(|id| id == me).ok_or(Fault::Forbidden)?;
    ids.swap_remove(own);
    ids.pop().ok_or(Fault::Invalid)
}

async fn request(db: &mut PgConnection, me: &str, username: &str) -> Result<(), Fault> {
    let user = lock_pair(db, me, None, Some(username)).await?;
    let blocked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM croffle.blocks \
         WHERE (owner_id, blocked_id) IN (($1, $2), ($2, $1)))",
    )
    .bind(me)
    .bind(&user)
    .fetch_one(&mut *db)
    .await?;
    if blocked {
        // Do not distinguish a block from an unknown handle.
        return Err(Fault::Invalid);
    }
    let inserted = sqlx::query(
        "INSERT INTO croffle.friends (left_id, right_id, requested_by) \
         VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
    )
    .bind(me.min(&user))
    .bind(me.max(&user))
    .bind(me)
    .execute(db)
    .await?;
    if inserted.rows_affected() == 0 {
        // A crossed request cannot silently accept on the recipient's behalf.
        return Err(Fault::Conflict);
    }
    Ok(())
}

// $1 is always the caller. Only an actual contact can be blocked; clients
// cannot use block/unblock as an account lookup by arbitrary ID.
const ACCEPT: &str = "UPDATE croffle.friends SET accepted = true \
    WHERE (left_id, right_id) IN (($1, $2), ($2, $1)) AND NOT accepted AND requested_by = $2";
const REJECT: &str = "DELETE FROM croffle.friends \
    WHERE (left_id, right_id) IN (($1, $2), ($2, $1)) AND NOT accepted AND requested_by = $2";
const REMOVE: &str = "DELETE FROM croffle.friends \
    WHERE (left_id, right_id) IN (($1, $2), ($2, $1)) AND (accepted OR requested_by = $1)";
const BLOCK: &str = "WITH removed AS (DELETE FROM croffle.friends \
    WHERE (left_id, right_id) IN (($1, $2), ($2, $1)) RETURNING 1) \
    INSERT INTO croffle.blocks (owner_id, blocked_id) SELECT $1, $2 FROM removed";
const UNBLOCK: &str = "DELETE FROM croffle.blocks WHERE owner_id = $1 AND blocked_id = $2";

async fn edit(db: &mut PgConnection, me: &str, user: &str, sql: &'static str) -> Result<(), Fault> {
    lock_pair(db, me, Some(user), None).await?;
    let result = sqlx::query(sql).bind(me).bind(user).execute(db).await?;
    if result.rows_affected() == 0 {
        return Err(Fault::Forbidden);
    }
    Ok(())
}

fn check_rules(rules: &str) -> Result<(), Fault> {
    if !rules.is_empty() {
        people::check_text(rules, 4096)?;
    }
    Ok(())
}

/// Lock the caller's bots in ID order after the users.
async fn bot_names(writer: &mut Writer, ids: &[i64]) -> Result<Vec<String>, Fault> {
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM croffle.bots WHERE id = ANY($1) ORDER BY id FOR SHARE",
    )
    .bind(ids)
    .fetch_all(writer.workspace())
    .await?;
    if names.len() != ids.len() {
        return Err(Fault::Invalid);
    }
    for name in &names {
        people::label(name, 64 * 4)?;
    }
    Ok(names)
}

/// Grant only to the confirmed subset for each bot. Room admission must
/// still find every other grant or the entire control transaction rolls back.
async fn share_for_chat(
    writer: &mut Writer,
    me: &str,
    members: &[(String, Vec<i64>)],
    bots: &[i64],
    mut shares: Vec<Object<BotShare>>,
) -> Result<(), Fault> {
    if shares.len() > bots.len() {
        return Err(Fault::Invalid);
    }
    shares.sort_unstable_by_key(|Object(share)| share.bot_id);
    let mut ids = Vec::with_capacity(shares.len());
    for Object(BotShare {
        bot_id,
        users,
        rules,
    }) in &shares
    {
        if !bots.contains(bot_id)
            || ids.last() == Some(bot_id)
            || users.is_empty()
            || users.len() > members.len()
            || users.iter().enumerate().any(|(i, user)| {
                user == me || users[..i].contains(user) || !members.iter().any(|(id, _)| id == user)
            })
        {
            return Err(Fault::Invalid);
        }
        check_rules(rules)?;
        ids.push(*bot_id);
    }

    // Take the full room's locks in admission order, not one pair at a time.
    // Read friendships in a separate statement after any concurrent edits.
    let audience: Vec<_> = members.iter().map(|(id, _)| id.as_str()).collect();
    sqlx::query(
        "SELECT FROM croffle.users WHERE id = $1 OR id = ANY($2) ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(me)
    .bind(&audience)
    .execute(&mut **writer.control())
    .await?;
    let names = bot_names(writer, &ids).await?;
    for (Object(share), name) in shares.into_iter().zip(names) {
        grant(
            writer.control(),
            me,
            &share.users,
            &[share.bot_id],
            &[name],
            &share.rules,
        )
        .await?;
    }
    Ok(())
}

/// Once users and bots are locked, grant every listed bot to every listed
/// friend. A stale selection rolls back the transaction, never changing policy.
async fn grant(
    db: &mut PgConnection,
    me: &str,
    users: &[String],
    ids: &[i64],
    names: &[String],
    rules: &str,
) -> Result<(), Fault> {
    let (friends, added): (i64, i64) = sqlx::query_as(
        "WITH recipients AS (SELECT id FROM croffle.social_contacts \
             WHERE me = $1 AND relation = 'friend' AND id = ANY($2)), \
         added AS (INSERT INTO croffle.bot_shares \
             (owner_id, friend_id, bot_id, bot_name, allow_bots, rules) \
             SELECT $1, id, bot_id, bot_name, false, $5 FROM recipients \
             CROSS JOIN unnest($3::bigint[], $4::text[]) AS bots(bot_id, bot_name) \
             ON CONFLICT DO NOTHING RETURNING 1) \
         SELECT (SELECT count(*) FROM recipients), (SELECT count(*) FROM added)",
    )
    .bind(me)
    .bind(users)
    .bind(ids)
    .bind(names)
    .bind(rules)
    .fetch_one(db)
    .await?;
    if friends != users.len() as i64 {
        return Err(Fault::Forbidden);
    }
    if added != friends * ids.len() as i64 {
        return Err(Fault::Conflict);
    }
    Ok(())
}

/// Replace just this direction. Deleting a grant revokes existing rooms;
/// preserving the row on policy edits lets the room apply its new revision.
async fn share(
    writer: &mut Writer,
    me: &str,
    user: &str,
    mut sharing: Vec<Object<Grant>>,
) -> Result<(), Fault> {
    lock_pair(writer.control(), me, Some(user), None).await?;
    let friends: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM croffle.friends \
         WHERE left_id = $1 AND right_id = $2 AND accepted)",
    )
    .bind(me.min(user))
    .bind(me.max(user))
    .fetch_one(&mut **writer.control())
    .await?;
    if !friends {
        return Err(Fault::Forbidden);
    }

    sharing.sort_unstable_by_key(|Object(grant)| grant.bot_id);
    let mut ids = Vec::with_capacity(sharing.len());
    let mut permissions = Vec::with_capacity(sharing.len());
    let mut rules = Vec::with_capacity(sharing.len());
    for Object(grant) in sharing {
        if grant.bot_id <= 0 || ids.last() == Some(&grant.bot_id) {
            return Err(Fault::Invalid);
        }
        check_rules(&grant.rules)?;
        ids.push(grant.bot_id);
        permissions.push(grant.allow_bots);
        rules.push(grant.rules);
    }
    if !ids.is_empty() {
        let names = bot_names(writer, &ids).await?;
        sqlx::query(
            "INSERT INTO croffle.bot_shares AS s \
             (owner_id, friend_id, bot_id, bot_name, allow_bots, rules) \
             SELECT $1, $2, bot_id, bot_name, allow_bots, rules \
             FROM unnest($3::bigint[], $4::text[], $5::boolean[], $6::text[]) \
                 AS grants(bot_id, bot_name, allow_bots, rules) \
             ON CONFLICT (owner_id, friend_id, bot_id) DO UPDATE \
             SET allow_bots = EXCLUDED.allow_bots, rules = EXCLUDED.rules, revision = EXCLUDED.revision \
             WHERE (s.allow_bots, s.rules) IS DISTINCT FROM (EXCLUDED.allow_bots, EXCLUDED.rules)",
        )
        .bind(me)
        .bind(user)
        .bind(&ids)
        .bind(names)
        .bind(permissions)
        .bind(rules)
        .execute(&mut **writer.control())
        .await?;
    }
    sqlx::query(
        "DELETE FROM croffle.bot_shares \
         WHERE owner_id = $1 AND friend_id = $2 AND NOT (bot_id = ANY($3))",
    )
    .bind(me)
    .bind(user)
    .bind(ids)
    .execute(&mut **writer.control())
    .await?;
    Ok(())
}
