//! PostgreSQL pool, startup migrations, and readiness probe.
//!
//! Errors leave this module only as [`DbFailure`], which carries a coarse
//! category and the SQLSTATE code. Driver and server messages are dropped
//! because they can quote connection parameters or row data.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream};
use futures_util::{StreamExt, TryStreamExt};
use sqlx::migrate::{MigrateError, Migrator};
use sqlx::postgres::{
    PgConnectOptions, PgPoolOptions, PgQueryResult, PgRow, PgStatement, PgTypeInfo,
};
use sqlx::{AssertSqlSafe, Either, Execute, Executor, Postgres, SqlSafeStr, SqlStr, Transaction};

pub mod importer;

/// A pool handle bound to one workspace, not a raw SQLx runtime pool.
///
/// Administrator handles created by [`connect`] deliberately retain SQLx's
/// unwrapped executor behavior for setup, DDL and migrations. Runtime handles,
/// and member handles derived from either kind, execute every operation in a
/// transaction whose workspace and role end with that transaction.
#[derive(Clone)]
pub struct PgPool {
    inner: sqlx::PgPool,
    scope: Arc<Scope>,
    runtime: bool,
}

struct Scope {
    member: Option<Box<str>>,
    statement: SqlStr,
}

impl fmt::Debug for PgPool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PgPool")
            .field("member", &self.member_id())
            .field("runtime", &self.runtime)
            .finish_non_exhaustive()
    }
}

impl PgPool {
    fn admin(inner: sqlx::PgPool) -> Self {
        Self {
            inner,
            scope: Arc::new(Scope {
                member: None,
                statement: "SET LOCAL croffle.workspace = 'primary'".into_sql_str(),
            }),
            runtime: false,
        }
    }

    /// Builds an administrator pool from a URL without opening a connection.
    pub fn connect_lazy(url: &str) -> Result<Self, sqlx::Error> {
        Ok(connect_lazy(url.parse()?))
    }

    fn scoped(&self) -> bool {
        self.runtime || self.member_id().is_some()
    }

    /// Derives a member handle over the same physical pool. IDs come from the
    /// trusted directory; no names or request-supplied SQL enter this statement.
    ///
    /// # Panics
    /// Panics when `id` is not a server-generated 32-character lowercase hex ID.
    pub fn workspace(&self, id: &str) -> Self {
        assert!(
            id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "invalid workspace ID"
        );
        Self {
            inner: self.inner.clone(),
            scope: Arc::new(Scope {
                member: Some(id.into()),
                // Only the strictly checked hex ID is interpolated. SET LOCAL,
                // unlike SELECT set_config, does not acquire a snapshot before
                // a caller can choose SET TRANSACTION's isolation level.
                statement: AssertSqlSafe(format!("SET LOCAL croffle.workspace = '{id}'"))
                    .into_sql_str(),
            }),
            runtime: self.runtime,
        }
    }

    pub fn member_id(&self) -> Option<&str> {
        self.scope.member.as_deref()
    }

    /// Whether two handles address the same workspace in the same backing pool.
    /// Equal workspace IDs alone never equate separate installations.
    pub(crate) fn same_workspace(&self, other: &Self) -> bool {
        std::ptr::eq(self.inner.options(), other.inner.options())
            && self.member_id() == other.member_id()
    }

    /// Actual physical connection options, including the runtime LOGIN role.
    pub fn connect_options(&self) -> Arc<PgConnectOptions> {
        self.inner.connect_options()
    }

    /// Raw access is reserved for unscoped administrator setup and migrations.
    /// There is intentionally no Deref or Acquire escape from runtime handles.
    ///
    /// # Panics
    /// Panics on a runtime or member handle.
    pub fn raw(&self) -> &sqlx::PgPool {
        assert!(!self.scoped(), "raw access requires an administrator pool");
        &self.inner
    }

    /// Begins a real transaction. The returned SQLx transaction must be
    /// committed for writes; dropping it rolls back both data and context.
    pub async fn begin(&self) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
        let mut tx = self.inner.begin().await?;
        if !self.runtime && self.member_id().is_some() {
            sqlx::query("SET LOCAL ROLE croffle_runtime")
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query(self.scope.statement.clone())
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    /// Member scopes own no physical pool; dropping them releases their
    /// handle. Only the primary/admin lifecycle shuts the shared pool down.
    pub async fn close(&self) {
        if self.member_id().is_none() {
            self.inner.close().await;
        }
    }
}

impl<'c> Executor<'c> for &'c PgPool {
    type Database = Postgres;

    fn execute<'e, 'q: 'e, E>(self, query: E) -> BoxFuture<'e, Result<PgQueryResult, sqlx::Error>>
    where
        'c: 'e,
        E: 'q + Execute<'q, Postgres>,
    {
        if !self.scoped() {
            return self.inner.execute(query);
        }
        Box::pin(async move {
            let mut tx = self.begin().await?;
            let result = (&mut *tx).execute(query).await?;
            tx.commit().await?;
            Ok(result)
        })
    }

