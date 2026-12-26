//! The control database owns the frozen audience and the public log. A
//! workspace pulls only its own deliveries. Only it sees its private room
//! policy, requests and drafts. There are no credentials or HTTP exchanges
//! between workspaces.

use serde::Serialize;
use sqlx::types::Json;
use sqlx::{PgConnection, Postgres, Transaction};

use super::super::Local;
use super::{AppState, Fault, MAX_ROOMS, Member, Message, Timeline, id, policy};

/// The caller holds the initiating device lock. Lock users in directory
/// order, as for social changes, to serialize admission and revocation.
pub(crate) async fn chat(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    mut members: Vec<(String, Option<i64>)>,
    bot_id: Option<i64>,
    title: String,
) -> Result<String, Fault> {
    if !title.is_empty() {
        policy::label(&title, 120)?;
    }
    members.push((state.accounts.id().await?, bot_id));
    members.sort_unstable();
    let users: Vec<_> = members.iter().map(|(user, _)| user.as_str()).collect();
    let names: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, name FROM croffle.users WHERE id = ANY($1) AND provisioned AND NOT suspended \
         ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(&users)
    .fetch_all(&mut **tx)
    .await?;
    if names.len() != users.len() {
        return Err(Fault::Forbidden);
    }
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.friends \
         WHERE left_id = ANY($1) AND right_id = ANY($1) AND accepted",
    )
    .bind(&users)
    .fetch_one(&mut **tx)
    .await?;
    if count != (users.len() * (users.len() - 1) / 2) as i64 {
        return Err(Fault::Forbidden);
    }
    let dm = if users.len() == 2 {
        let key = serde_json::to_string(&members).map_err(|_| Fault::Unavailable)?;
        let existing = sqlx::query_scalar(
            "SELECT id FROM croffle.local_rooms WHERE dm = $1 AND status = 'active' FOR UPDATE",
        )
        .bind(&key)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some(room) = existing {
            return Ok(room);
        }
        Some(key)
    } else {
        None
    };
    let full: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.local_members m \
         JOIN croffle.local_rooms r ON r.id = m.room WHERE m.user_id = ANY($1) \
         AND r.status = 'active' GROUP BY m.user_id HAVING count(*) >= $2)",
    )
    .bind(&users)
    .bind(MAX_ROOMS)
    .fetch_one(&mut **tx)
    .await?;
    if full {
        return Err(Fault::Limited);
    }
    // No workspace lookup by an ID supplied in the request. A bot label
    // comes from the owner's explicit grant to every other participant.
    let bots: Vec<_> = members.iter().map(|(_, bot)| *bot).collect();
    let mut labels: Vec<(String, String)> = sqlx::query_as(
        "SELECT s.owner_id, min(s.bot_name) FROM croffle.bot_shares s \
         JOIN unnest($1::text[], $2::bigint[]) chosen(user_id, bot) \
           ON chosen.user_id = s.owner_id AND chosen.bot = s.bot_id \
         WHERE s.friend_id = ANY($1) GROUP BY s.owner_id HAVING count(*) = cardinality($1) - 1",
    )
    .bind(&users)
    .bind(&bots)
    .fetch_all(&mut **tx)
    .await?;
    if labels.len() != bots.iter().flatten().count() {
        return Err(Fault::Forbidden);
    }
    let mut roster = Vec::with_capacity(users.len());
    for (id, name) in names {
        let bot = labels
            .iter()
            .position(|(owner, _)| *owner == id)
            .map(|index| labels.swap_remove(index).1);
        roster.push(Member {
            id,
            name,
            bot,
            // Projected separately for each viewer, never an aggregate grant.
            allow_bots: false,
        });
    }
    let title = if title.is_empty() {
        let names = roster.iter().map(|m| m.name.as_str()).collect::<Vec<_>>();
        let mut title = names.join(", ");
        title.truncate(title.floor_char_boundary(120));
        title
    } else {
        title
    };
    let timeline = Timeline {
        id: id()?,
        title,
        host: roster[0].id.clone(),
        status: "active".into(),
        members: roster,
        messages: Vec::new(),
    };
    policy::validate(&timeline)?;
    sqlx::query("INSERT INTO croffle.local_rooms (id, dm, timeline) VALUES ($1, $2, $3)")
        .bind(&timeline.id)
        .bind(dm)
        .bind(Json(&timeline))
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO croffle.local_members (room, user_id, bot_id) \
         SELECT $1, * FROM unnest($2::text[], $3::bigint[])",
    )
    .bind(&timeline.id)
    .bind(&users)
    .bind(&bots)
    .execute(&mut **tx)
    .await?;
    Ok(timeline.id)
}

#[derive(sqlx::FromRow)]
struct Delivery {
    version: i64,
    policy: i64,
    bot_id: Option<i64>,
    created: f64,
    allowed: Vec<String>,
    #[sqlx(json)]
    timeline: Timeline,
}

