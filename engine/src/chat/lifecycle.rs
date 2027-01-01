//! Retire a bot's work and access in the transaction that hides its chats.
//! The roster, sessions, and event log keep their historical identities.

use sqlx::{Postgres, Transaction};

use super::{handoff, job};
use crate::{Fault, channels, events, integrations, mcp, settings};

/// Take the same locks, in order, as learning, automatic MCP setup and
/// registry writers. A memory sweep takes its review row before sessions.
pub(super) async fn lock(tx: &mut Transaction<'_, Postgres>, bot: i64) -> Result<(), Fault> {
    settings::lock_learning(tx, bot).await?;
    settings::lock_mcp(tx).await?;
    integrations::registry::lock(tx).await?;
    channels::registry::lock(tx).await?;
    sqlx::query("SELECT 1 FROM croffle.idle_reviews WHERE bot_id = $1 FOR UPDATE")
        .bind(bot)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The caller holds the bot and every affected session for update, with
/// no running or queued turns. Never silently decide an outstanding request
/// or transfer a channel (even a disabled one) to a different bot. Whether
/// schedules went with the chats, and the commands that are being stopped in
/// chats that stay, both of which the caller announces.
pub(super) async fn retire(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    sessions: &[i64],
) -> Result<(bool, Vec<i64>), Fault> {
    let blocked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.channel_connections \
                        WHERE config->'owner' = to_jsonb($1::bigint)) \
             OR EXISTS (SELECT 1 FROM croffle.approvals \
                        WHERE session_id = ANY($2) AND state = 'pending') \
             OR EXISTS (SELECT 1 FROM croffle.asking \
                        WHERE (session_id = ANY($2) OR bot_id = $1) AND turn IS NOT NULL \
                          AND ((status = 'pending' AND (expires_at IS NULL OR expires_at > now())) \
                            OR (answers IS NOT NULL AND resume_turn IS NULL)))",
    )
    .bind(bot)
    .bind(sessions)
    .fetch_one(&mut **tx)
    .await?;
    if blocked {
        return Err(Fault::Conflict);
    }

    // Removing the work queues also invalidates claims from a stale pass.
    // Check the actual rows removed, not a snapshot before taking the locks.
    let reviewing: bool = sqlx::query_scalar(
        "WITH idle AS (DELETE FROM croffle.idle_reviews WHERE bot_id = $1 RETURNING claim_expires), \
              dream AS (DELETE FROM croffle.dream_reviews WHERE bot_id = $1 RETURNING claim_expires), \
              skill AS (DELETE FROM croffle.skill_reviews WHERE session_id = ANY($2) RETURNING claim_expires) \
         SELECT EXISTS (SELECT 1 FROM idle WHERE claim_expires > now()) \
             OR EXISTS (SELECT 1 FROM dream WHERE claim_expires > now()) \
             OR EXISTS (SELECT 1 FROM skill WHERE claim_expires > now())",
    )
    .bind(bot)
    .bind(sessions)
    .fetch_one(&mut **tx)
    .await?;
    if reviewing {
        return Err(Fault::Conflict);
    }

    let schedules = sqlx::query("DELETE FROM croffle.schedules WHERE session_id = ANY($1)")
        .bind(sessions)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    handoff::retire(tx, bot, sessions).await?;

    let stopping = job::retire(tx, bot, sessions).await?;

    // Unredeemed authorization codes have no grant to cascade from.
    for statement in [
        "DELETE FROM croffle.connect_codes WHERE bot_id = $1",
        "DELETE FROM croffle.connect_grants WHERE bot_id = $1",
    ] {
        sqlx::query(statement).bind(bot).execute(&mut **tx).await?;
    }
    Ok((schedules > 0, stopping))
}

/// The work of chats that go while their bots stay. The caller holds them for
/// update and nothing runs in them.
pub(super) async fn retire_chats(
    tx: &mut Transaction<'_, Postgres>,
    sessions: &[i64],
) -> Result<(), Fault> {
    /// IDs start at 1.
    const NO_BOT: i64 = 0;
    for statement in [
        "UPDATE croffle.asking SET status = 'interrupted', closed_at = now(), prior_calls = '' \
         WHERE session_id = ANY ($1) AND turn IS NOT NULL AND status = 'pending'",
        "UPDATE croffle.asking SET answers = NULL, prior_calls = '' WHERE session_id = ANY ($1) AND answers IS NOT NULL",
        "DELETE FROM croffle.skill_reviews WHERE session_id = ANY ($1)",
        "DELETE FROM croffle.schedules WHERE session_id = ANY ($1)",
    ] {
        sqlx::query(statement)
            .bind(sessions)
            .execute(&mut **tx)
            .await?;
    }
    handoff::retire(tx, NO_BOT, sessions).await?;
    job::retire(tx, NO_BOT, sessions).await?;
    Ok(())
}

/// Remove only explicit assignments. Empty still means none; never turn it
/// into NULL (all bots, including future ones). Announce changes last.
pub(super) async fn grants(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    bot: i64,
) -> Result<(), Fault> {
    sqlx::query(
        "UPDATE croffle.node_grants SET bot_ids = array_remove(bot_ids, $1) WHERE $1 = ANY(bot_ids)",
    )
    .bind(bot)
    .execute(&mut **tx)
    .await?;
    let channels = channels::registry::remove_bot(tx, bot).await?;
    let accounts: Vec<String> =
        sqlx::query_scalar("SELECT id FROM croffle.integration_accounts WHERE $1 = ANY(bot_ids)")
            .bind(bot)
            .fetch_all(&mut **tx)
            .await?;
    for id in &accounts {
        sqlx::query(
            "UPDATE croffle.integration_accounts SET bot_ids = array_remove(bot_ids, $2), \
                 generation = $3 WHERE id = $1",
        )
        .bind(id)
        .bind(bot)
        .bind(integrations::registry::new_generation()?)
        .execute(&mut **tx)
        .await?;
    }
    let mut registry = mcp::registered(tx).await?;
    let mut changed = false;
    for server in &mut registry.servers {
        if let Some(ids) = &mut server.bot_ids
            && let Ok(index) = ids.binary_search(&bot)
        {
            ids.remove(index);
            changed = true;
        }
    }
    if changed {
        let value = serde_json::to_value(&registry).map_err(|_| Fault::Unavailable)?;
        settings::put(tx, device, "mcp", &value, false).await?;
    }
    for (changed, key) in [
        (channels, "channel_connections"),
        (!accounts.is_empty(), "integrations"),
    ] {
        if changed {
            events::append_in(tx, device, super::event(settings::EVENT_KIND, 0, 0, 0, key)).await?;
        }
    }
    Ok(())
}
