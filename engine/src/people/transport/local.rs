//! The control database owns the audience and the public log. A
//! workspace pulls only its own deliveries. Only it sees its private room
//! policy, requests and drafts. There are no credentials or HTTP exchanges
//! between workspaces.

mod expand;
mod federated;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use sqlx::{PgConnection, Postgres, Transaction};

use super::super::{Local, RoomBot};
use super::{AppState, Fault, MAX_ROOMS, Member, Message, Publication, Timeline, id, policy};

pub(crate) use expand::{expand, roster};
pub(crate) use federated::{closures, deliverable, receive, rejected};

#[derive(PartialEq, Eq)]
pub(crate) enum ChatMode {
    Shared,
    Fresh,
    Direct,
}

/// Private app turns approve exactly one sending bot and one receiving bot.
pub(crate) async fn chat(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    members: Vec<(String, Option<i64>)>,
    bot_id: Option<i64>,
    title: String,
) -> Result<String, Fault> {
    let members = members
        .into_iter()
        .map(|(user, bot)| (user, bot.into_iter().collect()))
        .collect();
    chat_bots(
        state,
        tx,
        members,
        bot_id.into_iter().collect(),
        title,
        ChatMode::Shared,
        Vec::new(),
    )
    .await
}

fn dm_key(members: &[(String, Vec<i64>)], direct: bool) -> Result<String, Fault> {
    if direct {
        // A shared room can have the same people and bot. Its key always
        // starts with a member pair, never a string.
        serde_json::to_string(&("direct", members))
    } else if members.iter().all(|(_, ids)| ids.len() <= 1) {
        // Keep the exact key of existing DMs, including null for no bot.
        let legacy = members
            .iter()
            .map(|(user, ids)| (user, ids.first()))
            .collect::<Vec<_>>();
        serde_json::to_string(&legacy)
    } else {
        serde_json::to_string(members)
    }
    .map_err(|_| Fault::Unavailable)
}

pub(crate) fn normalize_roster(members: &mut [(String, Vec<i64>)]) -> Result<(), Fault> {
    if !(2..=policy::MAX_MEMBERS).contains(&members.len())
        || members.iter().map(|(_, ids)| ids.len()).sum::<usize>() > policy::MAX_BOTS
    {
        return Err(Fault::Invalid);
    }
    members.sort_unstable();
    if members.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Err(Fault::Invalid);
    }
    for (user, ids) in members {
        ids.sort_unstable();
        if !policy::valid_id(user)
            || ids.first().is_some_and(|id| *id <= 0)
            || ids.windows(2).any(|pair| pair[0] == pair[1])
        {
            return Err(Fault::Invalid);
        }
    }
    Ok(())
}

struct Audience<'a> {
    users: Vec<&'a str>,
    owners: Vec<&'a str>,
    bots: Vec<i64>,
}

impl<'a> Audience<'a> {
    fn new(members: &'a [(String, Vec<i64>)]) -> Self {
        let users = members.iter().map(|(user, _)| user.as_str()).collect();
        let (owners, bots) = members
            .iter()
            .flat_map(|(owner, ids)| ids.iter().map(move |&id| (owner.as_str(), id)))
            .unzip();
        Self {
            users,
            owners,
            bots,
        }
    }
}

/// The caller holds the initiating device lock. Lock users in directory
/// order, as for social changes, before taking any room lock.
async fn lock_users(
    tx: &mut Transaction<'_, Postgres>,
    users: &[&str],
) -> Result<Vec<(String, String)>, Fault> {
    let mut names: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, name FROM croffle.users WHERE id = ANY($1) AND provisioned AND NOT suspended \
         ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(users)
    .fetch_all(&mut **tx)
    .await?;
    if names.len() != users.len() {
        let remote: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT id, name, domain FROM croffle.remote_people WHERE id = ANY($1) \
             ORDER BY id FOR NO KEY UPDATE",
        )
        .bind(users)
        .fetch_all(&mut **tx)
        .await?;
        if names.len() + remote.len() != users.len() {
            return Err(Fault::Forbidden);
        }
        for (index, (_, _, domain)) in remote.iter().enumerate() {
            if !remote[..index].iter().any(|(_, _, other)| other == domain) {
                crate::federation::settings::check(tx, domain).await?;
            }
        }
        names.extend(remote.into_iter().map(|(id, name, _)| (id, name)));
        names.sort_unstable();
    }
    Ok(names)
}

