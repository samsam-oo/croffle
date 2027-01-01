//! A paired device acts only for its routed account. The primary workspace
//! holds relationships and grants; only the grantor's workspace supplies bots.

mod deletion;
mod peer;
mod snapshot;

pub(crate) use deletion::deletion;
pub(crate) use peer::{deliverable, profiles, receive, sever};

use std::marker::PhantomData;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::de::value::MapAccessDeserializer;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::PgConnection;

use super::directory::{self, Writer};
use super::valid_id;
use crate::http::{self, AppState};
use crate::{Fault, api, people};

const MAX_ROOM_BOTS: usize = 8;

/// A qualified address never has a leading @. Keep the familiar sigil
/// for local mentions and approval text.
pub(crate) fn handle_prefix(username: &str) -> &'static str {
    if username.contains('@') { "" } else { "@" }
}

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
    Revoke {
        user: String,
        bot_id: i64,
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
fn nonempty<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<i64>, D::Error> {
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
    Room {
        room: String,
    },
    Suggestion {
        room: Option<Suggestion>,
    },
    Roster {
        members: Vec<Seat>,
    },
    /// Nothing was done: the servers of these people cannot store what the
    /// room holds, or would.
    Outdated {
        error: &'static str,
        people: Vec<String>,
    },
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
        Ok(refusal @ Receipt::Outdated { .. }) => api::respond(StatusCode::CONFLICT, &refusal),
        Ok(receipt) => api::respond(StatusCode::OK, &receipt),
        Err(fault) => http::fault(fault),
    }
}

