//! A person's posts to a room another server orders, from sending them until
//! they come back with their number. When the audience changes first, the post
//! was never seen by anyone and waits here for its author, who alone decides
//! whether the new audience gets it. What a worker posts is not kept: it
//! finds out by itself and tries again.

use std::collections::HashSet;

use serde::Serialize;
use sqlx::types::Json;
use sqlx::{PgConnection, Postgres, Transaction};

use super::super::super::{Publication, publish};
use super::{Fault, Message, Value, files, policy};
use crate::events::posts::RoomFile;
use crate::http::AppState;
use crate::people::edits;

/// One post, possibly to several bots, or what changes one.
#[derive(Serialize, sqlx::FromRow)]
pub(crate) struct PendingPost {
    id: String,
    pub(crate) kind: String,
    text: String,
    #[sqlx(json(nullable))]
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<Vec<RoomFile>>,
    /// The post that an edit or deletion is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    of: Option<String>,
    /// `sending`, or `not_sent` once only its author can send it again.
    state: String,
}

/// The posts to keep for their author. An address without a number names the
/// only bot of a person now; the roster may say otherwise later.
pub(super) async fn kept(
    db: &mut PgConnection,
    room: &str,
    messages: &[Message],
) -> Result<Option<Vec<Message>>, Fault> {
    if !messages.iter().all(|m| {
        matches!(
            m.kind.as_str(),
            "message" | "confirm" | "cancel" | policy::NOTE | edits::EDIT | edits::DELETE
        )
    }) {
        return Ok(None);
    }
    let mut messages = messages.to_vec();
    for message in &mut messages {
        if message.target.is_some() && message.target_bot.is_none() {
            message.target_bot = seat(db, room, message.target.as_deref())
                .await?
                .first()
                .copied();
        }
        if message.via_bot && message.author_bot.is_none() {
            message.author_bot = seat(db, room, Some(&message.author))
                .await?
                .first()
                .copied();
        }
    }
    Ok(Some(messages))
}

async fn seat(db: &mut PgConnection, room: &str, user: Option<&str>) -> Result<Vec<i64>, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT bot_ids FROM croffle.local_members WHERE room = $1 AND user_id = $2",
    )
    .bind(room)
    .bind(user)
    .fetch_optional(db)
    .await?
    .unwrap_or_default())
}

/// Ends the approvals of `room`, or of all, that do not belong to its current
/// audience.
pub(super) async fn strand(
    db: &mut PgConnection,
    room: Option<&str>,
    current: Option<&str>,
) -> Result<(), Fault> {
    for sql in [
        "UPDATE croffle.room_approvals SET state = 'not_sent' WHERE post IS NOT NULL \
         AND ($1::text IS NULL OR room = $1) AND ($2::text IS NULL OR epoch <> $2)",
        "DELETE FROM croffle.room_approvals WHERE post IS NULL \
         AND ($1::text IS NULL OR room = $1) AND ($2::text IS NULL OR epoch <> $2)",
    ] {
        sqlx::query(sql)
            .bind(room)
            .bind(current)
            .execute(&mut *db)
            .await?;
    }
    Ok(())
}

/// The post in this `submit` will not get a number.
pub(super) async fn refuse(db: &mut PgConnection, room: &str, body: &Value) -> Result<(), Fault> {
    let first = &body["action"]["messages"][0];
    for sql in [
        "UPDATE croffle.room_approvals SET state = 'not_sent' WHERE post IS NOT NULL \
         AND room = $1 AND epoch = $2 AND author = $3 AND item = $4",
        "DELETE FROM croffle.room_approvals WHERE post IS NULL \
         AND room = $1 AND epoch = $2 AND author = $3 AND item = $4",
    ] {
        sqlx::query(sql)
            .bind(room)
            .bind(body["epoch"].as_str().ok_or(Fault::Invalid)?)
            .bind(first["author"].as_str().ok_or(Fault::Invalid)?)
            .bind(first["id"].as_str().ok_or(Fault::Invalid)?)
            .execute(&mut *db)
            .await?;
    }
    Ok(())
}

