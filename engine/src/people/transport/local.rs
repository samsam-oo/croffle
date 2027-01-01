//! The control database owns the audience and the public log, with the times
//! and quotes of its posts. A workspace pulls only its own deliveries. Only
//! it sees its private requests and drafts. There are no credentials or HTTP
//! exchanges between workspaces.

mod expand;
mod federated;
mod questions;

use std::collections::BTreeMap;

use serde::Deserialize;
use sqlx::types::Json;
use sqlx::{PgConnection, Postgres, Transaction};

use super::super::files::{self, Uploads};
use super::super::{Local, Period, RoomBot, edits, log};
use super::{AppState, Fault, MAX_ROOMS, Member, Message, Publication, Timeline, id, policy};

pub(crate) use expand::{expand, roster};
pub(crate) use federated::{
    PendingPost, closures, deliverable, discard, outdated_crowd, outdated_guests, receive,
    rejected, resend, sever, simplify, unsent, waiting, withdrawn,
};
pub(in crate::people) use questions::posted;
pub(crate) use questions::{Ask, Place, Spot, ask, private_chats, review, shared_rooms};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChatMode {
    Shared,
    Fresh,
    Direct,
    /// Another private chat with the same bot, beside those there are.
    Question,
}

/// A chat to open, unless its mode finds one that is there.
struct Opening {
    /// Of the chat, if it is a new one.
    id: String,
    /// The others, with the bots of theirs that take part.
    members: Vec<(String, Vec<i64>)>,
    /// Those of whoever opens it.
    bot_ids: Vec<i64>,
    title: String,
    mode: ChatMode,
    /// Bots the opener may add without having shared them.
    owned: Vec<(i64, String)>,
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
    if members.len() > policy::MAX_MEMBERS
        || members.iter().map(|(_, ids)| ids.len()).sum::<usize>() > policy::MAX_BOTS
    {
        return Err(Fault::Invalid);
    }
    normalize_seats(members)
}

/// The same for everyone who is or was in a room.
fn normalize_seats(members: &mut [(String, Vec<i64>)]) -> Result<(), Fault> {
    if !(2..=policy::MAX_PERIODS).contains(&members.len())
        || members.iter().any(|(_, ids)| ids.len() > policy::MAX_BOTS)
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
                    let member = current?
                        .members
                        .iter()
                        .find(|m| m.id == id && m.left_after.is_none())?;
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
            earlier: Vec::new(),
            bot,
            allow_bots: false,
            bots,
        });
    }
    Ok((roster, missing))
}

/// Admission still holds every user lock. Never add permissions for a
/// different owner.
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

/// Whether nobody chose the name of `room`, so that it lists who is there.
pub(in crate::people) fn unnamed(room: &Timeline) -> bool {
    !policy::noted(room)
        && default_title(&room.members, room.direct).is_ok_and(|title| title == room.title)
}

/// A private chat with someone's bot counts only for who opened it: the owner
/// neither sees nor can close it.
async fn capacity(tx: &mut Transaction<'_, Postgres>, users: &[&str]) -> Result<(), Fault> {
    let full: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.local_members m \
         JOIN croffle.local_rooms r ON r.id = m.room WHERE m.user_id = ANY($1) \
         AND NOT m.departed AND r.status = 'active' \
         AND (m.bot_id IS NULL OR r.timeline->>'direct' IS NULL) \
         GROUP BY m.user_id HAVING count(*) >= $2)",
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
    members: Vec<(String, Vec<i64>)>,
    bot_ids: Vec<i64>,
    title: String,
    mode: ChatMode,
    owned: Vec<(i64, String)>,
) -> Result<String, Fault> {
    let me = state.accounts.id().await?;
    let opening = Opening {
        id: id()?,
        members,
        bot_ids,
        title,
        mode,
        owned,
    };
    open(tx, me, opening).await
}

