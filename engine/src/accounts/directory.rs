//! Membership is authoritative in the control database. Pairing tokens and
//! actors live only in the database of the account they authenticate.

use sqlx::{PgConnection, Postgres, Transaction};

use crate::auth::{Auth, Kind};
use crate::http::AppState;
use crate::{Fault, guard};

// Includes the original workspace. Each additional workspace has its own pool.
const MAX_USERS: i64 = 16;

type Tx = Transaction<'static, Postgres>;

pub(crate) fn username(input: &str) -> Result<String, Fault> {
    let input = input.trim();
    let name = input.strip_prefix('@').unwrap_or(input);
    if !(3..=32).contains(&name.len())
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(Fault::Invalid);
    }
    guard::check(name)?;
    Ok(name.to_ascii_lowercase())
}

/// Keep the authenticating device locked through a control-plane change. On
/// the primary workspace use one connection; elsewhere the workspace side is
/// read-only and serves only to hold locks. Never split writes between them.
pub(crate) struct Writer {
    control: Tx,
    member: Option<Tx>,
}

pub(crate) async fn writer(state: &AppState, device: i64) -> Result<Writer, Fault> {
    let mut local = state.pool.begin().await?;
    sqlx::query("SELECT id FROM croffle.devices WHERE id = $1 AND kind = 'device' FOR KEY SHARE")
        .bind(device)
        .fetch_optional(&mut *local)
        .await?
        .ok_or(Fault::Unauthorized)?;
    let (control, member) = if state.accounts.is_primary() {
        (local, None)
    } else {
        (state.accounts.control().begin().await?, Some(local))
    };
    Ok(Writer { control, member })
}

impl Writer {
    pub(crate) fn control(&mut self) -> &mut Tx {
        &mut self.control
    }

    pub(crate) fn workspace(&mut self) -> &mut PgConnection {
        self.member.as_mut().unwrap_or(&mut self.control)
    }

    pub(crate) async fn commit(self) -> Result<(), Fault> {
        self.control.commit().await?;
        Ok(())
    }

