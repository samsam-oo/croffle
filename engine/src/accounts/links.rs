//! Active links only. Invitation authority lives in the directory, sign-in
//! authority in the authenticated workspace. Neither list contains a secret.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use croffle_proto::v1::RpcMethod::LinksList;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use tokio::sync::Notify;

use super::Workspaces as _;
use super::directory::{self, SignupError, Writer};
use crate::http::{self, AppState};
use crate::{Fault, api, auth, changes};

const MAX_PERMANENT: i64 = 5;
const MAX_OPEN: i64 = 100;
const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Device,
    Invite,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Expiry {
    #[default]
    #[serde(rename = "5m")]
    FiveMinutes,
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "1d")]
    Day,
    #[serde(rename = "7d")]
    Week,
    Never,
    Date,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Options {
    #[serde(default)]
    expiry: Expiry,
    #[serde(default, deserialize_with = "crate::settings::present")]
    expires_at_ms: Option<i64>,
    #[serde(default)]
    reusable: bool,
}

impl Options {
    fn deadline(&self, now: i64) -> Result<Option<i64>, Fault> {
        match (&self.expiry, self.expires_at_ms) {
            (Expiry::FiveMinutes, None) => Ok(Some(now + 300_000)),
            (Expiry::Hour, None) => Ok(Some(now + 3_600_000)),
            (Expiry::Day, None) => Ok(Some(now + DAY_MS)),
            (Expiry::Week, None) => Ok(Some(now + 7 * DAY_MS)),
            (Expiry::Never, None) => Ok(None),
            (Expiry::Date, Some(at)) if at > now && at <= now + 366 * DAY_MS => Ok(Some(at)),
            _ => Err(Fault::Invalid),
        }
    }
}

#[derive(Serialize)]
pub(super) struct Link {
    id: String,
    kind: Kind,
    /// Account ID of whoever made it, as in the directory.
    issued_by: String,
    created_at_ms: i64,
    expires_at_ms: Option<i64>,
    reusable: bool,
    use_count: i32,
}

#[derive(Serialize)]
struct Snapshot {
    links: Vec<Link>,
}

pub(crate) async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match snapshot(&state, &headers).await {
        Ok(snapshot) => api::respond(StatusCode::OK, &snapshot),
        Err(fault) => http::fault(fault),
    }
}

async fn snapshot(state: &AppState, headers: &HeaderMap) -> Result<Snapshot, Fault> {
    let device = api::device(state, headers).await?;
    let me = state.accounts.id().await?;
    // Both scopes share the physical database. A read needs one connection,
    // retaining the same device and membership locks as a directory writer.
    let mut tx = state.pool.begin().await?;
    sqlx::query("SELECT id FROM croffle.devices WHERE id = $1 AND kind = 'device' FOR KEY SHARE")
        .bind(device)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Fault::Unauthorized)?;
    if !state.accounts.is_primary() {
        sqlx::query("SET LOCAL croffle.workspace = 'primary'")
            .execute(&mut *tx)
            .await?;
    }
    let manager: bool = sqlx::query_scalar(
        "SELECT role IN ('owner', 'admin') AND (SELECT count(*) FROM croffle.users) < $2 \
         FROM croffle.users WHERE id = $1 AND provisioned AND NOT suspended FOR SHARE",
    )
    .bind(&me)
    .bind(directory::MAX_USERS)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Forbidden)?;
    let mut links = Vec::new();
    if manager {
        collect(&mut tx, Kind::Invite, &me, &mut links).await?;
    }
    if !state.accounts.is_primary() {
        sqlx::query("SELECT set_config('croffle.workspace', $1, true)")
            .bind(&me)
            .execute(&mut *tx)
            .await?;
    }
    collect(&mut tx, Kind::Device, &me, &mut links).await?;
    links.sort_unstable_by(|a, b| (b.created_at_ms, &b.id).cmp(&(a.created_at_ms, &a.id)));
    Ok(Snapshot { links })
}

