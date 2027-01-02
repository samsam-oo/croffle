//! Membership and invitations live in the primary workspace. Pairing tokens
//! and actors live only in the workspace of the account they authenticate.

use sqlx::{PgConnection, PgExecutor, Postgres, Transaction};
use tokio::sync::{Semaphore, SemaphorePermit};

use crate::accounts::Workspaces as _;
use crate::auth::{Auth, Contact, Credentials};
use crate::http::AppState;
use crate::{Fault, guard};

// Includes the original workspace.
pub(super) const MAX_USERS: i64 = 16;

pub(super) type Tx = Transaction<'static, Postgres>;

/// All operations that retain a connection while acquiring another share
/// this budget. Three operations using at most three connections leave one
/// of the ten pool connections free to release a lock they need.
pub(crate) async fn connection_budget() -> Result<SemaphorePermit<'static>, Fault> {
    static BUDGET: Semaphore = Semaphore::const_new(3);
    BUDGET.acquire().await.map_err(|_| Fault::Unavailable)
}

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

pub(super) fn display_name(input: &str) -> Result<&str, Fault> {
    let name = input.trim();
    if name.is_empty() || name.len() > 80 || name.chars().any(char::is_control) {
        return Err(Fault::Invalid);
    }
    guard::check(name)?;
    Ok(name)
}

pub(super) fn profile_error(err: sqlx::Error) -> Fault {
    match err.as_database_error() {
        Some(error) if error.is_unique_violation() => Fault::Conflict,
        _ => Fault::from(err),
    }
}

/// Keep the authenticating device locked through a control-plane change. On
/// the primary workspace use one connection; elsewhere the workspace side is
/// read-only and serves only to hold locks. Never split writes between them.
pub(crate) struct Writer {
    control: Tx,
    member: Option<Tx>,
    _budget: SemaphorePermit<'static>,
}

pub(crate) async fn writer(state: &AppState, device: i64) -> Result<Writer, Fault> {
    let budget = connection_budget().await?;
    let mut local = state.pool.begin().await?;
    sqlx::query("SELECT id FROM croffle.devices WHERE id = $1 AND kind = 'device' FOR KEY SHARE")
        .bind(device)
        .fetch_optional(&mut *local)
        .await?
        .ok_or(Fault::Unauthorized)?;
    let (control, member) = transactions(state, local).await?;
    Ok(Writer {
        control,
        member,
        _budget: budget,
    })
}