    fn fetch_many<'e, 'q: 'e, E>(
        self,
        query: E,
    ) -> BoxStream<'e, Result<Either<PgQueryResult, PgRow>, sqlx::Error>>
    where
        'c: 'e,
        E: 'q + Execute<'q, Postgres>,
    {
        if !self.scoped() {
            return self.inner.fetch_many(query);
        }
        // A row (including RETURNING) must not escape before COMMIT succeeds.
        // Consumers requiring incremental reads should use an explicit begin()
        // and stream from its connection, then commit the transaction themselves.
        stream::once(async move {
            let mut tx = self.begin().await?;
            let results: Vec<_> = (&mut *tx).fetch_many(query).try_collect().await?;
            tx.commit().await?;
            Ok::<_, sqlx::Error>(stream::iter(results.into_iter().map(Ok)))
        })
        .try_flatten()
        .boxed()
    }

    fn fetch_all<'e, 'q: 'e, E>(self, query: E) -> BoxFuture<'e, Result<Vec<PgRow>, sqlx::Error>>
    where
        'c: 'e,
        E: 'q + Execute<'q, Postgres>,
    {
        if !self.scoped() {
            return self.inner.fetch_all(query);
        }
        Box::pin(async move {
            let mut tx = self.begin().await?;
            let rows = (&mut *tx).fetch_all(query).await?;
            tx.commit().await?;
            Ok(rows)
        })
    }

    fn fetch_optional<'e, 'q: 'e, E>(
        self,
        query: E,
    ) -> BoxFuture<'e, Result<Option<PgRow>, sqlx::Error>>
    where
        'c: 'e,
        E: 'q + Execute<'q, Postgres>,
    {
        if !self.scoped() {
            return self.inner.fetch_optional(query);
        }
        Box::pin(async move {
            let mut tx = self.begin().await?;
            let row = (&mut *tx).fetch_optional(query).await?;
            tx.commit().await?;
            Ok(row)
        })
    }

    fn prepare_with<'e>(
        self,
        sql: SqlStr,
        parameters: &'e [PgTypeInfo],
    ) -> BoxFuture<'e, Result<PgStatement, sqlx::Error>>
    where
        'c: 'e,
    {
        if !self.scoped() {
            return self.inner.prepare_with(sql, parameters);
        }
        Box::pin(async move {
            let mut tx = self.begin().await?;
            let statement = (&mut *tx).prepare_with(sql, parameters).await?;
            tx.commit().await?;
            Ok(statement)
        })
    }

    fn describe<'e>(
        self,
        sql: SqlStr,
    ) -> BoxFuture<'e, Result<sqlx::Describe<Postgres>, sqlx::Error>>
    where
        'c: 'e,
    {
        if !self.scoped() {
            return self.inner.describe(sql);
        }
        Box::pin(async move {
            let mut tx = self.begin().await?;
            let description = (&mut *tx).describe(sql).await?;
            tx.commit().await?;
            Ok(description)
        })
    }
}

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

fn admin_options() -> PgPoolOptions {
    pool_options().after_connect(|connection, _| {
        Box::pin(async move {
            // Administrator-only compatibility for test fixtures and migrations
            // that predate workspace_id. Runtime pools never set session context.
            sqlx::query("SET croffle.workspace = 'primary'")
                .execute(connection)
                .await?;
            Ok(())
        })
    })
}

/// Opens the pool and verifies that one connection can be established.
pub async fn connect(options: PgConnectOptions) -> Result<PgPool, DbFailure> {
    admin_options()
        .connect_with(options)
        .await
        .map(PgPool::admin)
        .map_err(|err| DbFailure::from_sqlx(&err))
}

/// Builds the pool without connecting; connections open on first use.
pub fn connect_lazy(options: PgConnectOptions) -> PgPool {
    PgPool::admin(admin_options().connect_lazy_with(options))
}

/// Opens the production pool as the actual restricted LOGIN role, never as
/// the schema owner with a session-level SET ROLE. The administrator pool
/// remains the caller's responsibility and must be closed before serving.
pub async fn runtime(admin: &PgPool) -> Result<PgPool, DbFailure> {
    if admin.scoped() {
        return Err(DbFailure::new("runtime_configuration"));
    }
    let mut options = admin
        .connect_options()
        .as_ref()
        .clone()
        .username("croffle_runtime");
    match std::env::var("CROFFLE_RUNTIME_PASSWORD") {
        Ok(password) if !password.is_empty() => options = options.password(&password),
        Ok(_) | Err(std::env::VarError::NotPresent) => {}
        Err(std::env::VarError::NotUnicode(_)) => {
            return Err(DbFailure::new("runtime_configuration"));
        }
    }
    let inner = pool_options()
        .after_connect(|connection, _| {
            Box::pin(async move {
                let safe: bool = sqlx::query_scalar(
                    "SELECT current_user = 'croffle_runtime' \
                        AND session_user = 'croffle_runtime' \
                        AND current_setting('row_security') = 'on' \
                        AND nullif(current_setting('croffle.workspace', true), '') IS NULL \
                        AND EXISTS (SELECT 1 FROM pg_roles r \
                            WHERE r.rolname = current_user AND r.rolcanlogin \
                            AND NOT r.rolsuper AND NOT r.rolbypassrls \
                            AND NOT r.rolcreatedb AND NOT r.rolcreaterole \
                            AND NOT r.rolreplication) \
                        AND NOT EXISTS (SELECT 1 FROM pg_roles r \
                            WHERE r.rolname <> current_user \
                            AND pg_has_role(current_user, r.oid, 'MEMBER'))",
                )
                .fetch_one(connection)
                .await?;
                if !safe {
                    return Err(sqlx::Error::Configuration(
                        "unsafe runtime database role or session".into(),
                    ));
                }
                Ok(())
            })
        })
        .connect_with(options)
        .await
        .map_err(|err| DbFailure::from_sqlx(&err))?;
    let scope = Arc::new(Scope {
        member: None,
        statement: "SET LOCAL croffle.workspace = 'primary'".into_sql_str(),
    });
    let pool = PgPool {
        inner,
        scope,
        runtime: true,
    };
    if let Err(failure) = validate_runtime(&pool).await {
        pool.close().await;
        return Err(failure);
    }
    Ok(pool)
}

