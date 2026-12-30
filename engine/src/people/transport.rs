//! One owner per workspace; only a Timeline and scoped room credentials go on the
//! wire. The host serializes mutations on the room row. Guests take that
//! same lock on their own copy when accepting an append-only snapshot.

mod exchange;
mod guest;
mod local;

use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use sqlx::{PgConnection, Postgres, Transaction};

use super::{Member, Message, Profile, Timeline, id, locked, policy};
use crate::accounts::directory;
use crate::http::AppState;
use crate::{Fault, auth};

pub(crate) use exchange::exchange;
pub(super) use guest::{join, sync};
pub(super) use local::authorize_audience;
pub(crate) use local::refresh;
pub(crate) use local::{
    ChatMode, chat, chat_bots, closures, deliverable, expand, normalize_roster, post_question,
    receive, rejected, roster, sever,
};

const MAX_ROOMS: i64 = 32;
const INVITE: &str = "Croffle-Invite";
const ROOM: &str = "Croffle-Room";

fn valid_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Exchange {
    Join {
        room: String,
        member: Member,
        key_hash: String,
    },
    Pull {
        room: String,
        known: Option<i32>,
    },
    Post {
        room: String,
        message: Message,
    },
    Close {
        room: String,
    },
}

pub(super) async fn profile(state: &AppState) -> Result<Profile, Fault> {
    let id = state.accounts.id().await?;
    let name = sqlx::query_scalar(
        "SELECT name FROM croffle.users WHERE id = $1 AND provisioned AND NOT suspended",
    )
    .bind(&id)
    .fetch_optional(state.accounts.control())
    .await?
    .ok_or(Fault::Forbidden)?;
    Ok(Profile { id, name })
}

pub(super) async fn rename(state: &AppState, device: i64, name: String) -> Result<Profile, Fault> {
    policy::label(&name, 80)?;
    if name.trim() != name {
        return Err(Fault::Invalid);
    }
    // Existing rooms retain their own roster, even before start.
    let id = state.accounts.id().await?;
    let mut writer = directory::writer(state, device).await?;
    let result = sqlx::query(
        "UPDATE croffle.users SET name = $2 WHERE id = $1 AND provisioned AND NOT suspended",
    )
    .bind(&id)
    .bind(&name)
    .execute(&mut **writer.control())
    .await?;
    if result.rows_affected() != 1 {
        return Err(Fault::Forbidden);
    }
    writer.commit().await?;
    Ok(Profile { id, name })
}

/// Serialize admission, not ordinary room traffic. Count pending joins and
/// confirmed rooms from a single database snapshot, since a pending join
/// becomes a room atomically.
async fn admission(
    state: &AppState,
    bot_id: Option<i64>,
    allow_bots: bool,
) -> Result<(Transaction<'_, Postgres>, Member), Fault> {
    let Profile { id, name } = profile(state).await?;
    let mut tx = state.pool.begin().await?;
    sqlx::query("LOCK TABLE croffle.people_joining IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM croffle.people_joining WHERE expires_at <= clock_timestamp()")
        .execute(&mut *tx)
        .await?;
    let count: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM croffle.people_rooms \
                 WHERE local_version IS NULL AND (status <> 'closed' OR close_pending)) \
                + (SELECT count(*) FROM croffle.people_joining)",
    )
    .fetch_one(&mut *tx)
    .await?;
    if count >= MAX_ROOMS {
        return Err(Fault::Limited);
    }
    let bot = match bot_id {
        Some(bot) => {
            let label: String =
                sqlx::query_scalar("SELECT name FROM croffle.bots WHERE id = $1 FOR SHARE")
                    .bind(bot)
                    .fetch_optional(&mut *tx)
                    .await?
                    .ok_or(Fault::Invalid)?;
            policy::label(&label, 64 * 4)?;
            Some(label)
        }
        None if allow_bots => return Err(Fault::Invalid),
        None => None,
    };
    Ok((
        tx,
        Member {
            id,
            name,
            joined_after: 0,
            left_after: None,
            bot,
            allow_bots,
            bots: Vec::new(),
        },
    ))
}

