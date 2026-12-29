//! PostgreSQL pool, startup migrations, and readiness probe.
//!
//! Errors leave this module only as [`DbFailure`], which carries a coarse
//! category and the SQLSTATE code. Driver and server messages are dropped
//! because they can quote connection parameters or row data.

use std::fmt;
use std::time::Duration;

use sqlx::migrate::{MigrateError, Migrator};
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions};
use sqlx::{Postgres, Transaction};

/// Schema-qualified migration bookkeeping table. Qualifying it keeps the
/// table's location independent of `search_path`: with the default
/// `"$user", public`, a role named `croffle` would otherwise resolve the
/// bookkeeping table into the `croffle` schema once migration 1 created it,
/// and the next startup would re-run every migration.
pub const MIGRATIONS_TABLE: &str = "public._sqlx_migrations";

const MAX_CONNECTIONS: u32 = 10;
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);
/// Each backend keeps about 5 MB of its own. sqlx hands out idle connections
/// first in, first out and workers poll every few seconds, so after a burst
/// all of them keep rotating and `idle_timeout` never fires. Only their
/// lifetime gives them back.
pub(crate) const MAX_LIFETIME: Duration = Duration::from_secs(5 * 60);

fn pool_options() -> PgPoolOptions {
    PgPoolOptions::new()
        .max_connections(MAX_CONNECTIONS)
        .min_connections(0)
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .max_lifetime(MAX_LIFETIME)
}

/// Opens the pool and verifies that one connection can be established.
pub async fn connect(options: PgConnectOptions) -> Result<PgPool, DbFailure> {
    pool_options()
        .connect_with(options)
        .await
        .map_err(|err| DbFailure::from_sqlx(&err))
}

/// Builds the pool without connecting; connections open on first use.
pub fn connect_lazy(options: PgConnectOptions) -> PgPool {
    pool_options().connect_lazy_with(options)
}

/// Migrations embedded from `engine/migrations` at compile time (see
/// `build.rs`), recorded in [`MIGRATIONS_TABLE`]. Applying them takes a
/// PostgreSQL advisory lock, so engines starting side by side during a
/// rolling update do not race.
pub fn migrator() -> Migrator {
    let mut migrator = sqlx::migrate!("./migrations");
    // "dangerous" only when renaming the table after migrations were
    // recorded; this name has been used since the first migration.
    migrator.dangerous_set_table_name(MIGRATIONS_TABLE);
    migrator
}

/// Applies all pending migrations.
pub async fn migrate(pool: &PgPool) -> Result<(), DbFailure> {
    tracing::trace!("incremental probe");
    migrator()
        .run(pool)
        .await
        .map_err(|err| DbFailure::from_migrate(&err))
}

/// A transaction for a short lookup nobody should wait for: the server
/// itself cancels each of its statements after `limit`, so that giving up
/// on one also ends its work.
pub(crate) async fn bounded(
    pool: &PgPool,
    limit: Duration,
) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('statement_timeout', $1, true)")
        .bind(limit.as_millis().to_string())
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

/// Runs a trivial query within `timeout`. Used for readiness.
pub async fn ping(pool: &PgPool, timeout: Duration) -> Result<(), DbFailure> {
    match tokio::time::timeout(timeout, sqlx::query("SELECT 1").execute(pool)).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(err)) => Err(DbFailure::from_sqlx(&err)),
        Err(_) => Err(DbFailure {
            kind: "timeout",
            sqlstate: None,
        }),
    }
}

/// A database failure reduced to fields that are safe to log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbFailure {
    kind: &'static str,
    sqlstate: Option<String>,
}

impl DbFailure {
    pub(crate) fn from_sqlx(err: &sqlx::Error) -> Self {
        let kind = match err {
            sqlx::Error::Configuration(_) => "configuration",
            sqlx::Error::Database(_) => "database",
            sqlx::Error::Io(_) => "io",
            sqlx::Error::Tls(_) => "tls",
            sqlx::Error::Protocol(_) => "protocol",
            sqlx::Error::PoolTimedOut => "pool_timeout",
            sqlx::Error::PoolClosed => "pool_closed",
            sqlx::Error::WorkerCrashed => "worker_crashed",
            sqlx::Error::Migrate(_) => "migration",
            _ => "other",
        };
        Self {
            kind,
            sqlstate: sqlstate(err),
        }
    }

    fn from_migrate(err: &MigrateError) -> Self {
        match err {
            MigrateError::Execute(inner) | MigrateError::ExecuteMigration(inner, _) => {
                let mut failure = Self::from_sqlx(inner);
                if failure.kind == "database" {
                    failure.kind = "migration_database";
                }
                failure
            }
            _ => Self {
                kind: "migration",
                sqlstate: None,
            },
        }
    }

    /// Coarse failure category, for example `io` or `database`.
    pub fn kind(&self) -> &'static str {
        self.kind
    }

    /// Five-character SQLSTATE reported by the server, if any.
    pub fn sqlstate(&self) -> Option<&str> {
        self.sqlstate.as_deref()
    }
}

impl fmt::Display for DbFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.sqlstate {
            Some(code) => write!(f, "{} error (SQLSTATE {code})", self.kind),
            None => write!(f, "{} error", self.kind),
        }
    }
}

impl std::error::Error for DbFailure {}

/// SQLSTATE codes are five characters from `[0-9A-Z]`; anything else is
/// discarded rather than logged.
fn sqlstate(err: &sqlx::Error) -> Option<String> {
    let code = err.as_database_error()?.code()?;
    (code.len() == 5
        && code
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase()))
    .then(|| code.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_errors_without_their_text() {
        let io = sqlx::Error::Io(std::io::Error::other("secret-detail"));
        let failure = DbFailure::from_sqlx(&io);
        assert_eq!(failure.kind(), "io");
        assert_eq!(failure.sqlstate(), None);
        assert!(!failure.to_string().contains("secret-detail"));

        assert_eq!(
            DbFailure::from_sqlx(&sqlx::Error::PoolTimedOut).kind(),
            "pool_timeout"
        );
        assert_eq!(
            DbFailure::from_sqlx(&sqlx::Error::Protocol("secret-detail".into())).to_string(),
            "protocol error"
        );
    }

    #[test]
    fn classifies_migration_errors() {
        let failure = DbFailure::from_migrate(&MigrateError::VersionMissing(7));
        assert_eq!(failure.kind(), "migration");
        let failure = DbFailure::from_migrate(&MigrateError::Execute(sqlx::Error::Io(
            std::io::Error::other("x"),
        )));
        assert_eq!(failure.kind(), "io");
    }

    #[test]
    fn displays_sqlstate_when_present() {
        let failure = DbFailure {
            kind: "database",
            sqlstate: Some("28P01".to_owned()),
        };
        assert_eq!(failure.to_string(), "database error (SQLSTATE 28P01)");
    }
}