async fn validate_runtime(pool: &PgPool) -> Result<(), DbFailure> {
    let safe: bool = sqlx::query_scalar(
        "SELECT \
            EXISTS (SELECT 1 FROM pg_namespace n WHERE n.nspname = 'croffle' \
                AND NOT pg_has_role(current_user, n.nspowner, 'MEMBER') \
                AND has_schema_privilege(n.oid, 'USAGE') \
                AND NOT has_schema_privilege(n.oid, 'CREATE')) \
            AND NOT EXISTS (SELECT 1 FROM pg_database d \
                WHERE d.datname = current_database() \
                AND (pg_has_role(current_user, d.datdba, 'MEMBER') \
                    OR has_database_privilege(d.oid, 'CREATE'))) \
            AND NOT EXISTS (SELECT 1 FROM pg_class c \
                JOIN pg_namespace n ON n.oid = c.relnamespace \
                WHERE n.nspname = 'croffle' AND ( \
                    pg_has_role(current_user, c.relowner, 'MEMBER') \
                    OR (c.relkind IN ('r', 'p') AND ( \
                        NOT c.relrowsecurity OR NOT c.relforcerowsecurity \
                        OR NOT has_table_privilege(c.oid, 'SELECT') \
                        OR NOT has_table_privilege(c.oid, 'INSERT') \
                        OR NOT has_table_privilege(c.oid, 'UPDATE') \
                        OR NOT has_table_privilege(c.oid, 'DELETE') \
                        OR has_table_privilege(c.oid, 'TRUNCATE') \
                        OR NOT EXISTS (SELECT 1 FROM pg_attribute a \
                            WHERE a.attrelid = c.oid AND a.attname = 'workspace_id' \
                            AND a.atttypid = 'text'::regtype AND a.attnotnull \
                            AND NOT a.attisdropped))) \
                    OR (c.relkind = 'v' AND NOT coalesce( \
                        c.reloptions @> ARRAY['security_invoker=true'], false)) \
                    OR c.relkind = 'm' \
                    OR CASE WHEN c.relkind = 'S' THEN ( \
                        NOT has_sequence_privilege(c.oid, 'USAGE') \
                        OR NOT has_sequence_privilege(c.oid, 'SELECT')) ELSE false END))",
    )
    .fetch_one(pool)
    .await
    .map_err(|err| DbFailure::from_sqlx(&err))?;
    if !safe {
        return Err(DbFailure::new("runtime_privileges"));
    }
    let pending: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.users \
            WHERE workspace_id = 'primary' AND NOT is_primary \
                AND provisioned AND NOT workspace_imported)",
    )
    .fetch_one(pool)
    .await
    .map_err(|err| DbFailure::from_sqlx(&err))?;
    if pending {
        return Err(DbFailure::new("workspace_import_required"));
    }
    Ok(())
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

/// Whether the database has exactly the migrations of this version. Only
/// reads, also from a database that has none.
pub async fn is_current(pool: &PgPool) -> Result<bool, DbFailure> {
    let started: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
        .bind(MIGRATIONS_TABLE)
        .fetch_one(pool)
        .await
        .map_err(|err| DbFailure::from_sqlx(&err))?;
    if !started {
        return Ok(false);
    }
    let applied: Vec<i64> = sqlx::query_scalar(
        "SELECT version FROM public._sqlx_migrations WHERE success ORDER BY version",
    )
    .fetch_all(pool)
    .await
    .map_err(|err| DbFailure::from_sqlx(&err))?;
    let migrator = migrator();
    Ok(migrator
        .iter()
        .map(|migration| migration.version)
        .eq(applied))
}

/// Applies all pending migrations.
pub async fn migrate(pool: &PgPool) -> Result<(), DbFailure> {
    migrator()
        .run(pool.raw())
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
    pub(crate) fn new(kind: &'static str) -> Self {
        Self {
            kind,
            sqlstate: None,
        }
    }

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