/// The original account's workspace and directory share one transaction.
pub(super) async fn transactions(state: &AppState, local: Tx) -> Result<(Tx, Option<Tx>), Fault> {
    if state.accounts.is_primary() {
        Ok((local, None))
    } else {
        Ok((state.accounts.control().begin().await?, Some(local)))
    }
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

    pub(super) async fn commit_workspace(self) -> Result<(), Fault> {
        if let Some(local) = self.member {
            local.commit().await?;
        } else {
            self.control.commit().await?;
        }
        Ok(())
    }

    pub(super) async fn manager(&mut self, me: &str) -> Result<bool, Fault> {
        lock_users(&mut self.control).await?;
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

/// Serialize membership changes against each other and profile writes. Never
/// keep this lock across workspace initialization.
async fn lock_users(conn: &mut PgConnection) -> Result<(), Fault> {
    sqlx::query("LOCK TABLE croffle.users IN SHARE ROW EXCLUSIVE MODE")
        .execute(conn)
        .await?;
    Ok(())
}

pub(crate) enum SignupError {
    Fault(Fault),
    MemberSetupUnavailable,
}

impl From<Fault> for SignupError {
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

impl From<sqlx::Error> for SignupError {
    fn from(error: sqlx::Error) -> Self {
        Self::Fault(error.into())
    }
}

pub(super) async fn capacity(conn: &mut PgConnection) -> Result<(), SignupError> {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.users")
        .fetch_one(conn)
        .await?;
    if count >= MAX_USERS {
        return Err(Fault::Limited.into());
    }
    Ok(())
}

pub(super) enum Invitation {
    Owner,
    Member,
}

/// Only the stored digest determines which account the link can set up.
pub(super) async fn pending(
    db: impl PgExecutor<'_>,
    hash: &[u8; 32],
) -> Result<Option<Invitation>, Fault> {
    let owner: Option<bool> = sqlx::query_scalar(
        "SELECT true FROM croffle.owner_setup WHERE hash = $1 AND expires_at > clock_timestamp() \
         UNION ALL \
         SELECT false FROM croffle.member_invites i \
         JOIN croffle.users u ON u.id = i.invited_by \
         WHERE i.hash = $1 AND (i.expires_at IS NULL OR i.expires_at > clock_timestamp()) \
         AND u.provisioned AND NOT u.suspended AND u.role IN ('owner', 'admin')",
    )
    .bind(hash.as_slice())
    .fetch_optional(db)
    .await?;
    Ok(owner.map(|owner| {
        if owner {
            Invitation::Owner
        } else {
            Invitation::Member
        }
    }))
}

/// The original workspace and its directory share a scope. Lock the
/// setup row before checking the deadline, so a concurrent replacement,
/// first pairing or expiry while waiting cannot authorize this update.
async fn claim_owner(
    tx: &mut Tx,
    hash: &[u8; 32],
    username: &str,
    name: &str,
    from: Contact,
) -> Result<Credentials, Fault> {
    lock_users(tx).await?;
    sqlx::query(
        "WITH setup AS (SELECT owner_id, expires_at FROM croffle.owner_setup \
                        WHERE hash = $1 FOR UPDATE) \
         UPDATE croffle.users u SET username = $2, name = $3 FROM setup \
         WHERE u.id = setup.owner_id AND u.is_primary AND u.role = 'owner' \
         AND setup.expires_at > clock_timestamp() RETURNING u.id",
    )
    .bind(hash.as_slice())
    .bind(username)
    .bind(name)
    .fetch_optional(&mut **tx)
    .await
    .map_err(profile_error)?
    .ok_or(Fault::Unauthorized)?;
    Auth::first_device(tx, None, from).await
}

/// Lock the single unpublished workspace across initialization, not
/// the directory. A cancelled request leaves neither a username nor a slot
/// behind. Recheck the invitation after waiting for any earlier redemption.
async fn stage(
    tx: &mut Tx,
    hash: &[u8; 32],
    username: &str,
    claim: Option<&[u8; 32]>,
) -> Result<String, SignupError> {
    let id: String = sqlx::query_scalar("SELECT id FROM croffle.member_setup FOR UPDATE")
        .fetch_one(&mut **tx)
        .await?;
    let valid: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM croffle.member_invites i JOIN croffle.users u ON u.id = i.invited_by \
         WHERE i.hash = $1 AND (expires_at IS NULL OR expires_at > clock_timestamp()) \
         AND u.provisioned AND NOT u.suspended AND u.role IN ('owner', 'admin') \
         AND (NOT reusable OR ($2::bytea IS NOT NULL AND NOT $2 = ANY(claim_hashes))))",
    )
    .bind(hash.as_slice())
    .bind(claim.map(<[u8; 32]>::as_slice))
    .fetch_one(&mut **tx)
    .await?;
    if !valid {
        return Err(Fault::Unauthorized.into());
    }
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.users WHERE username = $1 OR id = $2)",
    )
    .bind(username)
    .bind(&id)
    .fetch_one(&mut **tx)
    .await?;
    if taken {
        return Err(Fault::Conflict.into());
    }
    capacity(tx).await?;
    Ok(id)
}

