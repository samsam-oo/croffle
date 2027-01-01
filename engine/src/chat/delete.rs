//! Retire a bot and its fixed-membership chats, never the event log.

use std::time::Duration;

use futures_util::TryStreamExt;
use sqlx::{Postgres, Transaction};
use tokio::time::{Instant, sleep};

use super::{CANCEL_POLL, Chat, event, job, lifecycle, notice, tree};
use crate::accounts::social;
use crate::http::AppState;
use crate::nodes::browser::proxy;
use crate::{Fault, events, settings};

pub(crate) async fn delete_bot(state: &AppState, device: i64, bot: i64) -> Result<(), Fault> {
    if bot <= 0 {
        return Err(Fault::Invalid);
    }
    let mut deletion = social::deletion(state).await?;
    let tx = deletion.workspace();
    Chat::lock_roster(tx).await?;
    lifecycle::lock(tx, bot).await?;
    settings::lock_writer(tx, device).await?;
    tree::lock(tx).await?;

    // A new chat takes a key-share lock on each participant on insert.
    // Lock the bot first so the next statement sees all its sessions.
    sqlx::query("SELECT id FROM croffle.bots WHERE id = $1 FOR UPDATE NOWAIT")
        .bind(bot)
        .fetch_optional(&mut **tx)
        .await
        .map_err(lock_error)?
        .ok_or(Fault::Invalid)?;
    let sessions = lock_sessions(tx, &state.chat, bot).await?;
    if answers_elsewhere(tx, bot).await? {
        return Err(Fault::Conflict);
    }
    let (unscheduled, stopping) = lifecycle::retire(tx, bot, &sessions).await?;
    remove_chats(tx, &sessions).await?;
    notice::drop_ineligible(tx).await?;
    let sealed: Option<String> = sqlx::query_scalar(
        "UPDATE croffle.bot_records SET deleted_at = now(), browser_proxy = '', \
             browser_proxy_username = '', browser_proxy_generation = NULL \
         WHERE id = $1 RETURNING old.browser_proxy_generation",
    )
    .bind(bot)
    .fetch_one(&mut **tx)
    .await?;

    // Registry updates can emit settings_changed and take the event lock.
    lifecycle::grants(tx, device, bot).await?;
    events::append_in(tx, device, event("bot_profile_changed", bot, 0, 0, "")).await?;
    events::append_in(tx, device, tree::notice()).await?;
    if unscheduled {
        events::append_in(tx, device, events::schedules_changed()).await?;
    }
    for command in stopping {
        job::announce(tx, command, Some(device)).await?;
    }
    deletion.commit(bot).await?;
    state.events.notify();
    if let Some(generation) = sealed {
        proxy::tidy(&state.pool, &[&generation]).await;
    }
    Ok(())
}

/// Marks chats deleted that no device ever saw, in which bots answered shared
/// rooms that are gone. The bots stay. `Conflict` while one still answers.
pub(crate) async fn retire_hidden(
    tx: &mut Transaction<'_, Postgres>,
    sessions: &[i64],
) -> Result<(), Fault> {
    let busy: Vec<bool> = sqlx::query_scalar(
        "SELECT lease IS NOT NULL AND lease_expires >= now() FROM croffle.session_records \
         WHERE id = ANY ($1) ORDER BY id FOR UPDATE",
    )
    .bind(sessions)
    .fetch_all(&mut **tx)
    .await?;
    if busy.contains(&true) {
        return Err(Fault::Conflict);
    }
    lifecycle::retire_chats(tx, sessions).await?;
    remove_chats(tx, sessions).await
}

/// Longest wait for a stopped turn to end.
const STOP_WAIT: Duration = Duration::from_secs(15);

