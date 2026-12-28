//! Lock order: device, Vault file lock (if needed), control, passkey.
//! Never wait for a provider or a browser response with a control lock.

use serde::Deserialize;
use sqlx::{PgPool, Postgres, Transaction};
use url::Url;

use super::{Writer, passkey};
use crate::{Fault, ai::tools::schedule, http::AppState};

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Action {
    Unlock,
    RotateKey,
}

impl Action {
    pub(super) fn requires_lock(self) -> bool {
        self == Self::Unlock
    }
}

/// Capture at the start of work. A snapshot alone never authorizes dispatch.
pub(crate) async fn unlocked(pool: &PgPool) -> Result<i64, Fault> {
    sqlx::query_scalar("SELECT epoch FROM croffle.vault_control WHERE singleton AND NOT locked")
        .fetch_optional(pool)
        .await?
        .ok_or(Fault::Forbidden)
}

/// Pin the original authorization through the caller's short critical section.
pub(crate) async fn require_unlocked(
    tx: &mut Transaction<'_, Postgres>,
    epoch: i64,
) -> Result<(), Fault> {
    sqlx::query_scalar::<_, i32>(
        "SELECT 1 FROM croffle.vault_control WHERE singleton AND NOT locked AND epoch = $1 FOR SHARE",
    )
    .bind(epoch)
    .fetch_optional(&mut **tx)
    .await?
    .map(drop)
    .ok_or(Fault::Conflict)
}

async fn begin(state: &AppState, device: i64) -> Result<Transaction<'static, Postgres>, Fault> {
    let mut tx = state.pool.begin().await?;
    schedule::lock_devices(&mut tx, &[device]).await?;
    Ok(tx)
}

// Locking must not depend on being able to open the key or any sealed file.
// A second emergency lock also invalidates an outstanding unlock challenge.
pub(super) async fn lock(state: &AppState, device: i64) -> Result<(), Fault> {
    let mut tx = begin(state, device).await?;
    sqlx::query_scalar::<_, i64>(
        "UPDATE croffle.vault_control SET locked = true, epoch = epoch + 1 WHERE singleton RETURNING epoch",
    )
    .fetch_one(&mut *tx)
    .await?;
    passkey::invalidate(&mut tx).await?;
    tx.commit().await?;
    state.events.secret_input().cancel_all();
    Ok(())
}

pub(super) async fn change(
    state: &AppState,
    device: i64,
    rp: Option<Url>,
    action: Action,
    epoch: i64,
    proof: Option<Box<passkey::Assertion>>,
) -> Result<(), Fault> {
    let proof = proof.map(|proof| *proof);
    match action {
        Action::Unlock => {
            let mut tx = begin(state, device).await?;
            authorize(&mut tx, state, device, rp, action, epoch, proof).await?;
            tx.commit().await?;
        }
        Action::RotateKey => {
            // Take the file lock first. The epoch and counter roll back
            // with the generations if anything fails.
            let mut writer = Writer::begin(&state.pool, device).await?;
            authorize(&mut writer.tx, state, device, rp, action, epoch, proof).await?;
            writer.rotate().await?;
            state.events.secret_input().cancel_all();
        }
    }
    Ok(())
}

async fn authorize(
    tx: &mut Transaction<'_, Postgres>,
    state: &AppState,
    device: i64,
    rp: Option<Url>,
    action: Action,
    epoch: i64,
    proof: Option<passkey::Assertion>,
) -> Result<(), Fault> {
    let updated = sqlx::query(
        "UPDATE croffle.vault_control SET locked = false, epoch = epoch + 1 \
         WHERE singleton AND epoch = $1 AND locked = $2",
    )
    .bind(epoch)
    .bind(action.requires_lock())
    .execute(&mut **tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(Fault::Conflict);
    }
    passkey::verify_control(&state.passkeys, tx, device, rp, action, proof).await?;
    passkey::invalidate(tx).await
}