async fn open(
    tx: &mut Transaction<'_, Postgres>,
    me: String,
    opening: Opening,
) -> Result<String, Fault> {
    let Opening {
        id,
        mut members,
        bot_ids,
        title,
        mode,
        owned,
    } = opening;
    if mode != ChatMode::Fresh && !owned.is_empty() {
        return Err(Fault::Invalid);
    }
    let direct = matches!(mode, ChatMode::Direct | ChatMode::Question);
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
            Some(_) if matches!(mode, ChatMode::Fresh | ChatMode::Question) => None,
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
        id,
        title,
        direct,
        host: roster[0].id.clone(),
        status: "active".into(),
        members: roster,
        messages: Vec::new(),
        past: 0,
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
/// halves of each identity before delivery or publication.
#[derive(Deserialize, sqlx::FromRow)]
struct Membership {
    user_id: String,
    bot_ids: Vec<i64>,
}

fn check_members(timeline: &Timeline, members: &[Membership]) -> Result<(), Fault> {
    let mut matched = 0;
    for member in &timeline.members {
        let Some(seat) = members.iter().find(|m| m.user_id == member.id) else {
            // A domain introduced later knows earlier authors only through
            // the public history. They must not acquire directory identities.
            if member.left_after.is_none() {
                return Err(Fault::Conflict);
            }
            continue;
        };
        matched += 1;
        if seat.bot_ids.len() == 1 {
            if member.bot.is_none() || !member.bots.is_empty() {
                return Err(Fault::Conflict);
            }
        } else if member.bot.is_some()
            || !member
                .bots
                .iter()
                .map(|b| b.id)
                .eq(seat.bot_ids.iter().copied())
        {
            return Err(Fault::Conflict);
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
    sent_at: Vec<i64>,
    #[sqlx(json)]
    quotes: BTreeMap<String, String>,
    replies: bool,
    /// How far each member has read, for everyone still there.
    reads: serde_json::Value,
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
         FROM croffle.people_rooms r, jsonb_array_elements( \
             croffle.room_document(r.timeline, r.past)->'messages') q(msg) \
         WHERE r.id = $1 AND p.room = r.id AND p.question_id = q.msg->>'id' \
           AND q.msg <> p.question AND q.msg @> p.question",
    )
    .bind(room)
    .execute(db)
    .await?;
    Ok(())
}

/// What an open copy lacks when everyone in the room is as it knows them.
#[derive(sqlx::FromRow)]
struct News {
    version: i64,
    policy: i64,
    bot_id: Option<i64>,
    /// The document without its messages.
    header: serde_json::Value,
    #[sqlx(json)]
    messages: Vec<Message>,
    sent_at: Vec<i64>,
    quotes: serde_json::Value,
    replies: bool,
    reads: serde_json::Value,
}

/// Brings the copy of `room` up to date by its new messages alone. False if
/// that takes the whole document: the first copy, or another list of members.
async fn follow(state: &AppState, me: &str, room: &str) -> Result<bool, Fault> {
    let held: Option<(i64, i32, serde_json::Value)> = sqlx::query_as(
        "SELECT local_version, cardinality(sent_at), timeline->'members' \
         FROM croffle.people_rooms WHERE id = $1 AND me = $2 AND local_version IS NOT NULL",
    )
    .bind(room)
    .bind(me)
    .fetch_optional(&state.pool)
    .await?;
    let Some((held, count, members)) = held else {
        return Ok(false);
    };
    let news: Option<News> = sqlx::query_as(
        "SELECT m.version, m.policy, m.bot_id, jsonb_set(r.timeline, '{messages}', '[]') AS header, \
                new.messages, r.sent_at[$3 + 1:] AS sent_at, new.quotes, \
                croffle.room_quotable(r.id) AS replies, \
                coalesce((SELECT jsonb_object_agg(p.user_id, p.read_seq) FROM croffle.local_members p \
                    WHERE p.room = m.room AND NOT p.departed AND p.read_seq > 0), '{}') AS reads \
         FROM croffle.local_members m JOIN croffle.local_rooms r ON r.id = m.room \
         CROSS JOIN LATERAL (SELECT coalesce(jsonb_agg(msg ORDER BY n), '[]') AS messages, \
                 coalesce(jsonb_object_agg(msg->>'id', r.quotes->(msg->>'id')) \
                     FILTER (WHERE r.quotes ? (msg->>'id')), '{}') AS quotes \
             FROM croffle.room_messages(r.timeline, r.past, r.past_count, $3)) new \
         WHERE m.room = $1 AND m.user_id = $2 AND NOT m.departed AND m.delivered >= 0 \
             AND m.delivered < m.version AND r.last_seq >= $3 AND r.timeline->'members' = $4",
    )
    .bind(room)
    .bind(me)
    .bind(count)
    .bind(members)
    .fetch_optional(state.accounts.control())
    .await?;
    let Some(news) = news else {
        return Ok(false);
    };
    if held < news.version {
        // Without an answer or a change there is nothing new to look at for the
        // cards of a room whose earlier messages were.
        let plain = news
            .messages
            .iter()
            .all(|m| m.reply_to.is_none() && m.of.is_none());
        let changed = sqlx::query(
            "UPDATE croffle.people_rooms p SET \
                 timeline = jsonb_set($3, '{messages}', (p.timeline->'messages') || $4), \
                 sent_at = p.sent_at || $5, quotes = p.quotes || $6, replies = $7, \
                 reads = croffle.merge_reads(p.reads, $8), local_version = $9, local_policy = $10, \
                 bot_id = $11, revision = p.revision + (p.local_policy <> $10)::int, \
                 offers_seen = CASE WHEN $12 AND p.offers_seen = p.version \
                         AND p.status = $3->>'status' \
                     THEN p.version + 100 * cardinality($5) ELSE p.offers_seen END \
             WHERE p.id = $1 AND p.me = $2 AND p.local_version = $13",
        )
        .bind(room)
        .bind(me)
        .bind(news.header)
        .bind(Json(&news.messages))
        .bind(&news.sent_at)
        .bind(news.quotes)
        .bind(news.replies)
        .bind(news.reads)
        .bind(news.version)
        .bind(news.policy)
        .bind(news.bot_id)
        .bind(plain)
        .bind(held)
        .execute(&state.pool)
        .await?;
        if changed.rows_affected() == 0 {
            return Ok(false);
        }
        changed_here(state, room).await;
    } else {
        // Whoever was first may not be done with the log.
        log::follow(state, room).await;
    }
    delivered(state, me, room, news.version).await?;
    Ok(true)
}

/// What follows from a new version of the copy of `room`.
async fn changed_here(state: &AppState, room: &str) {
    // Before the log, so that a card is there when its offer alerts.
    super::super::questions::follow(state, room).await;
    log::follow(state, room).await;
    state
        .changes
        .publish(croffle_proto::v1::RpcMethod::PeopleChange);
}

async fn delivered(state: &AppState, me: &str, room: &str, version: i64) -> Result<(), Fault> {
    sqlx::query(
        "UPDATE croffle.local_members SET delivered = $3 \
         WHERE room = $1 AND user_id = $2 AND delivered < $3",
    )
    .bind(room)
    .bind(me)
    .bind(version)
    .execute(state.accounts.control())
    .await?;
    Ok(())
}

/// No transaction spans databases. Newer copies win even if two refreshes
/// finish out of order. Never replace a network room.
pub(crate) async fn refresh(state: &AppState) -> Result<(), Fault> {
    let me = state.accounts.id().await?;
    let waiting: Vec<String> = sqlx::query_scalar(
        "SELECT m.room FROM croffle.local_members m JOIN croffle.local_rooms r ON r.id = m.room \
         WHERE m.user_id = $1 AND m.delivered < m.version ORDER BY r.created_at",
    )
    .bind(&me)
    .fetch_all(state.accounts.control())
    .await?;
    let mut whole = Vec::new();
    for room in waiting {
        // Another refresh can be first, and leave less to add.
        if !follow(state, &me, &room).await? && !follow(state, &me, &room).await? {
            whole.push(room);
        }
    }
    if whole.is_empty() {
        return Ok(());
    }
    let deliveries: Vec<Delivery> = sqlx::query_as(
        "SELECT m.version, m.delivered, m.policy, m.bot_id, extract(epoch FROM r.created_at)::float8 AS created, \
                coalesce(m.departure, croffle.room_document(r.timeline, r.past)) AS timeline, \
                CASE WHEN m.departed THEN '[]'::jsonb ELSE (SELECT jsonb_agg(jsonb_build_object( \
                    'user_id', p.user_id, 'bot_ids', p.bot_ids)) \
                    FROM croffle.local_members p WHERE p.room = m.room) END AS members, \
                r.sent_at, r.quotes, NOT m.departed AND croffle.room_quotable(r.id) AS replies, \
                coalesce((SELECT jsonb_object_agg(p.user_id, p.read_seq) FROM croffle.local_members p \
                    WHERE p.room = m.room AND NOT m.departed AND NOT p.departed AND p.read_seq > 0), \
                    '{}') AS reads \
         FROM croffle.local_members m JOIN croffle.local_rooms r ON r.id = m.room \
         WHERE m.user_id = $1 AND m.delivered < m.version AND m.room = ANY($2) \
         ORDER BY r.created_at",
    )
    .bind(&me)
    .bind(&whole)
    .fetch_all(state.accounts.control())
    .await?;
    for mut item in deliveries {
        let mut changed = false;
        let messages = &item.timeline.messages;
        if item.members.is_empty() {
            // The room may have gone on since this member's frozen copy.
            item.sent_at.truncate(messages.len());
            item.quotes
                .retain(|id, _| messages.iter().any(|m| m.id == *id));
        } else {
            check_members(&item.timeline, &item.members)?;
        }
        let owner = item
            .timeline
            .members
            .iter()
            .find(|m| m.id == me)
            .ok_or(Fault::Conflict)?;
        let upsert = sqlx::query(
            "INSERT INTO croffle.people_rooms AS p \
             (id, me, bot_id, timeline, local_version, local_policy, created_at, \
              sent_at, quotes, replies, reads) \
             VALUES ($1, $2, $3, $4, $5, $6, to_timestamp($7), $8, $9, $10, $11) \
             ON CONFLICT (workspace_id, id) DO UPDATE SET timeline = excluded.timeline, \
               past = excluded.past, past_count = excluded.past_count, \
               sent_at = excluded.sent_at, quotes = excluded.quotes, replies = excluded.replies, \
               reads = croffle.merge_reads(p.reads, excluded.reads), \
               local_version = excluded.local_version, local_policy = excluded.local_policy, \
               bot_id = excluded.bot_id, \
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
        .bind(&item.sent_at)
        .bind(Json(&item.quotes))
        .bind(item.replies)
        .bind(&item.reads);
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
                changed = true;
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
            changed |= upsert.execute(&state.pool).await?.rows_affected() != 0;
        }
        if changed {
            changed_here(state, &item.timeline.id).await;
            if history {
                // The chat of whoever comes back leaves the archive.
                state
                    .changes
                    .publish(croffle_proto::v1::RpcMethod::ChatTreeChange);
            }
        } else {
            // Whoever was first may not be done with the log.
            log::follow(state, &item.timeline.id).await;
        }
        delivered(state, &me, &item.timeline.id, item.version).await?;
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
    log::deliver(&state.accounts, room);
    Ok(())
}

/// Only the ordering engine decides where the departing member's history
/// stops. A private Ask or the final two active seats close together.
async fn depart(db: &mut PgConnection, room: &str, actor: &str) -> Result<(), Fault> {
    let (mut timeline, origin) = recent(db, room).await?;
    if origin.is_some() {
        return Err(Fault::Forbidden);
    }
    let active = timeline
        .members
        .iter()
        .filter(|m| m.left_after.is_none())
        .count();
    let count = timeline.count();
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
        member.left_after = Some(count);
    }
    sqlx::query(
        "UPDATE croffle.local_rooms \
         SET timeline = jsonb_set($2, '{messages}', timeline->'messages') WHERE id = $1",
    )
    .bind(room)
    .bind(Json(header(timeline)))
    .execute(&mut *db)
    .await?;
    federated::departure(db, room, actor).await
}

/// Hold the workspace room and device locks through publication. When the
/// primary user posts, both sides of the operation use the same transaction.
/// The engine keeps the files before the room is held, and nothing when the
/// post is refused. `control` is the directory's side, `None` for the primary
/// user.
pub(super) async fn publish(
    mut control: Option<Transaction<'static, Postgres>>,
    tx: &mut PgConnection,
    local: &Local,
    publication: Publication,
    quote: Option<&str>,
    uploads: Option<Uploads>,
) -> Result<(), Fault> {
    if let Some(Uploads { device, files }) = uploads {
        for file in &files {
            let data = files::take(tx, device, file).await?;
            let db = control.as_deref_mut().unwrap_or(&mut *tx);
            files::keep(db, &local.room.id, file, &data).await?;
        }
    }
    append_as(
        control.as_deref_mut().unwrap_or(tx),
        &local.room.id,
        &local.me,
        Authority::Workspace(local),
        publication,
        quote,
    )
    .await?;
    if let Some(control) = control {
        control.commit().await?;
    }
    Ok(())
}

async fn current(
    db: &mut PgConnection,
    room: &str,
) -> Result<(Json<Timeline>, Option<String>), Fault> {
    sqlx::query_as(
        "SELECT croffle.room_document(timeline, past), origin FROM croffle.local_rooms \
         WHERE id = $1 AND status = 'active' FOR UPDATE",
    )
    .bind(room)
    .fetch_optional(db)
    .await?
    .ok_or(Fault::Conflict)
}

/// As [`current`], but with the latest messages only.
async fn recent(db: &mut PgConnection, room: &str) -> Result<(Timeline, Option<String>), Fault> {
    let (Json(mut timeline), past, origin): (Json<Timeline>, i32, _) = sqlx::query_as(
        "SELECT timeline, past_count, origin FROM croffle.local_rooms \
         WHERE id = $1 AND status = 'active' FOR UPDATE",
    )
    .bind(room)
    .fetch_optional(db)
    .await?
    .ok_or(Fault::Conflict)?;
    timeline.past = past as usize;
    Ok((timeline, origin))
}

/// Whether one of `messages` is, or shares its batch with, one before the
/// latest messages of the room.
async fn repeats(db: &mut PgConnection, room: &str, messages: &[Message]) -> Result<bool, Fault> {
    let known: Vec<serde_json::Value> = messages
        .iter()
        .map(|m| serde_json::json!([{"id": m.id}]))
        .chain(
            messages
                .first()
                .and_then(|m| m.batch.as_ref())
                .map(|batch| serde_json::json!([{"batch": batch}])),
        )
        .collect();
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM croffle.local_rooms r, unnest($2::jsonb[]) known \
         WHERE r.id = $1 AND r.past @> known)",
    )
    .bind(room)
    .bind(known)
    .fetch_one(db)
    .await?)
}