/// The caller's own posts to `room` without a number, oldest first.
pub(crate) async fn unsent(state: &AppState, room: &str) -> Result<Vec<PendingPost>, Fault> {
    Ok(sqlx::query_as(
        "SELECT item AS id, post->0->>'kind' AS kind, post->0->>'text' AS text, \
             post->0->'files' AS files, post->0->>'of' AS of, state \
         FROM croffle.room_approvals WHERE room = $1 AND author = $2 AND post IS NOT NULL \
         ORDER BY created_at, item",
    )
    .bind(room)
    .bind(state.accounts.id().await?)
    .fetch_all(state.accounts.control())
    .await?)
}

/// The rooms where the caller has any.
pub(crate) async fn waiting(state: &AppState) -> Result<HashSet<String>, Fault> {
    let rooms: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT room FROM croffle.room_approvals WHERE author = $1 AND post IS NOT NULL",
    )
    .bind(state.accounts.id().await?)
    .fetch_all(state.accounts.control())
    .await?;
    Ok(rooms.into_iter().collect())
}

/// Sends a stranded post to the present audience as a new one. Its ID follows
/// from the old one, so that asking twice, or again after a crash, cannot
/// post it twice.
pub(crate) async fn resend(
    state: &AppState,
    device: i64,
    room: &str,
    post: &str,
) -> Result<(), Fault> {
    let me = state.accounts.id().await?;
    let mut tx = state.accounts.control().begin().await?;
    let Json(mut messages): Json<Vec<Message>> = sqlx::query_scalar(
        "SELECT post FROM croffle.room_approvals \
         WHERE room = $1 AND author = $2 AND item = $3 AND state = 'not_sent'",
    )
    .bind(room)
    .bind(&me)
    .bind(post)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Conflict)?;
    for message in &mut messages {
        renew(&mut tx, room, message).await?;
    }
    tx.commit().await?;
    let publication = match <[Message; 1]>::try_from(messages) {
        Ok([message]) => Publication::Single(message.into()),
        Err(batch) => Publication::Batch(batch),
    };
    publish(state, room, publication, None, None, Some(device), None).await?;
    forget(state, &me, room, post).await.map(drop)
}

fn next(id: &str) -> String {
    hex::encode(&crate::auth::digest(id.as_bytes())[..16])
}

async fn renew(
    db: &mut Transaction<'_, Postgres>,
    room: &str,
    message: &mut Message,
) -> Result<(), Fault> {
    message.id = next(&message.id);
    message.batch = message.batch.as_deref().map(next);
    // Someone's only bot is addressed without a number, as every server
    // expects it.
    if message.target_bot.is_some() {
        let seat = seat(db, room, message.target.as_deref()).await?;
        single(&mut message.target_bot, &seat)?;
    }
    if message.author_bot.is_some() {
        let seat = seat(db, room, Some(&message.author)).await?;
        single(&mut message.author_bot, &seat)?;
    }
    Ok(())
}

fn single(bot: &mut Option<i64>, seat: &[i64]) -> Result<(), Fault> {
    if let [only] = seat
        && bot.take() != Some(*only)
    {
        return Err(Fault::Conflict);
    }
    Ok(())
}

/// Drops a stranded post for good.
pub(crate) async fn discard(state: &AppState, room: &str, post: &str) -> Result<(), Fault> {
    let me = state.accounts.id().await?;
    let control = state.accounts.control();
    if let Some(messages) = forget(state, &me, room, post).await? {
        files::drop_unsent(control, room, &messages).await?;
    }
    state
        .changes
        .publish(croffle_proto::v1::RpcMethod::PeopleChange);
    Ok(())
}

async fn forget(
    state: &AppState,
    me: &str,
    room: &str,
    post: &str,
) -> Result<Option<Vec<Message>>, Fault> {
    let dropped: Option<Json<Vec<Message>>> = sqlx::query_scalar(
        "DELETE FROM croffle.room_approvals \
         WHERE room = $1 AND author = $2 AND item = $3 AND state = 'not_sent' RETURNING post",
    )
    .bind(room)
    .bind(me)
    .bind(post)
    .fetch_optional(state.accounts.control())
    .await?;
    Ok(dropped.map(|Json(messages)| messages))
}
