//! One owner per workspace; only a Timeline and scoped room credentials go on the
//! wire. The host serializes mutations on the room row. Guests take that
//! same lock on their own copy when accepting an append-only snapshot.
//! Rooms of invitation codes can no longer be created or joined; those that
//! exist go on until an operator deletes them ([`super::invitation_rooms`]).

mod exchange;
mod guest;
mod local;

use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use sqlx::{PgConnection, Postgres, Transaction};
use tokio::sync::Semaphore;

use super::files::Uploads;
use super::{Member, Message, Profile, Timeline, id, locked, policy};
use crate::accounts::directory;
use crate::http::AppState;
use crate::{Fault, auth};

pub(crate) use exchange::exchange;
pub(super) use guest::{leave, sync};
pub(super) use local::authorize_audience;
pub(crate) use local::refresh;
pub(crate) use local::{
    Ask, ChatMode, Place, Spot, ask, chat_bots, closures, deliverable, expand, normalize_roster,
    outdated_crowd, outdated_guests, private_chats, receive, rejected, review, roster, sever,
    shared_rooms, simplify, withdrawn,
};
pub(super) use local::{PendingPost, discard, posted, resend, unnamed, unsent, waiting};

const MAX_ROOMS: i64 = 32;
const ROOM: &str = "Croffle-Room";

fn valid_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Exchange {
    Pull { room: String, known: Option<i32> },
    Post { room: String, message: Box<Message> },
    Close { room: String },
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

/// Invitation rosters are fixed. End hosted rooms and leave guest rooms
/// locally now; the existing guest worker retries closure at the host. Those
/// with `bot`, or all.
pub(crate) async fn close_invitations(
    db: &mut PgConnection,
    bot: Option<i64>,
) -> Result<(), Fault> {
    sqlx::query(
        "WITH closed AS (UPDATE croffle.people_rooms \
         SET timeline = jsonb_set(timeline, '{status}', '\"closed\"'), close_pending = origin IS NOT NULL \
         WHERE local_version IS NULL AND ($1::bigint IS NULL OR bot_id = $1) \
             AND status <> 'closed' RETURNING id) \
         DELETE FROM croffle.people_invites WHERE room IN (SELECT id FROM closed)",
    )
    .bind(bot)
    .execute(db)
    .await?;
    Ok(())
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

/// Starting or ending a hosted room drops invitations left from before.
async fn transition(db: &mut PgConnection, room: &mut Timeline, status: &str) -> Result<(), Fault> {
    room.status = status.into();
    sqlx::query("DELETE FROM croffle.people_invites WHERE room = $1")
        .bind(&room.id)
        .execute(&mut *db)
        .await?;
    save(db, room).await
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

#[derive(Clone)]
pub(super) enum Publication {
    Single(Box<Message>),
    Batch(Vec<Message>),
}

/// A person's own post. Nothing else can answer a post by naming it.
pub(super) async fn post_quoting(
    state: &AppState,
    room: &str,
    publication: Publication,
    quote: Option<&str>,
    uploads: Option<Uploads>,
) -> Result<(), Fault> {
    publish(state, room, publication, quote, None, None, uploads).await
}

pub(super) async fn post(state: &AppState, room: &str, msg: Message) -> Result<(), Fault> {
    post_at_revision(state, room, msg, None).await
}

/// What `device` does without anything to check but that it still may.
pub(super) async fn post_by(
    state: &AppState,
    room: &str,
    msg: Message,
    device: i64,
) -> Result<(), Fault> {
    let publication = Publication::Single(msg.into());
    publish(state, room, publication, None, None, Some(device), None).await
}

pub(super) async fn post_at_revision(
    state: &AppState,
    room: &str,
    msg: Message,
    revision: Option<i64>,
) -> Result<(), Fault> {
    publish(
        state,
        room,
        Publication::Single(msg.into()),
        None,
        revision,
        None,
        None,
    )
    .await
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
        Publication::Single(msg.into()),
        None,
        Some(revision),
        Some(device),
        None,
    )
    .await
}

/// Automatic and delegated text requires the same audience and grants as
/// at generation. Anything else is no conflict because somebody came or left
/// just before: the directory knew that and the copy here did not yet, and
/// nothing was stored. So it is tried again with the new copy, once.
async fn publish(
    state: &AppState,
    room: &str,
    publication: Publication,
    quote: Option<&str>,
    revision: Option<i64>,
    device: Option<i64>,
    uploads: Option<Uploads>,
) -> Result<(), Fault> {
    let first = attempt(
        state,
        room,
        publication.clone(),
        quote,
        revision,
        device,
        uploads.clone(),
    )
    .await;
    // The host of an invitation room may have stored what it refuses twice.
    if first != Err(Fault::Conflict)
        || revision.is_some()
        || super::head(&state.pool, room).await?.local_policy.is_none()
    {
        return first;
    }
    refresh(state).await?;
    attempt(state, room, publication, quote, None, device, uploads).await
}

/// A delegate must also still have its initiating device.
async fn attempt(
    state: &AppState,
    room: &str,
    publication: Publication,
    quote: Option<&str>,
    revision: Option<i64>,
    device: Option<i64>,
    uploads: Option<Uploads>,
) -> Result<(), Fault> {
    state.auth.active().await?;
    let author = state.accounts.id().await?;
    // Other accounts hold two connections of the one pool for a post. All of
    // them could otherwise wait for a second one until they fail.
    //
    // They have both before they lock a row. Whoever waits for that row, such
    // as the delivery of the post before, holds a connection too, and enough
    // of those would leave none for the one that could release it.
    static POSTING: Semaphore = Semaphore::const_new(4);
    let _turn = if state.accounts.is_primary() {
        None
    } else {
        Some(POSTING.acquire().await.map_err(|_| Fault::Unavailable)?)
    };
    let mut tx = state.pool.begin().await?;
    let control = if state.accounts.is_primary() {
        None
    } else {
        Some(state.accounts.control().begin().await?)
    };
    if let Some(device) = device {
        super::device(&mut tx, device).await?;
    }
    sqlx::query("SELECT FROM croffle.people_rooms WHERE id = $1 FOR UPDATE")
        .bind(room)
        .execute(&mut *tx)
        .await?;
    let mut local = super::head(&mut *tx, room).await?;
    if local.me != author {
        return Err(Fault::Forbidden);
    }
    if local.local_policy.is_some() {
        if revision.is_some_and(|expected| expected != local.revision) {
            return Err(Fault::Conflict);
        }
        local::publish(control, &mut tx, &local, publication, quote, uploads).await?;
        if let Err(error) = tx.commit().await {
            if state.accounts.is_primary() {
                return Err(error.into());
            }
            // The post is stored; this only held the copy and dropped uploads.
            tracing::warn!(%error, "a workspace was not released after a post");
        }
        super::log::deliver(&state.accounts, room);
        state
            .changes
            .publish(croffle_proto::v1::RpcMethod::PeopleChange);
        return Ok(());
    }
    // Only the directory's rooms need it.
    drop(control);
    // The exchange has no field for a quote. Never drop one silently.
    if quote.is_some() {
        return Err(Fault::Forbidden);
    }
    let Publication::Single(msg) = publication else {
        return Err(Fault::Invalid);
    };
    if !append(&mut local.room, &local.me, *msg)? {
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