/// What a room is without its messages.
fn header(mut timeline: Timeline) -> Timeline {
    timeline.messages = Vec::new();
    timeline
}

/// Adds the messages of `room` from index `from` on to the directory's
/// document, which nothing else has changed since it was locked.
async fn extend(
    db: &mut PgConnection,
    room: &Timeline,
    from: usize,
    origin: Option<&str>,
    quote: Option<&str>,
) -> Result<(), Fault> {
    let added = &room.messages[from..];
    let quotes: BTreeMap<&str, &str> = quote
        .into_iter()
        .flat_map(|quote| added.iter().map(move |m| (m.id.as_str(), quote)))
        .collect();
    let changed = sqlx::query(
        "UPDATE croffle.local_rooms SET quotes = quotes || $4, \
             timeline = jsonb_set(jsonb_set(timeline, '{title}', to_jsonb($2::text)), \
                 '{messages}', (timeline->'messages') || $3) \
         WHERE id = $1 AND origin IS NOT DISTINCT FROM $5",
    )
    .bind(&room.id)
    .bind(&room.title)
    .bind(Json(added))
    .bind(Json(&quotes))
    .bind(origin)
    .execute(db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(Fault::Forbidden);
    }
    Ok(())
}

/// Check bot IDs and capability at the receiving engine as well as the
/// submitting workspace. A singleton label never authenticates a bot ID.
async fn check_reactions(
    db: &mut PgConnection,
    timeline: &Timeline,
    messages: &[Message],
    from: usize,
    ordering: bool,
) -> Result<(), Fault> {
    if ordering
        && ((messages.iter().any(edits::is_change)
            && !crate::federation::room_supports(db, &timeline.id, edits::FEATURE).await?)
            || (messages.iter().any(edits::needs_reactions)
                && !crate::federation::room_supports(db, &timeline.id, edits::REACTIONS).await?))
    {
        return Err(Fault::Forbidden);
    }
    if messages.iter().any(|m| m.kind == edits::REACT && m.via_bot) {
        let seats: Vec<(String, Vec<i64>)> =
            sqlx::query_as("SELECT user_id, bot_ids FROM croffle.local_members WHERE room = $1")
                .bind(&timeline.id)
                .fetch_all(&mut *db)
                .await?;
        edits::check_seats(timeline, messages, &seats, from)?;
        for message in messages
            .iter()
            .filter(|m| m.kind == edits::REACT && m.via_bot)
        {
            let denied: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM croffle.local_members p \
                 WHERE p.room = $1 AND p.user_id <> $2 AND NOT p.departed \
                   AND EXISTS (SELECT FROM croffle.users WHERE id = $2 OR id = p.user_id) \
                   AND NOT EXISTS (SELECT FROM croffle.local_grants($4) g \
                       WHERE g.owner_id = $2 AND g.friend_id = p.user_id AND g.bot_id = $3))",
            )
            .bind(&timeline.id)
            .bind(&message.author)
            .bind(message.author_bot)
            .bind((!timeline.direct).then_some(timeline.id.as_str()))
            .fetch_one(&mut *db)
            .await?;
            if denied {
                return Err(Fault::Forbidden);
            }
        }
    }
    Ok(())
}