/// [`delete_bot`] as `bot` itself asks for it in its running `turn` of
/// `session`: stops that turn, which would keep it, and then deletes the bot.
/// `Conflict`, with the turn going on, while the bot also works elsewhere.
pub(crate) async fn delete_own(
    state: &AppState,
    device: i64,
    bot: i64,
    session: i64,
    turn: i64,
) -> Result<(), Fault> {
    let elsewhere: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.sessions s WHERE s.id <> $2 \
             AND (s.ai_turn IS NOT NULL OR (s.lease IS NOT NULL AND s.lease_expires >= now())) \
             AND (s.bot_id = $1 OR $1 = ANY (s.members) OR EXISTS ( \
                 SELECT 1 FROM croffle.events t WHERE t.bot_id = $1 \
                     AND t.cursor = ANY (array_append(s.parallel_turns, s.ai_turn)))))",
    )
    .bind(bot)
    .bind(session)
    .fetch_one(&state.pool)
    .await?;
    if elsewhere {
        return Err(Fault::Conflict);
    }
    state.chat.cancel(device, session, turn).await?;
    let given_up = Instant::now() + STOP_WAIT;
    loop {
        match delete_bot(state, device, bot).await {
            Err(Fault::Conflict) if Instant::now() < given_up => sleep(CANCEL_POLL).await,
            ended => return ended,
        }
    }
}

/// Keep a lease from being acquired between checking for work and retiring
/// the chats. A group's first live turn always occupies `ai_turn`.
async fn lock_sessions(
    tx: &mut Transaction<'_, Postgres>,
    chat: &Chat,
    bot: i64,
) -> Result<Vec<i64>, Fault> {
    let mut rows = sqlx::query_as::<_, (i64, bool)>(
        "SELECT id, ai_turn IS NOT NULL OR (lease IS NOT NULL AND lease_expires >= now()) \
         FROM croffle.sessions WHERE bot_id = $1 OR $1 = ANY (members) \
         ORDER BY id FOR UPDATE NOWAIT",
    )
    .bind(bot)
    .fetch(&mut **tx);
    let mut sessions = Vec::new();
    while let Some((id, busy)) = rows.try_next().await.map_err(lock_error)? {
        if busy || chat.queued_or_running(id) {
            return Err(Fault::Conflict);
        }
        sessions.push(id);
    }
    Ok(sessions)
}

/// Whether `bot` now answers as a guest in a chat of other bots, which stays
/// when it goes, or an action it was asked for there still waits for an
/// approval. A guest's message holds the bot row while it starts, so with
/// that row locked no other can start unseen.
async fn answers_elsewhere(tx: &mut Transaction<'_, Postgres>, bot: i64) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.sessions s \
             CROSS JOIN LATERAL unnest(array_append(s.parallel_turns, s.ai_turn)) AS r (turn) \
             JOIN croffle.events t ON t.cursor = r.turn AND t.bot_id = $1 \
             WHERE s.ai_turn IS NOT NULL) \
         OR EXISTS (SELECT 1 FROM croffle.approvals a \
             JOIN croffle.events e ON e.approval_id = a.id AND e.kind = 'approval_requested' \
             WHERE a.state = 'pending' AND e.bot_id = $1)",
    )
    .bind(bot)
    .fetch_one(&mut **tx)
    .await?)
}

/// A friend request can hold workspace rows while waiting for the account
/// directory. We already hold the directory lock, so never wait in reverse.
fn lock_error(error: sqlx::Error) -> Fault {
    if error
        .as_database_error()
        .is_some_and(|e| e.code().as_deref() == Some("55P03"))
    {
        Fault::Conflict
    } else {
        Fault::from(error)
    }
}

/// Unfile removed chats so a folder can still be undone. Invalidate only
/// undo records mentioning those chats; other moves retain their usual
/// parent and position checks. Room and folder IDs can equal chat IDs.
async fn remove_chats(tx: &mut Transaction<'_, Postgres>, sessions: &[i64]) -> Result<(), Fault> {
    sqlx::query(
        "DELETE FROM croffle.chat_organized WHERE chats && $1 OR EXISTS ( \
             SELECT 1 FROM jsonb_array_elements(placements) p \
             WHERE p->>'kind' = 'chat' AND (p->>'id')::bigint = ANY ($1))",
    )
    .bind(sessions)
    .execute(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM croffle.chat_order WHERE chat_id = ANY ($1)")
        .bind(sessions)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "UPDATE croffle.session_records SET deleted_at = now(), folder_id = NULL \
         WHERE id = ANY ($1)",
    )
    .bind(sessions)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