    /// Serialize rare membership changes, including account reservations,
    /// against each other and profile writes before checking authority. Never
    /// keep this lock across database provisioning.
    async fn manager(&mut self, me: &str) -> Result<bool, Fault> {
        sqlx::query("LOCK TABLE croffle.users IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut *self.control)
            .await?;
        sqlx::query_scalar(
            "SELECT role = 'owner' FROM croffle.users WHERE id = $1 AND provisioned \
             AND NOT suspended AND role IN ('owner', 'admin')",
        )
        .bind(me)
        .fetch_optional(&mut *self.control)
        .await?
        .ok_or(Fault::Forbidden)
    }
}

/// Only the person who already holds this device can add a device to the
/// account. Commit the token in the workspace, not the directory.
pub(super) async fn pair(state: &AppState, device: i64, me: &str) -> Result<String, Fault> {
    let token = state.auth.credential().await?;
    let mut tx = writer(state, device).await?;
    sqlx::query(
        "SELECT id FROM croffle.users WHERE id = $1 AND provisioned AND NOT suspended FOR SHARE",
    )
    .bind(me)
    .fetch_optional(&mut *tx.control)
    .await?
    .ok_or(Fault::Forbidden)?;
    let token = Auth::issue_in(tx.workspace(), Kind::Device, token).await?;
    if let Some(local) = tx.member {
        local.commit().await?;
    } else {
        tx.control.commit().await?;
    }
    Ok(token)
}

/// A failed CREATE DATABASE or interrupted migration leaves a durable
/// reservation. Only the original inviter may resume it, with the same input.
async fn reserve(
    state: &AppState,
    device: i64,
    me: &str,
    username: &str,
    name: &str,
) -> Result<String, Fault> {
    let mut tx = writer(state, device).await?;
    tx.manager(me).await?;
    let existing: Option<(String, bool)> = sqlx::query_as(
        "SELECT id, invited_by IS NOT DISTINCT FROM $2 AND name = $3 \
         AND role = 'member' AND NOT suspended FROM croffle.users WHERE username = $1",
    )
    .bind(username)
    .bind(me)
    .bind(name)
    .fetch_optional(&mut *tx.control)
    .await?;
    if let Some((id, retry)) = existing {
        return if retry { Ok(id) } else { Err(Fault::Conflict) };
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.users")
        .fetch_one(&mut *tx.control)
        .await?;
    if count >= MAX_USERS {
        return Err(Fault::Limited);
    }
    let id = sqlx::query_scalar(
        "INSERT INTO croffle.users (username, name, invited_by) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(username)
    .bind(name)
    .bind(me)
    .fetch_one(&mut *tx.control)
    .await?;
    tx.commit().await?;
    Ok(id)
}

pub(super) async fn invite(
    state: &AppState,
    device: i64,
    me: &str,
    username: &str,
    name: &str,
) -> Result<String, Fault> {
    let id = reserve(state, device, me, username, name).await?;
    let workspace = state.accounts.provision(&id).await?;
    let token = workspace.auth.credential().await?;
    let mut caller = writer(state, device).await?;
    caller.manager(me).await?;
    sqlx::query(
        "SELECT id FROM croffle.users WHERE id = $1 AND provisioned AND NOT suspended \
         AND role = 'member' AND invited_by = $2 AND username = $3 AND name = $4",
    )
    .bind(&id)
    .bind(me)
    .bind(username)
    .bind(name)
    .fetch_optional(&mut *caller.control)
    .await?
    .ok_or(Fault::Conflict)?;

    // Exclude concurrent redemptions (DELETE of the token and INSERT of the
    // device in one statement) before taking the snapshot below. Actors are
    // permanent even after revoking every device. A manager can replace an
    // expired initial invitation, never sign into an account that was used.
    let mut local = workspace.pool.begin().await?;
    sqlx::query("LOCK TABLE croffle.pairing_tokens IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *local)
        .await?;
    let claimed_or_pending: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.actors) OR EXISTS \
         (SELECT 1 FROM croffle.pairing_tokens WHERE kind = 'device' AND expires_at > now())",
    )
    .fetch_one(&mut *local)
    .await?;
    if claimed_or_pending {
        return Err(Fault::Conflict);
    }
    let token = Auth::issue_in(&mut local, Kind::Device, token).await?;
    local.commit().await?;
    Ok(token)
}

pub(super) enum Action {
    Role(String),
    Transfer,
    Suspend(bool),
}

pub(super) async fn manage(
    state: &AppState,
    device: i64,
    me: &str,
    user: String,
    action: Action,
) -> Result<(), Fault> {
    if user.len() != 32 || !user.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(Fault::Invalid);
    }
    let mut tx = writer(state, device).await?;
    let owner = tx.manager(me).await?;
    if user == me || (!owner && !matches!(action, Action::Suspend(_))) {
        return Err(Fault::Forbidden);
    }
    let (role, suspended, primary): (String, bool, bool) = sqlx::query_as(
        "SELECT role, suspended, is_primary FROM croffle.users WHERE id = $1 AND provisioned",
    )
    .bind(&user)
    .fetch_optional(&mut *tx.control)
    .await?
    .ok_or(Fault::Invalid)?;
    if role == "owner" || (!owner && role != "member") {
        return Err(Fault::Forbidden);
    }
    let next = match action {
        Action::Suspend(value) => {
            sqlx::query("UPDATE croffle.users SET suspended = $2 WHERE id = $1")
                .bind(&user)
                .bind(value)
                .execute(&mut *tx.control)
                .await?;
            // Losing the HTTP client during COMMIT must not leave a suspended
            // workspace with its workers still running.
            let accounts = state.accounts.clone();
            return tokio::spawn(async move {
                tx.commit().await?;
                accounts.refresh(&user).await
            })
            .await
            .map_err(|_| Fault::Unavailable)?;
        }
        Action::Transfer => "owner",
        Action::Role(role) if role == "admin" => "admin",
        Action::Role(role) if role == "member" => "member",
        Action::Role(_) => return Err(Fault::Invalid),
    };
    // Keep the successor's device from disappearing before the role change
    // commits. Never put the sole owner role behind an unused invitation.
    let mut successor;
    if next != "member" {
        if suspended {
            return Err(Fault::Conflict);
        }
        let workspace: &mut PgConnection = if primary {
            &mut tx.control
        } else {
            let target = state.accounts.workspace(&user).await?;
            successor = target.pool.begin().await?;
            &mut successor
        };
        sqlx::query("SELECT 1 FROM croffle.devices WHERE kind = 'device' LIMIT 1 FOR KEY SHARE")
            .fetch_optional(workspace)
            .await?
            .ok_or(Fault::Conflict)?;
    }
    if next == "owner" {
        sqlx::query("UPDATE croffle.users SET role = 'admin' WHERE id = $1")
            .bind(me)
            .execute(&mut *tx.control)
            .await?;
    }
    sqlx::query("UPDATE croffle.users SET role = $2 WHERE id = $1")
        .bind(&user)
        .bind(next)
        .execute(&mut *tx.control)
        .await?;
    tx.commit().await
}