pub(super) async fn join(
    state: &AppState,
    invitation: Invitation,
    hash: &[u8; 32],
    handle: &str,
    name: &str,
    from: Contact,
    claim: Option<[u8; 32]>,
) -> Result<Credentials, SignupError> {
    let username = username(handle)?;
    let name = display_name(name)?;
    let pass = state.drain().interactive()?;
    let accounts = &state.accounts;
    if let Invitation::Owner = invitation {
        let mut tx = accounts.control().begin().await?;
        let credentials = claim_owner(&mut tx, hash, &username, name, from).await?;
        tx.commit().await?;
        return Ok(credentials);
    }
    let live = accounts.live()?;
    let _setup = live.provisioning.lock().await;
    let budget = connection_budget().await?;
    let mut tx = accounts.control().begin().await?;
    let id = stage(&mut tx, hash, &username, claim.as_ref()).await?;
    let workspace = accounts
        .load(&id, false)
        .await
        .map_err(|_| SignupError::MemberSetupUnavailable)?;
    let mut local = workspace.pool.begin().await?;
    sqlx::query("LOCK TABLE croffle.devices IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *local)
        .await?;
    // Even if the process died between the two commits, never hand a
    // workspace that has recorded a device to another claimant. Retire
    // that unpublished workspace without spending the link or a user slot.
    let used: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.actors)")
        .fetch_one(&mut *local)
        .await?;
    sqlx::query("UPDATE croffle.member_setup SET id = DEFAULT")
        .execute(&mut *tx)
        .await?;
    if used {
        tx.commit().await?;
        return Err(Fault::Unavailable.into());
    }

    lock_users(&mut tx).await?;
    let inviter: String = sqlx::query_scalar(
        "WITH eligible AS MATERIALIZED (\
             SELECT i.hash FROM croffle.member_invites i JOIN croffle.users u ON u.id = i.invited_by \
             WHERE i.hash = $1 AND u.provisioned AND NOT u.suspended \
             AND u.role IN ('owner', 'admin') FOR UPDATE OF i), \
         spent AS (DELETE FROM croffle.member_invites i USING eligible e \
             WHERE i.hash = e.hash AND NOT reusable \
             AND (expires_at IS NULL OR expires_at > clock_timestamp()) RETURNING invited_by), \
         reused AS (UPDATE croffle.member_invites i SET claim_hashes = array_append(claim_hashes, $2) \
             FROM eligible e WHERE i.hash = e.hash AND reusable AND $2::bytea IS NOT NULL \
             AND NOT $2 = ANY(claim_hashes) AND (expires_at IS NULL OR expires_at > clock_timestamp()) \
             RETURNING invited_by) \
         SELECT invited_by FROM spent UNION ALL SELECT invited_by FROM reused",
    )
    .bind(hash.as_slice())
    .bind(claim.as_ref().map(<[u8; 32]>::as_slice))
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Unauthorized)?;
    capacity(&mut tx).await?;
    let route: Vec<u8> = sqlx::query_scalar(
        "INSERT INTO croffle.users (id, username, name, invited_by, provisioned) \
         VALUES ($1, $2, $3, $4, true) ON CONFLICT (workspace_id, username) DO NOTHING RETURNING route",
    )
    .bind(&id)
    .bind(username)
    .bind(name)
    .bind(inviter)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Conflict)?;

    // Only the directory commit publishes this route. An interrupted local
    // commit cannot leave a reachable device or an account without a key.
    let credentials = Auth::first_device(&mut local, Some(&route), from).await?;
    local.commit().await?;
    let accounts = accounts.clone();
    tokio::spawn(async move {
        let _pass = pass;
        let viewers = crate::changes::account_viewers(&mut tx, &id).await?;
        tx.commit().await?;
        drop(budget);
        for participant in viewers {
            accounts.changed(&participant, croffle_proto::v1::RpcMethod::AccountsGet);
            if participant != id {
                accounts.changed(&participant, croffle_proto::v1::RpcMethod::LinksList);
            }
        }
        if let Err(fault) = accounts.refresh(&id).await {
            // The device is active. Do not discard its only copy of the key.
            tracing::error!(fault = fault.code(), "member workers failed to start");
        }
        Ok::<_, Fault>(())
    })
    .await
    .map_err(|_| Fault::Unavailable)??;
    Ok(credentials)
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
            if value {
                // The locked directory row, not a caller-supplied scope, determines
                // which workspace to clear. Resume must not resurrect any link.
                if !primary {
                    sqlx::query("SELECT set_config('croffle.workspace', $1, true)")
                        .bind(&user)
                        .execute(&mut *tx.control)
                        .await?;
                }
                sqlx::query("DELETE FROM croffle.pairing_tokens")
                    .execute(&mut *tx.control)
                    .await?;
                sqlx::query("DELETE FROM croffle.linked_node_invites")
                    .execute(&mut *tx.control)
                    .await?;
                if !primary {
                    sqlx::query("SET LOCAL croffle.workspace = 'primary'")
                        .execute(&mut *tx.control)
                        .await?;
                }
                sqlx::query("DELETE FROM croffle.member_invites WHERE invited_by = $1")
                    .bind(&user)
                    .execute(&mut *tx.control)
                    .await?;
            }
            // Losing the HTTP client during COMMIT must not leave a suspended
            // workspace with its workers still running.
            let accounts = state.accounts.clone();
            return tokio::spawn(async move {
                let viewers = crate::changes::account_viewers(&mut tx.control, &user).await?;
                tx.commit().await?;
                for participant in viewers {
                    accounts.changed(&participant, croffle_proto::v1::RpcMethod::AccountsGet);
                    accounts.changed(&participant, croffle_proto::v1::RpcMethod::LinksList);
                }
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
    if next == "member" {
        sqlx::query("DELETE FROM croffle.member_invites WHERE invited_by = $1")
            .bind(&user)
            .execute(&mut *tx.control)
            .await?;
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
    let viewers = crate::changes::account_viewers(&mut tx.control, &user).await?;
    tx.commit().await?;
    for participant in viewers {
        state
            .accounts
            .changed(&participant, croffle_proto::v1::RpcMethod::AccountsGet);
        state
            .accounts
            .changed(&participant, croffle_proto::v1::RpcMethod::LinksList);
    }
    Ok(())
}
