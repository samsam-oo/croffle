//! A turn that is due without a message, and when the next one of its
//! schedule is.

use sqlx::{Postgres, Transaction};

use super::chain::Step;
use super::handoff;
use crate::{Fault, schedule_cron};

/// Moves schedule `id` to its next occurrence, or deletes it when `once`.
/// Not for a cron schedule, which [`advance_cron`] moves.
pub async fn advance(tx: &mut Transaction<'_, Postgres>, id: i64, once: bool) -> Result<(), Fault> {
    let advance = if once {
        "DELETE FROM croffle.schedules WHERE id = $1"
    } else {
        "UPDATE croffle.schedules \
         SET due_at = croffle.schedule_next(due_at, zone, recurrence, every_seconds, \
                                            local_time, now()) \
         WHERE id = $1"
    };
    sqlx::query(advance).bind(id).execute(&mut **tx).await?;
    Ok(())
}

/// Moves the cron schedule `id` to the first match of `cron` in `zone`
/// strictly after `now`, in whole Unix seconds of the database clock, so
/// matches missed meanwhile are skipped.
pub async fn advance_cron(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    cron: &str,
    zone: &str,
    now: i64,
) -> Result<(), Fault> {
    let due = schedule_cron::next(cron, zone, now)?;
    sqlx::query("UPDATE croffle.schedules SET due_at = to_timestamp($2::bigint) WHERE id = $1")
        .bind(id)
        .bind(due)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// A claimed automatic turn, ready to start: the acting device, the bot
/// that answers, the event the turn answers, and the model input.
pub struct Start {
    pub device: i64,
    pub bot: i64,
    pub kind: &'static str,
    pub text: String,
    pub prompt: String,
    /// The turn that asked for it, `None` when a device did, and how this one
    /// follows from that.
    pub source: Option<i64>,
    pub step: Step,
}

impl Start {
    pub fn of(device: i64, step: Step, launch: handoff::Launch) -> Self {
        Self {
            device,
            source: Some(launch.source),
            step,
            bot: launch.bot,
            kind: launch.kind,
            text: launch.text,
            prompt: launch.prompt,
        }
    }
}
