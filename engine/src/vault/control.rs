//! Lock order: device, Vault file lock (if needed), control.
//! Never wait for a provider or a browser response with a control lock.

use crate::db::PgPool;
use sqlx::{Postgres, Transaction};

use super::Writer;
use crate::{Fault, ai::tools::schedule, http::AppState};

pub(super) enum Action {
    Unlock,
    RotateKey,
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
// A second emergency lock also invalidates stale unlock requests.
pub(super) async fn lock(state: &AppState, device: i64) -> Result<(), Fault> {
    let mut tx = begin(state, device).await?;
    sqlx::query_scalar::<_, i64>(
        "UPDATE croffle.vault_control SET locked = true, epoch = epoch + 1 WHERE singleton RETURNING epoch",
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    state.events.secret_input().cancel_all();
    state.nodes.login_names().clear();
    state
        .changes
        .publish(croffle_proto::v1::RpcMethod::VaultChange);
    Ok(())
}

pub(super) async fn change(
    state: &AppState,
    device: i64,
    action: Action,
    epoch: i64,
) -> Result<(), Fault> {
    match action {
        Action::Unlock => {
            let mut tx = begin(state, device).await?;
            advance_epoch(&mut tx, action, epoch).await?;
            tx.commit().await?;
        }
        Action::RotateKey => {
            // Take the file lock first. The epoch rolls back with the
            // generations if anything fails.
            let mut writer = Writer::begin(&state.pool, device).await?;
            advance_epoch(&mut writer.tx, action, epoch).await?;
            writer.rotate().await?;
            state.events.secret_input().cancel_all();
        }
    }
    state.nodes.login_names().clear();
    super::warm_up_soon(state, device);
    state
        .changes
        .publish(croffle_proto::v1::RpcMethod::VaultChange);
    Ok(())
}

async fn advance_epoch(
    tx: &mut Transaction<'_, Postgres>,
    action: Action,
    epoch: i64,
) -> Result<(), Fault> {
    let updated = sqlx::query(
        "UPDATE croffle.vault_control SET locked = false, epoch = epoch + 1 \
         WHERE singleton AND epoch = $1 AND locked = $2",
    )
    .bind(epoch)
    .bind(matches!(action, Action::Unlock))
    .execute(&mut **tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(Fault::Conflict);
    }
    Ok(())
}