async fn apply(state: &AppState, device: i64, change: Change) -> Result<Receipt, Fault> {
    let _pass = state.drain().interactive()?;
    let me = state.accounts.id().await?;
    let mut writer = directory::writer(state, device).await?;
    let mut receipt = Receipt::Done {};
    let mut changed = Vec::new();
    match change {
        Change::Request { username } => {
            peer::request(writer.control(), &me, &username).await?;
            if !username.trim().trim_start_matches('@').contains('@') {
                let local: Option<String> = sqlx::query_scalar(
                    "SELECT id FROM croffle.users WHERE username = $1 AND provisioned",
                )
                .bind(directory::username(&username)?)
                .fetch_optional(&mut **writer.control())
                .await?;
                changed.extend(local);
            }
        }
        Change::Accept { user } => {
            edit(writer.control(), &me, &user, ACCEPT).await?;
            changed.push(user);
        }
        Change::Reject { user } => {
            edit(writer.control(), &me, &user, REJECT).await?;
            changed.push(user);
        }
        Change::Remove { user } => {
            edit(writer.control(), &me, &user, REMOVE).await?;
            changed.push(user);
        }
        Change::Block { user } => {
            edit(writer.control(), &me, &user, BLOCK).await?;
            changed.push(user);
        }
        Change::Unblock { user } => {
            edit(writer.control(), &me, &user, UNBLOCK).await?;
            changed.push(user);
        }
        Change::Grant { user, mut bot_ids } => {
            validate_bots(&mut bot_ids)?;
            lock_pair(writer.control(), &me, Some(&user), None).await?;
            let names = bot_names(&mut writer, &bot_ids).await?;
            grant(
                writer.control(),
                &me,
                std::slice::from_ref(&user),
                &bot_ids,
                &names,
            )
            .await?;
            peer::publish(writer.control(), &me, &user, true).await?;
            changed.push(user);
        }
        Change::Revoke { user, bot_id } => {
            revoke(writer.control(), &me, &user, bot_id).await?;
            peer::publish(writer.control(), &me, &user, false).await?;
            changed.push(user);
        }
        Change::Chat {
            members,
            bot_id,
            bot_ids,
            title,
            direct,
            fresh,
        } => {
            let mode = match (direct, fresh) {
                (true, true) => return Err(Fault::Invalid),
                (true, false) => people::ChatMode::Direct,
                (false, true) => people::ChatMode::Fresh,
                (false, false) => people::ChatMode::Shared,
            };
            let bots = selected_bots(bot_id, bot_ids)?;
            let members = audience(&me, members, bots.len())?;
            changed.extend(members.iter().map(|(user, _)| user.clone()));
            let count = members.iter().map(|(_, ids)| ids.len()).sum::<usize>() + bots.len();
            let people = people::outdated_crowd(writer.control(), &members, count).await?;
            if !people.is_empty() {
                return Ok(Receipt::Outdated {
                    error: "old_server",
                    people,
                });
            }
            let owned = if fresh {
                owned_bots(&mut writer, &me, &members, &bots).await?
            } else {
                Vec::new()
            };
            let room =
                people::chat_bots(state, writer.control(), members, bots, title, mode, owned)
                    .await?;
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
                 WHERE actor.user_id = $1 AND NOT actor.departed AND NOT m.departed \
                   AND r.status = 'active' AND r.timeline->>'direct' IS NULL \
                 GROUP BY r.workspace_id, r.id \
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
            history,
        } => {
            if !history || !valid_id(&room) {
                return Err(Fault::Invalid);
            }
            let known = room_roster(known)?;
            let members = room_roster(members)?;
            changed.extend(known.iter().chain(&members).map(|(user, _)| user.clone()));
            let (_, bots) = members
                .iter()
                .find(|(user, _)| user == &me)
                .ok_or(Fault::Invalid)?;
            if let Some(people) =
                people::outdated_guests(writer.control(), &room, &me, &members).await?
            {
                return Ok(Receipt::Outdated {
                    error: "old_server",
                    people,
                });
            }
            let owned = owned_bots(&mut writer, &me, &members, bots).await?;
            people::expand(state, writer.control(), &room, known, members, owned).await?;
            receipt = Receipt::Room { room };
        }
    }
    writer.commit().await?;
    if let Receipt::Room { room } = &receipt {
        people::log::deliver(&state.accounts, room);
    }
    changed.sort_unstable();
    changed.dedup();
    for participant in changed {
        state
            .accounts
            .changed(&participant, croffle_proto::v1::RpcMethod::SocialGet);
        state
            .accounts
            .changed(&participant, croffle_proto::v1::RpcMethod::PeopleGet);
    }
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

/// Room admission checks every friendship and bot's audience, not just
/// the initiator's. The initiator is never supplied by the device.
fn audience(
    me: &str,
    members: Vec<Object<Member>>,
    mut bot_count: usize,
) -> Result<Vec<(String, Vec<i64>)>, Fault> {
    if !(1..people::MAX_MEMBERS).contains(&members.len()) {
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
    .fetch_all(&mut *db)
    .await?;
    let own = ids.iter().position(|id| id == me).ok_or(Fault::Forbidden)?;
    ids.swap_remove(own);
    if let Some(id) = ids.pop() {
        return Ok(id);
    }
    // Resolve bare handles exclusively in users. Only an ID can refer to
    // an existing remote contact. Lock local rows before remote rows.
    sqlx::query_scalar("SELECT id FROM croffle.remote_people WHERE id = $1 FOR NO KEY UPDATE")
        .bind(user.ok_or(Fault::Invalid)?)
        .fetch_optional(db)
        .await?
        .ok_or(Fault::Invalid)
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
    let link = peer::link(db, me, user).await?;
    let result = sqlx::query(sql)
        .bind(me)
        .bind(user)
        .execute(&mut *db)
        .await?;
    if result.rows_affected() == 0 {
        return Err(Fault::Forbidden);
    }
    if let Some(link) = link {
        link.changed(db, me, user, sql == ACCEPT).await?;
    }
    peer::prune(db, user).await?;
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

/// Validate only the caller's selection, for this admission alone. Lock the
/// whole audience in directory order before touching the caller's workspace.
async fn owned_bots(
    writer: &mut Writer,
    me: &str,
    members: &[(String, Vec<i64>)],
    bots: &[i64],
) -> Result<Vec<(i64, String)>, Fault> {
    if bots.is_empty() {
        return Ok(Vec::new());
    }
    // Chat lists the other members; expansion includes the caller as well.
    let mut users = Vec::with_capacity(members.len() + 1);
    users.push(me);
    for (id, _) in members {
        if id != me {
            users.push(id.as_str());
        }
    }
    let locked = sqlx::query(
        "SELECT FROM croffle.users WHERE id = ANY($1) AND provisioned AND NOT suspended \
         ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(&users)
    .execute(&mut **writer.control())
    .await?;
    if locked.rows_affected() != users.len() as u64 {
        let remote = sqlx::query(
            "SELECT FROM croffle.remote_people WHERE id = ANY($1) ORDER BY id FOR NO KEY UPDATE",
        )
        .bind(&users)
        .execute(&mut **writer.control())
        .await?;
        if locked.rows_affected() + remote.rows_affected() != users.len() as u64 {
            return Err(Fault::Forbidden);
        }
    }
    let names = bot_names(writer, bots).await?;
    Ok(bots.iter().copied().zip(names).collect())
}

/// Once users and bots are locked, grant every listed bot to every listed
/// friend. A stale selection rolls back the whole transaction.
async fn grant(
    db: &mut PgConnection,
    me: &str,
    users: &[String],
    ids: &[i64],
    names: &[String],
) -> Result<(), Fault> {
    let (friends, added): (i64, i64) = sqlx::query_as(
        "WITH recipients AS (SELECT id FROM croffle.social_contacts \
             WHERE me = $1 AND relation = 'friend' AND id = ANY($2)), \
         added AS (INSERT INTO croffle.bot_shares \
             (owner_id, friend_id, bot_id, bot_name, allow_bots, rules) \
             SELECT $1, id, bot_id, bot_name, true, '' FROM recipients \
             CROSS JOIN unnest($3::bigint[], $4::text[]) AS bots(bot_id, bot_name) \
             ON CONFLICT DO NOTHING RETURNING 1) \
         SELECT (SELECT count(*) FROM recipients), (SELECT count(*) FROM added)",
    )
    .bind(me)
    .bind(users)
    .bind(ids)
    .bind(names)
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

async fn revoke(db: &mut PgConnection, me: &str, user: &str, bot_id: i64) -> Result<(), Fault> {
    if bot_id <= 0 {
        return Err(Fault::Invalid);
    }
    lock_pair(db, me, Some(user), None).await?;
    let friends: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM croffle.friends \
         WHERE left_id = $1 AND right_id = $2 AND accepted)",
    )
    .bind(me.min(user))
    .bind(me.max(user))
    .fetch_one(&mut *db)
    .await?;
    if !friends {
        return Err(Fault::Forbidden);
    }

    let deleted = sqlx::query(
        "DELETE FROM croffle.bot_shares \
         WHERE owner_id = $1 AND friend_id = $2 AND bot_id = $3",
    )
    .bind(me)
    .bind(user)
    .bind(bot_id)
    .execute(db)
    .await?;
    if deleted.rows_affected() == 0 {
        return Err(Fault::Conflict);
    }
    Ok(())
}