async fn collect(
    db: &mut PgConnection,
    kind: Kind,
    me: &str,
    links: &mut Vec<Link>,
) -> Result<(), Fault> {
    let sql = match kind {
        Kind::Device => {
            "SELECT link_id, NULL, floor(extract(epoch FROM coalesce(created_at, expires_at - interval '5 minutes')) * 1000)::bigint, \
            floor(extract(epoch FROM expires_at) * 1000)::bigint, reusable, cardinality(claim_hashes) \
            FROM croffle.pairing_tokens WHERE kind = 'device' AND (expires_at IS NULL OR expires_at > clock_timestamp())"
        }
        Kind::Invite => {
            "SELECT i.link_id, i.invited_by, floor(extract(epoch FROM coalesce(i.created_at, i.expires_at - interval '5 minutes')) * 1000)::bigint, \
            floor(extract(epoch FROM i.expires_at) * 1000)::bigint, i.reusable, cardinality(i.claim_hashes) \
            FROM croffle.member_invites i JOIN croffle.users u ON u.id = i.invited_by \
            WHERE u.provisioned AND NOT u.suspended AND u.role IN ('owner', 'admin') \
            AND (i.expires_at IS NULL OR i.expires_at > clock_timestamp())"
        }
    };
    for (id, issued_by, created_at_ms, expires_at_ms, reusable, use_count) in
        sqlx::query_as::<_, (String, Option<String>, i64, Option<i64>, bool, i32)>(sql)
            .fetch_all(db)
            .await?
    {
        links.push(Link {
            id,
            kind,
            issued_by: issued_by.unwrap_or_else(|| me.to_owned()),
            created_at_ms,
            expires_at_ms,
            reusable,
            use_count,
        });
    }
    Ok(())
}

impl Kind {
    async fn authorize(self, tx: &mut Writer, me: &str) -> Result<(), Fault> {
        match self {
            Self::Invite => {
                tx.manager(me).await?;
            }
            Self::Device => {
                // Serialize the count and insert across this account's devices.
                sqlx::query("SELECT FROM croffle.users WHERE id = $1 AND provisioned AND NOT suspended FOR NO KEY UPDATE")
                    .bind(me).fetch_optional(&mut **tx.control()).await?.ok_or(Fault::Forbidden)?;
            }
        }
        Ok(())
    }

    fn db(self, tx: &mut Writer) -> &mut PgConnection {
        match self {
            Self::Device => tx.workspace(),
            Self::Invite => tx.control(),
        }
    }

    async fn commit(self, state: &AppState, mut tx: Writer) -> Result<(), Fault> {
        match self {
            Self::Device => {
                tx.commit_workspace().await?;
                state.changes.publish(LinksList);
            }
            Self::Invite => {
                let viewers = changes::managers(tx.control()).await?;
                tx.commit().await?;
                for id in viewers {
                    state.accounts.changed(&id, LinksList);
                }
            }
        }
        Ok(())
    }
}

pub(super) async fn issue(
    state: &AppState,
    device: i64,
    me: &str,
    kind: Kind,
    options: Options,
) -> Result<(String, Link), SignupError> {
    let live = state.accounts.live()?;
    let (token, scope) = match kind {
        Kind::Device => (state.auth.credential().await?, live.slot(me)),
        Kind::Invite => (
            auth::secret()?,
            live.slot(&live.primary()?.accounts.id().await?),
        ),
    };
    let mut tx = directory::writer(state, device).await?;
    kind.authorize(&mut tx, me).await?;
    let db = kind.db(&mut tx);
    let (count, permanent, created_at_ms): (i64, i64, i64) = sqlx::query_as(match kind {
        Kind::Device => "SELECT count(*), count(*) FILTER (WHERE expires_at IS NULL), \
            floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint FROM croffle.pairing_tokens \
            WHERE kind = 'device' AND (expires_at IS NULL OR expires_at > clock_timestamp())",
        Kind::Invite => {
            directory::capacity(db).await?;
            "SELECT count(*), 0::bigint, floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint \
             FROM croffle.member_invites WHERE expires_at IS NULL OR expires_at > clock_timestamp()"
        }
    }).fetch_one(&mut *db).await?;
    let expires_at_ms = options.deadline(created_at_ms)?;
    if count >= MAX_OPEN || (expires_at_ms.is_none() && permanent >= MAX_PERMANENT) {
        return Err(Fault::Limited.into());
    }
    let digest = auth::digest(&token);
    let mut insert = sqlx::query_scalar(match kind {
        Kind::Device => "INSERT INTO croffle.pairing_tokens (hash, issued_by_device, created_at, expires_at, reusable, kind) \
            VALUES ($1, $2, to_timestamp($3::bigint / 1000.0), to_timestamp($4::bigint / 1000.0), $5, 'device') RETURNING link_id",
        Kind::Invite => "INSERT INTO croffle.member_invites (hash, issued_by_device, created_at, expires_at, reusable, invited_by) \
            VALUES ($1, $2, to_timestamp($3::bigint / 1000.0), to_timestamp($4::bigint / 1000.0), $5, $6) RETURNING link_id",
    })
    .bind(digest.as_slice())
    .bind(device)
    .bind(created_at_ms)
    .bind(expires_at_ms)
    .bind(options.reusable);
    if matches!(kind, Kind::Invite) {
        insert = insert.bind(me);
    }
    let id = insert.fetch_one(db).await?;
    kind.commit(state, tx).await?;
    if expires_at_ms.is_some() {
        scope.issued.notify_one();
    }
    Ok((
        hex::encode(token),
        Link {
            id,
            kind,
            issued_by: me.to_owned(),
            created_at_ms,
            expires_at_ms,
            reusable: options.reusable,
            use_count: 0,
        },
    ))
}