/// Only the acting account's workspace can supply new bot permissions.
/// Return the selected bots that still need room-only access after seating.
async fn admit(
    tx: &mut Transaction<'_, Postgres>,
    audience: &Audience<'_>,
    names: Vec<(String, String)>,
    actor: &str,
    owned: &[(i64, String)],
    current: Option<&Timeline>,
) -> Result<(Vec<Member>, Vec<i64>), Fault> {
    let Audience {
        users,
        owners,
        bots,
    } = audience;
    let missing_friend: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM croffle.room_pairs($1) p \
         WHERE p.owner_id COLLATE \"C\" < p.friend_id AND NOT EXISTS ( \
             SELECT FROM croffle.friends WHERE left_id = p.owner_id AND right_id = p.friend_id AND accepted))",
    )
    .bind(users)
    .fetch_one(&mut **tx)
    .await?;
    if missing_friend {
        return Err(Fault::Forbidden);
    }
    // A local owner grants to everyone. For a remote owner we can prove
    // access for our recipients; the owner's engine checks every recipient.
    let mut labels: Vec<(String, i64, Option<String>, bool)> = sqlx::query_as(
        "SELECT b.owner_id, b.bot_id, min(s.bot_name), count(s.friend_id) = count(p.friend_id) \
         FROM unnest($2::text[], $3::bigint[]) b(owner_id, bot_id) \
         LEFT JOIN croffle.room_pairs($1) p ON p.owner_id = b.owner_id \
         LEFT JOIN croffle.local_grants($4) s ON s.owner_id = b.owner_id AND s.bot_id = b.bot_id \
           AND s.friend_id = p.friend_id GROUP BY b.owner_id, b.bot_id ORDER BY b.bot_id",
    )
    .bind(users)
    .bind(owners)
    .bind(bots)
    .bind(current.filter(|r| !r.direct).map(|r| &r.id))
    .fetch_all(&mut **tx)
    .await?;
    let mut missing = Vec::new();
    let mut roster = Vec::with_capacity(users.len());
    for (id, name) in names {
        let mut bots = Vec::new();
        for (_, bot, label, granted) in labels.extract_if(.., |(owner, ..)| *owner == id) {
            let selected = owned
                .iter()
                .find(|(number, _)| id == actor && *number == bot);
            if !granted {
                if selected.is_none() {
                    return Err(Fault::Forbidden);
                }
                missing.push(bot);
            }
            // A different member can expand a room containing a bot with
            // no standing shares. Its original label stays in that room.
            let name = label
                .or_else(|| selected.map(|(_, name)| name.clone()))
                .or_else(|| {
                    let member = current?.members.iter().find(|m| m.id == id)?;
                    member.bot.clone().or_else(|| {
                        member
                            .bots
                            .iter()
                            .find(|b| b.id == bot)
                            .map(|b| b.name.clone())
                    })
                });
            bots.push(RoomBot {
                id: bot,
                name: name.ok_or(Fault::Conflict)?,
                allow_bots: false,
            });
        }
        let bot = if bots.len() == 1 {
            bots.pop().map(|bot| bot.name)
        } else {
            None
        };
        roster.push(Member {
            id,
            name,
            joined_after: 0,
            left_after: None,
            bot,
            // Projected separately for each viewer, never an aggregate grant.
            allow_bots: false,
            bots,
        });
    }
    Ok((roster, missing))
}