enum Authority<'a> {
    Workspace(&'a Local),
    /// A device approved the exact text for the exact place ([`questions`]).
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
    append_as(db, room, author, Authority::Peer, publication, None).await
}

/// The quote covers every question of a batch, which is one post to its
/// author. The database dates the posts (see `room_times` in 0166).
async fn append_as(
    db: &mut PgConnection,
    room: &str,
    author: &str,
    authority: Authority<'_>,
    publication: Publication,
    quote: Option<&str>,
) -> Result<(), Fault> {
    let (mut timeline, origin) = recent(db, room).await?;
    let added = match &publication {
        Publication::Single(message) => std::slice::from_ref(&**message),
        Publication::Batch(messages) => messages,
    };
    if timeline.past > 0
        && (!policy::recent(&timeline, added, quote) || repeats(db, room, added).await?)
    {
        (Json(timeline), _) = current(db, room).await?;
    }
    let local = match authority {
        Authority::Workspace(local) => Some(local),
        Authority::Peer if origin.is_some() => return Err(Fault::Forbidden),
        _ => None,
    };
    // Revocation and changes to grants take the same room lock. Each
    // selected bot still needs a grant to everyone else, even for a question
    // from its owner.
    let members: Vec<Membership> = sqlx::query_as(
        "WITH pairs AS (SELECT * FROM croffle.room_pairs(ARRAY( \
             SELECT user_id FROM croffle.local_members WHERE room = $1 AND NOT departed))) \
         SELECT m.user_id, m.bot_ids \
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
    .bind(matches!(authority, Authority::Peer))
    // Private Ask cannot use room access.
    .bind((!timeline.direct).then_some(room))
    .fetch_all(&mut *db)
    .await?;
    check_members(&timeline, &members)?;
    check_reactions(db, &timeline, added, timeline.count(), origin.is_none()).await?;
    // Whether every server in the room takes notes, quotes and times inside a
    // message.
    let capable = crate::federation::room_supports(db, room, "room_log").await?;
    let files = crate::federation::room_supports(db, room, files::FEATURE).await?;
    if let Some(quote) = quote {
        let allowed = capable
            || sqlx::query_scalar::<_, bool>("SELECT croffle.room_quotable($1)")
                .bind(room)
                .fetch_one(&mut *db)
                .await?;
        if !allowed {
            return Err(Fault::Forbidden);
        }
        if !timeline.messages.iter().any(|m| m.id == quote) {
            return Err(Fault::Invalid);
        }
    }
    let now = if capable && origin.is_none() {
        sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint")
            .fetch_one(&mut *db)
            .await?
    } else {
        None
    };
    let before = timeline.messages.len();
    match publication {
        Publication::Single(mut msg) => {
            if msg.author != author {
                return Err(Fault::Forbidden);
            }
            policy::equip(std::slice::from_mut(&mut *msg), capable, files, quote, now)?;
            policy::append_local(&mut timeline, *msg)?;
        }
        Publication::Batch(mut messages) => {
            if messages.iter().any(|msg| msg.author != author) {
                return Err(Fault::Forbidden);
            }
            policy::equip(&mut messages, capable, files, quote, now)?;
            policy::append_batch_local(&mut timeline, messages)?;
        }
    }
    if timeline.messages.len() != before {
        if let Some(origin) = origin {
            return federated::submit(db, &origin, &timeline, before).await;
        }
        extend(db, &timeline, before, None, quote).await?;
        files::expect(db, room, &timeline.messages, before).await?;
        federated::broadcast(db, room).await?;
    }
    Ok(())
}

/// Check the acting bot's access for the exact audience before generation.
/// Invitation rooms have their own admission, not directory friendships.
pub(in crate::people) async fn authorize_audience(
    state: &AppState,
    local: &Local,
    bot: i64,
) -> Result<(), Fault> {
    let Some(policy) = local.local_policy else {
        return Ok(());
    };
    let me = state.accounts.id().await?;
    if me != local.me {
        return Err(Fault::Forbidden);
    }
    // Keep a row even for an ungranted seat so a stale roster cannot hide it.
    let grants: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT s.friend_id FROM croffle.local_members m \
         JOIN croffle.local_rooms r ON r.id = m.room \
         JOIN croffle.local_members p ON p.room = m.room AND p.user_id <> m.user_id AND NOT p.departed \
         LEFT JOIN croffle.local_grants($5) s ON s.owner_id = m.user_id AND s.bot_id = $3 \
             AND s.friend_id = p.user_id \
         WHERE m.room = $1 AND m.user_id = $2 AND $3 = ANY(m.bot_ids) AND m.policy = $4 \
           AND NOT m.departed AND r.status = 'active'",
    )
    .bind(&local.room.id)
    .bind(&me)
    .bind(bot)
    .bind(policy)
    .bind((!local.room.direct).then_some(&local.room.id))
    .fetch_all(state.accounts.control())
    .await?;
    let mut active = local.room.members.iter().filter(|m| m.left_after.is_none());
    if grants.len() + 1 != active.clone().count()
        || !active.all(|m| m.id == me || grants.iter().flatten().any(|id| id == &m.id))
    {
        return Err(Fault::Conflict);
    }
    Ok(())
}