/// No database transaction spans a delivery. Newer copies win even if two
/// refreshes finish out of order. Never replace a network room or its policy.
pub(in crate::people) async fn refresh(state: &AppState) -> Result<(), Fault> {
    let me = state.accounts.id().await?;
    let deliveries: Vec<Delivery> = sqlx::query_as(
        "SELECT m.version, m.policy, m.bot_id, extract(epoch FROM r.created_at)::float8 AS created, \
                r.timeline, ARRAY(SELECT s.owner_id FROM croffle.local_members p \
                   JOIN croffle.bot_shares s ON s.owner_id = p.user_id AND s.bot_id = p.bot_id \
                   WHERE p.room = m.room AND s.friend_id = m.user_id AND s.allow_bots) AS allowed \
         FROM croffle.local_members m JOIN croffle.local_rooms r ON r.id = m.room \
         WHERE m.user_id = $1 AND m.delivered < m.version ORDER BY r.created_at",
    )
    .bind(&me)
    .fetch_all(state.accounts.control())
    .await?;
    for mut item in deliveries {
        for member in &mut item.timeline.members {
            member.allow_bots = item.allowed.contains(&member.id);
        }
        sqlx::query(
            "INSERT INTO croffle.people_rooms AS p \
             (id, me, bot_id, timeline, local_version, local_policy, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, to_timestamp($7)) \
             ON CONFLICT (id) DO UPDATE SET timeline = excluded.timeline, \
               local_version = excluded.local_version, local_policy = excluded.local_policy, \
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
        .execute(&state.pool)
        .await?;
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
    sqlx::query(
        "UPDATE croffle.local_rooms SET timeline = jsonb_set(timeline, '{status}', '\"closed\"') \
         WHERE id = $1 AND status = 'active' AND EXISTS (SELECT 1 FROM croffle.local_members \
         WHERE room = $1 AND user_id = $2)",
    )
    .bind(room)
    .bind(state.accounts.id().await?)
    .execute(state.accounts.control())
    .await?;
    Ok(())
}

/// Hold the private policy and device locks through publication. When the
/// primary user posts, both sides of the operation use the same transaction.
pub(super) async fn publish(
    state: &AppState,
    tx: &mut PgConnection,
    local: &Local,
    msg: Message,
) -> Result<(), Fault> {
    if state.accounts.is_primary() {
        return append(tx, local, msg).await;
    }
    let mut control = state.accounts.control().begin().await?;
    append(&mut control, local, msg).await?;
    control.commit().await?;
    Ok(())
}

async fn current(db: &mut PgConnection, room: &str) -> Result<Timeline, Fault> {
    let Json(timeline) = sqlx::query_scalar(
        "SELECT timeline FROM croffle.local_rooms WHERE id = $1 AND status = 'active' FOR UPDATE",
    )
    .bind(room)
    .fetch_optional(db)
    .await?
    .ok_or(Fault::Conflict)?;
    Ok(timeline)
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
    let timeline = current(db, room).await?;
    let message = Message::question(author.to_owned(), Some(target), text, true)?;
    let id = message.id.clone();
    append_as(db, timeline, author, message).await?;
    Ok(id)
}

async fn append(db: &mut PgConnection, local: &Local, msg: Message) -> Result<(), Fault> {
    let timeline = current(db, &local.room.id).await?;
    // The member's policy epoch also changes on an edit to its grants.
    // A cached copy or in-flight model result can never authorize itself.
    sqlx::query_scalar::<_, i64>(
        "SELECT policy FROM croffle.local_members WHERE room = $1 AND user_id = $2 \
         AND policy = $3 AND bot_id IS NOT DISTINCT FROM $4 FOR SHARE",
    )
    .bind(&local.room.id)
    .bind(&local.me)
    .bind(local.local_policy)
    .bind(local.bot_id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Fault::Conflict)?;
    append_as(db, timeline, &local.me, msg).await
}

async fn append_as(
    db: &mut PgConnection,
    mut timeline: Timeline,
    author: &str,
    msg: Message,
) -> Result<(), Fault> {
    if msg.via_bot
        && let Some(target) = &msg.target
    {
        let recipient = timeline
            .members
            .iter_mut()
            .find(|m| &m.id == target)
            .ok_or(Fault::Invalid)?;
        recipient.allow_bots = sqlx::query_scalar(
            "SELECT s.allow_bots FROM croffle.local_members m JOIN croffle.bot_shares s \
             ON s.owner_id = m.user_id AND s.bot_id = m.bot_id \
             WHERE m.room = $1 AND m.user_id = $2 AND s.friend_id = $3",
        )
        .bind(&timeline.id)
        .bind(target)
        .bind(author)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Fault::Forbidden)?;
    }
    if super::append(&mut timeline, author, msg)? {
        for member in &mut timeline.members {
            member.allow_bots = false;
        }
        sqlx::query("UPDATE croffle.local_rooms SET timeline = $2 WHERE id = $1")
            .bind(&timeline.id)
            .bind(Json(&timeline))
            .execute(db)
            .await?;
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
) -> Result<Vec<Disclosure>, Fault> {
    let Some(policy) = local.local_policy else {
        return Ok(Vec::new());
    };
    let rules: Vec<Disclosure> = sqlx::query_as(
        "SELECT s.friend_id, s.rules FROM croffle.local_members m \
         JOIN croffle.local_rooms r ON r.id = m.room \
         JOIN croffle.local_members p ON p.room = m.room AND p.user_id <> m.user_id \
         JOIN croffle.bot_shares s ON s.owner_id = m.user_id AND s.bot_id = m.bot_id \
             AND s.friend_id = p.user_id \
         WHERE m.room = $1 AND m.user_id = $2 AND m.bot_id = $3 AND m.policy = $4 \
           AND r.status = 'active' ORDER BY s.friend_id",
    )
    .bind(&local.room.id)
    .bind(state.accounts.id().await?)
    .bind(local.bot_id)
    .bind(policy)
    .fetch_all(state.accounts.control())
    .await?;
    if rules.len() + 1 != local.room.members.len() {
        return Err(Fault::Conflict);
    }
    Ok(rules)
}