/// Admission still holds every user lock. Never copy instructions or bot
/// delegation into a room, or add permissions for a different owner.
async fn grant_missing(
    tx: &mut Transaction<'_, Postgres>,
    room: &str,
    actor: &str,
    missing: &[i64],
) -> Result<(), Fault> {
    if missing.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO croffle.local_bot_access (room, owner_id, bot_id, friend_id) \
         SELECT p.room, $2, b.id, p.user_id FROM croffle.local_members p \
         CROSS JOIN unnest($3::bigint[]) b(id) \
         WHERE p.room = $1 AND NOT p.departed AND p.user_id <> $2 \
           AND EXISTS (SELECT FROM croffle.users u WHERE u.id IN ($2, p.user_id)) \
           AND NOT EXISTS ( \
             SELECT FROM croffle.local_grants($1) s WHERE s.owner_id = $2 \
               AND s.bot_id = b.id AND s.friend_id = p.user_id)",
    )
    .bind(room)
    .bind(actor)
    .bind(missing)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn default_title(roster: &[Member], direct: bool) -> Result<String, Fault> {
    let mut title = if direct {
        let owner = roster.iter().find(|m| m.has_bots()).ok_or(Fault::Invalid)?;
        match &owner.bot {
            Some(name) => name.clone(),
            None => owner
                .bots
                .iter()
                .map(|b| b.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        }
    } else {
        let names = roster.iter().map(|m| m.name.as_str()).collect::<Vec<_>>();
        names.join(", ")
    };
    title.truncate(title.floor_char_boundary(120));
    Ok(title)
}

async fn capacity(tx: &mut Transaction<'_, Postgres>, users: &[&str]) -> Result<(), Fault> {
    let full: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.local_members m \
         JOIN croffle.local_rooms r ON r.id = m.room WHERE m.user_id = ANY($1) \
         AND NOT m.departed AND r.status = 'active' GROUP BY m.user_id HAVING count(*) >= $2)",
    )
    .bind(users)
    .bind(MAX_ROOMS)
    .fetch_one(&mut **tx)
    .await?;
    if full {
        return Err(Fault::Limited);
    }
    Ok(())
}

pub(crate) async fn chat_bots(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    mut members: Vec<(String, Vec<i64>)>,
    bot_ids: Vec<i64>,
    title: String,
    mode: ChatMode,
    owned: Vec<(i64, String)>,
) -> Result<String, Fault> {
    if mode != ChatMode::Fresh && !owned.is_empty() {
        return Err(Fault::Invalid);
    }
    let direct = mode == ChatMode::Direct;
    if direct
        && (!title.is_empty()
            || !bot_ids.is_empty()
            || !matches!(members.as_slice(), [(_, ids)] if !ids.is_empty()))
    {
        return Err(Fault::Invalid);
    }
    if !title.is_empty() {
        policy::label(&title, 120)?;
    }
    let me = state.accounts.id().await?;
    members.push((me.clone(), bot_ids));
    normalize_roster(&mut members)?;
    let audience = Audience::new(&members);
    let names = lock_users(tx, &audience.users).await?;
    let (roster, missing) = admit(tx, &audience, names, &me, &owned, None).await?;
    let Audience {
        users,
        owners,
        bots,
    } = audience;
    let dm = if users.len() == 2 {
        let key = dm_key(&members, direct)?;
        let existing = sqlx::query_scalar(
            "SELECT id FROM croffle.local_rooms WHERE dm = $1 AND status = 'active' FOR UPDATE",
        )
        .bind(&key)
        .fetch_optional(&mut **tx)
        .await?;
        // Keep the first active room as the canonical DM for legacy callers.
        // Additional fresh rooms have independent histories and no DM key.
        match existing {
            Some(_) if mode == ChatMode::Fresh => None,
            Some(room) => return Ok(room),
            None => Some(key),
        }
    } else {
        None
    };
    capacity(tx, &users).await?;
    let title = if title.is_empty() {
        default_title(&roster, direct)?
    } else {
        title
    };
    let timeline = Timeline {
        id: id()?,
        title,
        direct,
        host: roster[0].id.clone(),
        status: "active".into(),
        members: roster,
        messages: Vec::new(),
    };
    policy::validate_local(&timeline)?;
    sqlx::query("INSERT INTO croffle.local_rooms (id, dm, timeline) VALUES ($1, $2, $3)")
        .bind(&timeline.id)
        .bind(dm)
        .bind(Json(&timeline))
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO croffle.local_members (room, user_id, bot_id, bot_ids) \
         SELECT $1, user_id, min(bot_id), \
                coalesce(array_agg(bot_id ORDER BY bot_id) FILTER (WHERE bot_id IS NOT NULL), '{}') \
         FROM unnest($2::text[]) AS audience(user_id) \
         LEFT JOIN unnest($3::text[], $4::bigint[]) chosen(owner_id, bot_id) \
           ON owner_id = user_id GROUP BY user_id",
    )
    .bind(&timeline.id)
    .bind(&users)
    .bind(&owners)
    .bind(&bots)
    .execute(&mut **tx)
    .await?;
    grant_missing(tx, &timeline.id, &me, &missing).await?;
    federated::audience(tx, &timeline.id, &me).await?;
    Ok(timeline.id)
}