async fn insert(
    mut tx: Transaction<'_, Postgres>,
    room: &Timeline,
    me: &str,
    bot_id: Option<i64>,
    upstream: Option<(&str, &[u8])>,
) -> Result<(), Fault> {
    let (origin, digest) = upstream.unzip();
    sqlx::query(
        "INSERT INTO croffle.people_rooms (id, me, bot_id, timeline, origin, invite_hash) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(&room.id)
    .bind(me)
    .bind(bot_id)
    .bind(Json(room))
    .bind(origin)
    .bind(digest)
    .execute(&mut *tx)
    .await?;
    // Guest redemption releases admission locks during the network call.
    // If deletion won, preserve the credential only to close the remote seat.
    if let (Some(_), Some(bot)) = (origin, bot_id)
        && sqlx::query("SELECT FROM croffle.bots WHERE id = $1 FOR SHARE")
            .bind(bot)
            .fetch_optional(&mut *tx)
            .await?
            .is_none()
    {
        close_invitations(&mut tx, bot).await?;
        tx.commit().await?;
        return Err(Fault::Conflict);
    }
    tx.commit().await?;
    Ok(())
}

/// Invitation rosters are fixed. End hosted rooms and leave guest rooms
/// locally now; the existing guest worker retries closure at the host.
pub(crate) async fn close_invitations(db: &mut PgConnection, bot: i64) -> Result<(), Fault> {
    sqlx::query(
        "WITH closed AS (UPDATE croffle.people_rooms \
         SET timeline = jsonb_set(timeline, '{status}', '\"closed\"'), close_pending = origin IS NOT NULL \
         WHERE local_version IS NULL AND bot_id = $1 AND status <> 'closed' RETURNING id) \
         DELETE FROM croffle.people_invites WHERE room IN (SELECT id FROM closed)",
    )
    .bind(bot)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn create(
    state: &AppState,
    title: String,
    bot_id: Option<i64>,
    allow_bots: bool,
) -> Result<String, Fault> {
    let (tx, me) = admission(state, bot_id, allow_bots).await?;
    let room = Timeline {
        id: id()?,
        title,
        host: me.id.clone(),
        direct: false,
        status: "open".into(),
        members: vec![me],
        messages: Vec::new(),
    };
    policy::validate(&room)?;
    insert(tx, &room, &room.host, bot_id, None).await?;
    Ok(room.id)
}

async fn lobby(tx: &mut Transaction<'_, Postgres>, room: &str) -> Result<Timeline, Fault> {
    let local = locked(tx, room).await?;
    let timeline = local.room;
    if timeline.direct || local.local_policy.is_some() || local.me != timeline.host {
        return Err(Fault::Forbidden);
    }
    if timeline.status != "open" {
        return Err(Fault::Conflict);
    }
    Ok(timeline)
}

async fn save(db: &mut PgConnection, room: &Timeline) -> Result<(), Fault> {
    sqlx::query("UPDATE croffle.people_rooms SET timeline = $2 WHERE id = $1")
        .bind(&room.id)
        .bind(Json(room))
        .execute(db)
        .await?;
    Ok(())
}

/// Starting or ending a hosted room invalidates even unused invitations.
async fn transition(db: &mut PgConnection, room: &mut Timeline, status: &str) -> Result<(), Fault> {
    room.status = status.into();
    sqlx::query("DELETE FROM croffle.people_invites WHERE room = $1")
        .bind(&room.id)
        .execute(&mut *db)
        .await?;
    save(db, room).await
}

pub(super) async fn invite(state: &AppState, room: &str, origin: &str) -> Result<String, Fault> {
    guest::endpoint(origin, true)?;
    let mut tx = state.pool.begin().await?;
    let timeline = lobby(&mut tx, room).await?;
    sqlx::query(
        "DELETE FROM croffle.people_invites WHERE room = $1 AND expires_at <= clock_timestamp()",
    )
    .bind(room)
    .execute(&mut *tx)
    .await?;
    let invites: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.people_invites WHERE room = $1")
            .bind(room)
            .fetch_one(&mut *tx)
            .await?;
    if timeline.members.len() >= policy::MAX_MEMBERS || invites >= (policy::MAX_MEMBERS - 1) as i64
    {
        return Err(Fault::Limited);
    }
    let token = hex::encode(auth::secret()?);
    sqlx::query("INSERT INTO croffle.people_invites (room, token_hash) VALUES ($1, $2)")
        .bind(room)
        .bind(auth::digest(token.as_bytes()).as_slice())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    // Register only our own hosted room, before giving out its first key.
    // The mapping is for dispatch, never proof of guest membership.
    sqlx::query(
        "INSERT INTO croffle.people_hosts (room, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(room)
    .bind(&timeline.host)
    .execute(state.accounts.control())
    .await?;
    Ok(format!("{origin}/#room={room}&key={token}"))
}

pub(super) async fn start(state: &AppState, room: &str) -> Result<(), Fault> {
    let mut tx = state.pool.begin().await?;
    let mut timeline = lobby(&mut tx, room).await?;
    if timeline.members.len() < 2 {
        return Err(Fault::Conflict);
    }
    transition(&mut tx, &mut timeline, "active").await?;
    tx.commit().await?;
    Ok(())
}

pub(super) async fn close(state: &AppState, room: &str) -> Result<(), Fault> {
    let mut tx = state.pool.begin().await?;
    let mut local = locked(&mut tx, room).await?;
    if local.room.direct && (local.local_policy.is_none() || local.bot_id.is_some()) {
        return Err(Fault::Forbidden);
    }
    if local.local_policy.is_some() {
        tx.commit().await?;
        return local::close(state, room).await;
    }
    if local.me == local.room.host {
        transition(&mut tx, &mut local.room, "closed").await?;
        tx.commit().await?;
    } else {
        // Stop this engine immediately, including when the host is offline.
        // The worker retries the upstream close after a timeout or restart.
        sqlx::query(
            "UPDATE croffle.people_rooms SET close_pending = true, \
             timeline = jsonb_set(timeline, '{status}', '\"closed\"') \
             WHERE id = $1 AND status <> 'closed'",
        )
        .bind(room)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        sync(state, room).await?;
    }
    Ok(())
}

/// Replays are subject to the same author check as the original post.
fn append(room: &mut Timeline, author: &str, msg: Message) -> Result<bool, Fault> {
    if author != msg.author {
        return Err(Fault::Forbidden);
    }
    let before = room.messages.len();
    policy::append(room, msg)?;
    Ok(room.messages.len() != before)
}

pub(super) enum Publication {
    Single(Message),
    Batch(Vec<Message>),
}

/// A person's own post. Nothing else can answer a post by naming it.
pub(super) async fn post_quoting(
    state: &AppState,
    room: &str,
    publication: Publication,
    quote: Option<&str>,
) -> Result<(), Fault> {
    publish(state, room, publication, quote, None, None).await
}

pub(super) async fn post(state: &AppState, room: &str, msg: Message) -> Result<(), Fault> {
    post_at_revision(state, room, msg, None).await
}

pub(super) async fn post_at_revision(
    state: &AppState,
    room: &str,
    msg: Message,
    revision: Option<i64>,
) -> Result<(), Fault> {
    publish(state, room, Publication::Single(msg), None, revision, None).await
}

pub(super) async fn post_delegated(
    state: &AppState,
    room: &str,
    msg: Message,
    revision: i64,
    device: i64,
) -> Result<(), Fault> {
    publish(
        state,
        room,
        Publication::Single(msg),
        None,
        Some(revision),
        Some(device),
    )
    .await
}

/// Automatic and delegated text requires the same audience and grants as
/// at generation. A delegate must also still have its initiating device.
async fn publish(
    state: &AppState,
    room: &str,
    publication: Publication,
    quote: Option<&str>,
    revision: Option<i64>,
    device: Option<i64>,
) -> Result<(), Fault> {
    state.auth.active().await?;
    let author = state.accounts.id().await?;
    let mut tx = state.pool.begin().await?;
    if let Some(device) = device {
        super::device(&mut tx, device).await?;
    }
    let mut local = locked(&mut tx, room).await?;
    if local.me != author {
        return Err(Fault::Forbidden);
    }
    if local.local_policy.is_some() {
        if revision.is_some_and(|expected| expected != local.revision) {
            return Err(Fault::Conflict);
        }
        local::publish(state, &mut tx, &local, publication, quote).await?;
        tx.commit().await?;
        state
            .changes
            .publish(croffle_proto::v1::RpcMethod::PeopleChange);
        return Ok(());
    }
    // The exchange has no field for a quote. Never drop one silently.
    if quote.is_some() {
        return Err(Fault::Forbidden);
    }
    let Publication::Single(msg) = publication else {
        return Err(Fault::Invalid);
    };
    if !append(&mut local.room, &local.me, msg)? {
        return Ok(());
    }
    if revision.is_some_and(|expected| expected != local.revision) {
        return Err(Fault::Conflict);
    }
    if local.me == local.room.host {
        save(&mut tx, &local.room).await?;
        tx.commit().await?;
        state
            .changes
            .publish(croffle_proto::v1::RpcMethod::PeopleChange);
        Ok(())
    } else {
        let message = local.room.messages.pop().ok_or(Fault::Unavailable)?;
        drop(local);
        guest::authorize(&mut tx, room, &message).await?;
        tx.commit().await?;
        guest::send(state, room, message).await
    }
}