pub(super) async fn cancel(
    state: &AppState,
    device: i64,
    me: &str,
    kind: Kind,
    id: &str,
) -> Result<(), Fault> {
    if !super::valid_id(id) {
        return Err(Fault::Invalid);
    }
    let mut tx = directory::writer(state, device).await?;
    kind.authorize(&mut tx, me).await?;
    let result = sqlx::query(match kind {
        Kind::Device => "DELETE FROM croffle.pairing_tokens WHERE link_id = $1 AND kind = 'device'",
        Kind::Invite => "DELETE FROM croffle.member_invites WHERE link_id = $1",
    })
    .bind(id)
    .execute(kind.db(&mut tx))
    .await?;
    if result.rows_affected() == 0 {
        return Err(Fault::Invalid);
    }
    kind.commit(state, tx).await
}

// Expiry is always enforced on the database clock, even while the worker is
// stopped. Wake at the nearest deadline, on issuance, and for operator links
// made out of process. Recompute from durable rows after a restart.
pub(super) async fn expire(state: AppState, issued: Arc<Notify>) {
    loop {
        let wait = match sweep(&state).await {
            Ok(ms) => Duration::from_millis(ms.clamp(1, 60_000).unsigned_abs()),
            Err(fault) => {
                tracing::warn!(fault = fault.code(), "could not expire links");
                Duration::from_secs(5)
            }
        };
        tokio::select! {
            () = tokio::time::sleep(wait) => {},
            () = issued.notified() => {},
        }
    }
}

async fn sweep(state: &AppState) -> Result<i64, Fault> {
    let mut tx = state.pool.begin().await?;
    let removed =
        sqlx::query("DELETE FROM croffle.pairing_tokens WHERE expires_at <= clock_timestamp()")
            .execute(&mut *tx)
            .await?;
    let mut viewers = Vec::new();
    if state.accounts.is_primary()
        && sqlx::query("DELETE FROM croffle.member_invites WHERE expires_at <= clock_timestamp()")
            .execute(&mut *tx)
            .await?
            .rows_affected()
            > 0
    {
        viewers = changes::managers(&mut tx).await?;
    }
    let ms = sqlx::query_scalar(
        "SELECT coalesce(ceil(extract(epoch FROM (least( \
            (SELECT min(expires_at) FROM croffle.pairing_tokens), \
            (SELECT min(expires_at) FROM croffle.member_invites WHERE $1)) - clock_timestamp())) * 1000)::bigint, 60000)",
    ).bind(state.accounts.is_primary()).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    if removed.rows_affected() > 0 {
        state.changes.publish(LinksList);
    }
    for id in viewers {
        state.accounts.changed(&id, LinksList);
    }
    Ok(ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use croffle_engine_core::testing::Database;

    #[tokio::test]
    async fn expiry_after_restart_purges_both_kinds_and_notifies_without_another_issue() {
        let db = Database::create().await;
        let device = db.pair().await;
        let state = AppState::new(db.pool.clone());
        let me = state.accounts.id().await.expect("primary");
        for kind in [Kind::Device, Kind::Invite] {
            let options = Options {
                expiry: Expiry::Hour,
                expires_at_ms: None,
                reusable: true,
            };
            assert!(issue(&state, device, &me, kind, options).await.is_ok());
        }
        for sql in [
            "UPDATE croffle.pairing_tokens SET expires_at=now()",
            "UPDATE croffle.member_invites SET expires_at=now()",
        ] {
            sqlx::query(sql).execute(&db.pool).await.expect("expire");
        }
        drop(state);
        let state = AppState::new(db.pool.clone());
        state.accounts.id().await.expect("register primary");
        let mut changes = state.changes.subscribe();
        sweep(&state).await.expect("sweep on restart");
        assert_eq!(changes.try_recv(), Ok(LinksList));
        let remaining: i64 = sqlx::query_scalar("SELECT (SELECT count(*) FROM croffle.pairing_tokens) + (SELECT count(*) FROM croffle.member_invites)")
            .fetch_one(&db.pool).await.expect("remaining links");
        assert_eq!(remaining, 0);
        db.drop().await;
    }
}