/// The directory has real IDs even for legacy single-bot members. Match both
/// halves of each identity before projecting the viewer's own permissions.
#[derive(Deserialize, sqlx::FromRow)]
struct Membership {
    user_id: String,
    bot_ids: Vec<i64>,
    allowed: Vec<i64>,
}

fn project(timeline: &mut Timeline, members: &[Membership]) -> Result<(), Fault> {
    let mut matched = 0;
    for member in &mut timeline.members {
        let Some(seat) = members.iter().find(|m| m.user_id == member.id) else {
            // A domain introduced later knows earlier authors only through
            // the public history. They must not acquire directory identities.
            if member.left_after.is_none() {
                return Err(Fault::Conflict);
            }
            member.allow_bots = false;
            for bot in &mut member.bots {
                bot.allow_bots = false;
            }
            continue;
        };
        matched += 1;
        let active = !timeline.direct && member.left_after.is_none();
        if let [id] = seat.bot_ids.as_slice() {
            if member.bot.is_none() || !member.bots.is_empty() {
                return Err(Fault::Conflict);
            }
            member.allow_bots = active && seat.allowed.contains(id);
        } else {
            if member.bot.is_some()
                || !member
                    .bots
                    .iter()
                    .map(|b| b.id)
                    .eq(seat.bot_ids.iter().copied())
            {
                return Err(Fault::Conflict);
            }
            member.allow_bots = false;
            for bot in &mut member.bots {
                bot.allow_bots = active && seat.allowed.contains(&bot.id);
            }
        }
    }
    if matched != members.len() {
        return Err(Fault::Conflict);
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Delivery {
    version: i64,
    delivered: i64,
    policy: i64,
    bot_id: Option<i64>,
    created: f64,
    #[sqlx(json)]
    members: Vec<Membership>,
    #[sqlx(json)]
    timeline: Timeline,
}

/// A scalar bot gaining a sibling now has an explicit address, including
/// on earlier questions. Carry just those new addresses into the original
/// private claims and outbox, never the new worker marker or a new revision.
async fn readdress(db: &mut PgConnection, room: &str) -> Result<(), Fault> {
    sqlx::query(
        "UPDATE croffle.people_requests p SET \
             question = q.msg, \
             response = CASE WHEN q.msg ? 'target_bot' AND NOT (p.question ? 'target_bot') \
                 THEN p.response || jsonb_build_object('author_bot', q.msg->'target_bot') \
                 ELSE p.response END, \
             decision = CASE WHEN q.msg ? 'target_bot' AND NOT (p.question ? 'target_bot') \
                                   AND p.decision->>'via_bot' = 'true' \
                 THEN p.decision || jsonb_build_object('author_bot', q.msg->'target_bot') \
                 ELSE p.decision END \
         FROM croffle.people_rooms r, jsonb_array_elements(r.timeline->'messages') q(msg) \
         WHERE r.id = $1 AND p.room = r.id AND p.question_id = q.msg->>'id' \
           AND q.msg <> p.question AND q.msg @> p.question",
    )
    .bind(room)
    .execute(db)
    .await?;
    Ok(())
}

/// No transaction spans databases. Newer copies win even if two refreshes
/// finish out of order. Never replace a network room or its policy.
pub(crate) async fn refresh(state: &AppState) -> Result<(), Fault> {
    let me = state.accounts.id().await?;
    let deliveries: Vec<Delivery> = sqlx::query_as(
        "SELECT m.version, m.delivered, m.policy, m.bot_id, extract(epoch FROM r.created_at)::float8 AS created, \
                coalesce(m.departure, r.timeline) AS timeline, \
                CASE WHEN m.departed THEN '[]'::jsonb ELSE (SELECT jsonb_agg(jsonb_build_object( \
                    'user_id', p.user_id, 'bot_ids', p.bot_ids, 'allowed', ARRAY( \
                       SELECT s.bot_id FROM croffle.bot_shares s WHERE s.owner_id = p.user_id \
                       AND s.bot_id = ANY(p.bot_ids) AND s.friend_id = m.user_id AND s.allow_bots))) \
                    FROM croffle.local_members p WHERE p.room = m.room) END AS members \
         FROM croffle.local_members m JOIN croffle.local_rooms r ON r.id = m.room \
         WHERE m.user_id = $1 AND m.delivered < m.version ORDER BY r.created_at",
    )
    .bind(&me)
    .fetch_all(state.accounts.control())
    .await?;
    for mut item in deliveries {
        if !item.members.is_empty() {
            project(&mut item.timeline, &item.members)?;
        }
        let owner = item
            .timeline
            .members
            .iter()
            .find(|m| m.id == me)
            .ok_or(Fault::Conflict)?;
        let rules: BTreeMap<_, _> = owner
            .bots
            .iter()
            .map(|bot| (bot.id.to_string(), ""))
            .collect();
        // Merge against the locked row, not a pre-delivery snapshot: a
        // concurrent rules edit may have committed while we were copying.
        let upsert = sqlx::query(
            "INSERT INTO croffle.people_rooms AS p \
             (id, me, bot_id, timeline, local_version, local_policy, created_at, bot_rules) \
             VALUES ($1, $2, $3, $4, $5, $6, to_timestamp($7), $8) \
             ON CONFLICT (id) DO UPDATE SET timeline = excluded.timeline, \
               local_version = excluded.local_version, local_policy = excluded.local_policy, \
               bot_id = excluded.bot_id, \
               rules = CASE WHEN excluded.bot_rules = '{}' THEN p.rules ELSE '' END, \
               bot_rules = CASE WHEN p.local_policy = excluded.local_policy THEN p.bot_rules \
                   WHEN p.bot_id IS NOT NULL AND p.bot_rules = '{}' AND excluded.bot_rules <> '{}' \
                   THEN excluded.bot_rules || jsonb_build_object(p.bot_id::text, p.rules) \
                   ELSE excluded.bot_rules || p.bot_rules END, \
               revision = p.revision + (p.local_policy <> excluded.local_policy)::int \
             WHERE p.me = excluded.me AND p.local_version < excluded.local_version",
        )
        .bind(&item.timeline.id)
        .bind(&me)
        .bind(item.bot_id)
        .bind(Json(&item.timeline))
        .bind(item.version)
        .bind(item.policy)
        .bind(item.created)
        .bind(Json(rules));
        let history = item.delivered < 0 && owner.joined_after != 0;
        let addresses = item.bot_id.is_some()
            && item.policy > 0
            && item.timeline.messages.iter().any(|msg| {
                msg.target.as_ref() == Some(&me)
                    && (msg.target_bot.is_some() || msg.author_bot.is_some())
            });
        if history || addresses {
            let mut tx = state.pool.begin().await?;
            if upsert.execute(&mut *tx).await?.rows_affected() == 1 {
                // The insert trigger indexes the entire snapshot. Suppress
                // pre-join mentions but keep posts received since admission.
                if history {
                    sqlx::query("DELETE FROM croffle.inbox_posts WHERE room = $1 AND pos < $2")
                        .bind(&item.timeline.id)
                        .bind(owner.joined_after as i32)
                        .execute(&mut *tx)
                        .await?;
                }
                if addresses {
                    readdress(&mut tx, &item.timeline.id).await?;
                }
            }
            tx.commit().await?;
        } else {
            upsert.execute(&state.pool).await?;
        }
        sqlx::query(
            "UPDATE croffle.local_members SET delivered = $3 \
             WHERE room = $1 AND user_id = $2 AND delivered < $3",
        )
        .bind(&item.timeline.id)
        .bind(&me)
        .bind(item.version)
        .execute(state.accounts.control())
        .await?;
    }
    Ok(())
}

pub(super) async fn close(state: &AppState, room: &str) -> Result<(), Fault> {
    let me = state.accounts.id().await?;
    let mut tx = state.accounts.control().begin().await?;
    let origin: Option<String> = sqlx::query_scalar(
        "SELECT r.origin FROM croffle.local_rooms r JOIN croffle.local_members m ON m.room = r.id \
         WHERE r.id = $1 AND m.user_id = $2 AND NOT m.departed AND r.status = 'active' \
           AND (m.bot_id IS NULL OR r.timeline->>'direct' IS NULL) FOR UPDATE OF r",
    )
    .bind(room)
    .bind(&me)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Conflict)?;
    if let Some(origin) = origin {
        federated::leave(&mut tx, &origin, room, &me).await?;
    } else {
        depart(&mut tx, room, &me).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Only the ordering engine decides where the departing member's history
/// stops. A private Ask or the final two active seats close together.
async fn depart(db: &mut PgConnection, room: &str, actor: &str) -> Result<(), Fault> {
    let (Json(mut timeline), origin) = current(db, room).await?;
    if origin.is_some() {
        return Err(Fault::Forbidden);
    }
    let active = timeline
        .members
        .iter()
        .filter(|m| m.left_after.is_none())
        .count();
    let member = timeline
        .members
        .iter_mut()
        .find(|m| m.id == actor && m.left_after.is_none())
        .ok_or(Fault::Forbidden)?;
    if timeline.direct && member.has_bots() {
        return Err(Fault::Forbidden);
    }
    if active == 2 {
        timeline.status = "closed".into();
    } else {
        member.left_after = Some(timeline.messages.len());
    }
    sqlx::query("UPDATE croffle.local_rooms SET timeline = $2 WHERE id = $1")
        .bind(room)
        .bind(Json(&timeline))
        .execute(&mut *db)
        .await?;
    federated::departure(db, room, actor).await
}

/// Hold the private policy and device locks through publication. When the
/// primary user posts, both sides of the operation use the same transaction.
pub(super) async fn publish(
    state: &AppState,
    tx: &mut PgConnection,
    local: &Local,
    publication: Publication,
) -> Result<(), Fault> {
    if state.accounts.is_primary() {
        return append_as(
            tx,
            &local.room.id,
            &local.me,
            Authority::Workspace(local),
            publication,
        )
        .await;
    }
    let mut control = state.accounts.control().begin().await?;
    append_as(
        &mut control,
        &local.room.id,
        &local.me,
        Authority::Workspace(local),
        publication,
    )
    .await?;
    control.commit().await?;
    Ok(())
}

async fn current(
    db: &mut PgConnection,
    room: &str,
) -> Result<(Json<Timeline>, Option<String>), Fault> {
    sqlx::query_as(
        "SELECT timeline, origin FROM croffle.local_rooms WHERE id = $1 AND status = 'active' FOR UPDATE",
    )
    .bind(room)
    .fetch_optional(db)
    .await?
    .ok_or(Fault::Conflict)
}

/// A private app turn's bot already wrote the exact public question the
/// device approved. Do not run another model over it. The caller holds the
/// device, turn, both users and both grants through the commit of `chat`.
pub(crate) async fn post_question(
    db: &mut PgConnection,
    room: &str,
    author: &str,
    target: String,
    text: String,
) -> Result<String, Fault> {
    let message = Message::question(author.to_owned(), Some(target), text, true)?;
    let id = message.id.clone();
    append_as(
        db,
        room,
        author,
        Authority::Proposal,
        Publication::Single(message),
    )
    .await?;
    Ok(id)
}

enum Authority<'a> {
    Workspace(&'a Local),
    Proposal,
    Peer,
}

/// The verified peer already checked the author's workspace policy. It
/// cannot order a post on our guest copies or impersonate a local account.
async fn append_remote(
    db: &mut PgConnection,
    room: &str,
    author: &str,
    publication: Publication,
) -> Result<(), Fault> {
    append_as(db, room, author, Authority::Peer, publication).await
}

async fn append_as(
    db: &mut PgConnection,
    room: &str,
    author: &str,
    authority: Authority<'_>,
    publication: Publication,
) -> Result<(), Fault> {
    let (Json(mut timeline), origin) = current(db, room).await?;
    let local = match authority {
        Authority::Workspace(local) => Some(local),
        Authority::Peer if origin.is_some() => return Err(Fault::Forbidden),
        Authority::Proposal if timeline.direct => return Err(Fault::Forbidden),
        _ => None,
    };
    // Revocation and changes to grant rules take the same room lock. Each
    // selected bot still needs a grant to everyone else, even for a question
    // from its owner. Only a delegated question needs allow_bots as well.
    let members: Vec<Membership> = sqlx::query_as(
        "WITH pairs AS (SELECT * FROM croffle.room_pairs(ARRAY( \
             SELECT user_id FROM croffle.local_members WHERE room = $1 AND NOT departed))) \
         SELECT m.user_id, m.bot_ids, \
            CASE WHEN $5 AND EXISTS (SELECT FROM croffle.remote_people WHERE id = m.user_id) \
                 THEN m.bot_ids ELSE ARRAY(SELECT s.bot_id FROM croffle.bot_shares s \
                 WHERE s.owner_id = m.user_id AND s.bot_id = ANY(m.bot_ids) \
                   AND s.friend_id = $2 AND s.allow_bots) END AS allowed \
         FROM croffle.local_members m WHERE m.room = $1 \
           AND (m.user_id <> $2 OR (NOT m.departed \
                AND (NOT $5 OR EXISTS (SELECT FROM croffle.remote_people WHERE id = m.user_id)) \
                AND ($3::bigint IS NULL OR (m.policy = $3 AND m.bot_id IS NOT DISTINCT FROM $4)))) \
           AND (SELECT count(*) FROM croffle.local_grants($6) s \
                JOIN pairs p ON p.owner_id = s.owner_id AND p.friend_id = s.friend_id \
                WHERE s.owner_id = m.user_id AND s.bot_id = ANY(m.bot_ids)) \
               = cardinality(m.bot_ids) * (SELECT count(*) FROM pairs WHERE owner_id = m.user_id) \
         FOR SHARE OF m",
    )
    .bind(room)
    .bind(author)
    .bind(local.and_then(|l| l.local_policy))
    .bind(local.and_then(|l| l.bot_id))
    // Remote-to-remote delegation is checked at both endpoints, not by
    // projecting either participant's private grants onto a third domain.
    .bind(matches!(authority, Authority::Peer))
    // Neither private Ask nor proposals from private turns can use room access.
    .bind((!matches!(authority, Authority::Proposal) && !timeline.direct).then_some(room))
    .fetch_all(&mut *db)
    .await?;
    project(&mut timeline, &members)?;
    let before = timeline.messages.len();
    match publication {
        Publication::Single(msg) => {
            if msg.author != author {
                return Err(Fault::Forbidden);
            }
            policy::append_local(&mut timeline, msg)?;
        }
        Publication::Batch(messages) => {
            if messages.iter().any(|msg| msg.author != author) {
                return Err(Fault::Forbidden);
            }
            policy::append_batch_local(&mut timeline, messages)?;
        }
    }
    if timeline.messages.len() != before {
        for member in &mut timeline.members {
            member.allow_bots = false;
            for bot in &mut member.bots {
                bot.allow_bots = false;
            }
        }
        if let Some(origin) = origin {
            return federated::submit(db, &origin, &timeline, before).await;
        }
        sqlx::query("UPDATE croffle.local_rooms SET timeline = $2 WHERE id = $1")
            .bind(&timeline.id)
            .bind(Json(&timeline))
            .execute(&mut *db)
            .await?;
        federated::broadcast(db, room).await?;
    }
    Ok(())
}

#[derive(Serialize, sqlx::FromRow)]
pub(in crate::people) struct Disclosure {
    friend_id: String,
    rules: String,
}

/// Rules flow only to their author's model. A caller-chosen remote roster
/// must never be interpreted as a list of friends, even if IDs coincide.
pub(in crate::people) async fn disclosure(
    state: &AppState,
    local: &Local,
    bot: i64,
) -> Result<Vec<Disclosure>, Fault> {
    let Some(policy) = local.local_policy else {
        return Ok(Vec::new());
    };
    let me = state.accounts.id().await?;
    if me != local.me {
        return Err(Fault::Forbidden);
    }
    let rules: Vec<Disclosure> = sqlx::query_as(
        "SELECT s.friend_id, s.rules FROM croffle.local_members m \
         JOIN croffle.local_rooms r ON r.id = m.room \
         JOIN croffle.local_members p ON p.room = m.room AND p.user_id <> m.user_id AND NOT p.departed \
         JOIN croffle.local_grants($5) s ON s.owner_id = m.user_id AND s.bot_id = $3 \
             AND s.friend_id = p.user_id \
         WHERE m.room = $1 AND m.user_id = $2 AND $3 = ANY(m.bot_ids) AND m.policy = $4 \
           AND NOT m.departed AND r.status = 'active' ORDER BY s.friend_id",
    )
    .bind(&local.room.id)
    .bind(&me)
    .bind(bot)
    .bind(policy)
    .bind((!local.room.direct).then_some(&local.room.id))
    .fetch_all(state.accounts.control())
    .await?;
    let mut active = local.room.members.iter().filter(|m| m.left_after.is_none());
    if rules.len() + 1 != active.clone().count()
        || !active.all(|m| m.id == me || rules.iter().any(|r| r.friend_id == m.id))
    {
        return Err(Fault::Conflict);
    }
    Ok(rules)
}
