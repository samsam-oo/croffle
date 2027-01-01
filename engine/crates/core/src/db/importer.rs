//! Offline, lossless cutover from the separately marked member databases.
//!
//! Source transactions are always rolled back, including schema upgrades. The
//! destination has one outer transaction, so a dry run exercises the real copy,
//! constraints and migrations without publishing any part of the cutover.

use std::time::Duration;

use futures_util::TryStreamExt;
use sqlx::migrate::Migrate;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{AssertSqlSafe, PgConnection, Postgres, Transaction};

use super::DbFailure;

const FIRST_RLS_MIGRATION: i64 = 190;
const SOURCE_PREFIX: &str = "croffle_user_";
const STAGING: &str = "pg_temp.croffle_workspace_import";

type Result<T, E = DbFailure> = std::result::Result<T, E>;

struct Source {
    id: String,
    // Retain the pool until its transaction has explicitly rolled back.
    pool: sqlx::PgPool,
    tx: Transaction<'static, Postgres>,
}

#[derive(Debug, PartialEq, Eq)]
struct Column {
    name: String,
    data_type: String,
    generated: bool,
}

struct Table {
    name: String,
    columns: Vec<Column>,
}

// Extend only for tables created after the last possible source version
// (0189). Never filter the source: unexpected data must still fail closed.
const POST_RLS_TABLES: &[&str] = &["acp_sessions", "acp_steps", "acp_links"];

struct Sequence {
    name: String,
    columns: Vec<(String, String)>,
    next: i64,
}

struct Trigger {
    table: String,
    name: String,
    enabled: String,
}

struct ForeignKey {
    table: String,
    name: String,
}

fn failure(kind: &'static str) -> DbFailure {
    DbFailure::new(kind)
}

fn sql(error: sqlx::Error) -> DbFailure {
    DbFailure::from_sqlx(&error)
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

// Identifiers come from PostgreSQL catalogs, but still need quoting: extension
// and future migration identifiers need not follow today's naming convention.
fn ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn table_name(name: &str) -> String {
    format!("croffle.{}", ident(name))
}

async fn execute(conn: &mut PgConnection, statement: String) -> Result<()> {
    sqlx::raw_sql(AssertSqlSafe(statement))
        .execute(conn)
        .await
        .map_err(sql)?;
    Ok(())
}

async fn pool(options: PgConnectOptions) -> Result<sqlx::PgPool> {
    PgPoolOptions::new()
        .max_connections(1)
        .min_connections(0)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(options)
        .await
        .map_err(sql)
}

/// Imports every pending legacy member into the primary database. Stop all
/// engines and other writers first. Neither mode deletes databases or touches
/// profile volumes. Only coarse failures and aggregate counts leave this module.
pub async fn run(options: PgConnectOptions, dry_run: bool) -> Result<()> {
    let destination = pool(options.clone()).await?;
    let mut tx = destination.begin().await.map_err(sql)?;
    configure(&mut tx).await?;
    context(&mut tx, "primary").await?;
    let actual: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&mut *tx)
        .await
        .map_err(sql)?;
    if actual.starts_with(SOURCE_PREFIX)
        || options.get_database().is_some_and(|name| name != actual)
    {
        return Err(failure("import_primary_database"));
    }
    // Keep SQLx's migration lock for the entire outer transaction. Its apply()
    // uses nested savepoints, never a commit of this transaction.
    tx.lock()
        .await
        .map_err(|error| DbFailure::from_migrate(&error))?;
    lock_tables(&mut tx).await?;
    let current = current_schema(&mut tx).await?;
    if !current {
        protect_sequences(&mut tx).await?;
        upgrade(&mut tx, None).await?;
        lock_tables(&mut tx).await?;
    }
    context(&mut tx, "primary").await?;

    let primary: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM croffle.users WHERE workspace_id = 'primary' AND is_primary AND provisioned",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(sql)?;
    let [primary] = primary.as_slice() else {
        return Err(failure("import_primary_directory"));
    };
    if !valid_id(primary) {
        return Err(failure("import_primary_directory"));
    }
    let members: Vec<(String, bool)> = sqlx::query_as(
        "SELECT id, workspace_imported FROM croffle.users \
         WHERE workspace_id = 'primary' AND NOT is_primary AND provisioned ORDER BY id",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(sql)?;
    let all_members: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM croffle.users \
         WHERE workspace_id = 'primary' AND NOT is_primary ORDER BY id",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(sql)?;
    if all_members.iter().any(|id| !valid_id(id) || id == primary) {
        return Err(failure("import_primary_directory"));
    }

    // A completed cutover (including an owner-only installation) is a true
    // no-op. Even RESTART at the same next value changes last_value/is_called,
    // so do not touch allocators, triggers or constraints in this case.
    if current && members.iter().all(|(_, imported)| *imported) {
        tx.unlock()
            .await
            .map_err(|error| DbFailure::from_migrate(&error))?;
        tx.rollback().await.map_err(sql)?;
        destination.close().await;
        tracing::info!(
            dry_run,
            workspaces = 0,
            tables = 0,
            rows = 0,
            "workspace import verified"
        );
        return Ok(());
    }
    if current {
        protect_sequences(&mut tx).await?;
    }

    let (new_tables, destination_tables): (Vec<_>, Vec<_>) = tables(&mut tx)
        .await?
        .into_iter()
        .partition(|table| POST_RLS_TABLES.contains(&table.name.as_str()));
    let triggers = disable_triggers(&mut tx).await?;
    let foreign_keys = defer_foreign_keys(&mut tx).await?;
    let mut high_water = sequences(&mut tx).await?;
    // The sequence is shared after cutover, but identifiers remain unchanged.
    // Explicitly inserted IDs may be above the allocator, so inspect all known
    // workspaces, including members imported by an earlier invocation.
    for workspace in std::iter::once("primary").chain(all_members.iter().map(String::as_str)) {
        context(&mut tx, workspace).await?;
        raise_from_rows(&mut tx, &mut high_water, true).await?;
    }

    let mut sources = Vec::new();
    let mut copied_rows = 0_u64;
    for (id, imported) in &members {
        if *imported {
            continue;
        }
        validate_source(&mut tx, primary, id).await?;
        let source_pool = pool(options.clone().database(&format!("{SOURCE_PREFIX}{id}"))).await?;
        let mut source = source_pool.begin().await.map_err(sql)?;
        configure(&mut source).await?;
        // Check the connected database as well as pg_database: a proxy must not
        // silently route a correctly marked name to the primary database.
        let source_actual: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(&mut *source)
            .await
            .map_err(sql)?;
        if source_actual != format!("{SOURCE_PREFIX}{id}") {
            return Err(failure("import_source_database"));
        }
        validate_source(&mut source, primary, id).await?;
        source
            .lock()
            .await
            .map_err(|error| DbFailure::from_migrate(&error))?;
        let version: Option<i64> =
            sqlx::query_scalar("SELECT max(version) FROM public._sqlx_migrations WHERE success")
                .fetch_one(&mut *source)
                .await
                .map_err(sql)?;
        if version.is_none_or(|version| !(85..FIRST_RLS_MIGRATION).contains(&version)) {
            return Err(failure("import_source_version"));
        }
        lock_tables(&mut source).await?;
        // nextval() normally survives rollback. RESTART first gives each old
        // sequence transactional storage, so even an upgrading migration that
        // allocates IDs cannot change a source's allocator on rollback.
        protect_sequences(&mut source).await?;
        upgrade(&mut source, Some(FIRST_RLS_MIGRATION - 1)).await?;
        lock_tables(&mut source).await?;
        let source_tables = tables(&mut source).await?;
        validate_tables(&destination_tables, &source_tables)?;
        context(&mut tx, id).await?;
        for table in &new_tables {
            require_empty(&mut tx, &table_name(&table.name), id).await?;
        }
        for (destination_table, source_table) in destination_tables.iter().zip(&source_tables) {
            copied_rows = copied_rows
                .checked_add(
                    copy_table(&mut source, &mut tx, source_table, destination_table, id).await?,
                )
                .ok_or_else(|| failure("import_count_overflow"))?;
        }
        let mut source_sequences = sequences(&mut source).await?;
        raise_from_rows(&mut source, &mut source_sequences, false).await?;
        merge_sequences(&mut high_water, &source_sequences)?;
        sources.push(Source {
            id: id.clone(),
            pool: source_pool,
            tx: source,
        });
    }

    // Check every FK before publishing any completion flag, then restore its
    // original immediate/deferrable semantics and every user trigger state.
    execute(&mut tx, "SET CONSTRAINTS ALL IMMEDIATE".into()).await?;
    for foreign_key in foreign_keys {
        execute(
            &mut tx,
            format!(
                "ALTER TABLE {} ALTER CONSTRAINT {} NOT DEFERRABLE INITIALLY IMMEDIATE",
                table_name(&foreign_key.table),
                ident(&foreign_key.name),
            ),
        )
        .await?;
    }
    restart_sequences(&mut tx, &high_water).await?;
    context(&mut tx, "primary").await?;
    for source in &sources {
        let updated = sqlx::query(
            "UPDATE croffle.users SET workspace_imported = true \
             WHERE workspace_id = 'primary' AND id = $1 \
               AND NOT is_primary AND provisioned AND NOT workspace_imported",
        )
        .bind(&source.id)
        .execute(&mut *tx)
        .await
        .map_err(sql)?;
        if updated.rows_affected() != 1 {
            return Err(failure("import_directory_changed"));
        }
    }
    restore_triggers(&mut tx, triggers).await?;
    let imported = sources.len();
    // Sources remain locked until the destination transaction has completed.
    tx.unlock()
        .await
        .map_err(|error| DbFailure::from_migrate(&error))?;
    if dry_run {
        tx.rollback().await.map_err(sql)?;
    } else {
        tx.commit().await.map_err(sql)?;
    }
    for source in sources {
        source.tx.rollback().await.map_err(sql)?;
        source.pool.close().await;
    }
    destination.close().await;
    tracing::info!(
        dry_run,
        workspaces = imported,
        tables = destination_tables.len(),
        rows = copied_rows,
        "workspace import verified"
    );
    Ok(())
}

async fn configure(conn: &mut PgConnection) -> Result<()> {
    // Deterministic, lossless COPY text representations across databases,
    // including bytea, timestamps, floating point and extension value types.
    execute(
        conn,
        "SET LOCAL lock_timeout = '5s'; \
         SET LOCAL DateStyle = 'ISO, YMD'; \
         SET LOCAL IntervalStyle = 'postgres'; \
         SET LOCAL TimeZone = 'UTC'; \
         SET LOCAL extra_float_digits = 3; \
         SET LOCAL bytea_output = 'hex'"
            .into(),
    )
    .await
}

async fn context(conn: &mut PgConnection, workspace: &str) -> Result<()> {
    sqlx::query("SELECT set_config('croffle.workspace', $1, true)")
        .bind(workspace)
        .execute(conn)
        .await
        .map_err(sql)?;
    Ok(())
}

async fn current_schema(conn: &mut PgConnection) -> Result<bool> {
    let recorded: bool =
        sqlx::query_scalar("SELECT to_regclass('public._sqlx_migrations') IS NOT NULL")
            .fetch_one(&mut *conn)
            .await
            .map_err(sql)?;
    if !recorded {
        return Ok(false);
    }
    if conn
        .dirty_version(super::MIGRATIONS_TABLE)
        .await
        .map_err(|error| DbFailure::from_migrate(&error))?
        .is_some()
    {
        return Ok(false);
    }
    let applied = conn
        .list_applied_migrations(super::MIGRATIONS_TABLE)
        .await
        .map_err(|error| DbFailure::from_migrate(&error))?;
    let migrator = super::migrator();
    // Only an exact, clean ledger may bypass SQLx validation/application.
    // Missing, unknown or changed migrations take the normal upgrade path,
    // which diagnoses them within the rollback-protected transaction.
    Ok(applied
        .iter()
        .map(|migration| (migration.version, migration.checksum.as_ref()))
        .eq(migrator
            .iter()
            .filter(|migration| !migration.migration_type.is_down_migration())
            .map(|migration| (migration.version, migration.checksum.as_ref()))))
}

async fn upgrade(conn: &mut PgConnection, target: Option<i64>) -> Result<()> {
    let mut migrator = super::migrator();
    // No migration may escape our outer transaction. SQLx uses savepoints for
    // ordinary migrations when run on this already-transactional connection.
    if migrator.iter().any(|migration| {
        !migration.migration_type.is_down_migration()
            && target.is_none_or(|target| migration.version <= target)
            && migration.no_tx
    }) {
        return Err(failure("import_nontransactional_migration"));
    }
    migrator.set_locking(false);
    migrator
        .run_direct(target, conn, false)
        .await
        .map_err(|error| DbFailure::from_migrate(&error))
}

async fn validate_source(conn: &mut PgConnection, primary: &str, member: &str) -> Result<()> {
    if !valid_id(member) || primary == member {
        return Err(failure("import_source_identity"));
    }
    let name = format!("{SOURCE_PREFIX}{member}");
    let expected = format!("croffle:{primary}:{member}");
    let metadata: Option<(bool, bool, Option<String>)> = sqlx::query_as(
        "SELECT pg_get_userbyid(datdba) = current_user, datallowconn, \
                shobj_description(oid, 'pg_database') \
         FROM pg_database WHERE datname = $1",
    )
    .bind(name)
    .fetch_optional(conn)
    .await
    .map_err(sql)?;
    if !matches!(metadata, Some((true, true, Some(marker))) if marker == expected) {
        return Err(failure("import_source_ownership"));
    }
    Ok(())
}

async fn table_names(conn: &mut PgConnection) -> Result<Vec<String>> {
    sqlx::query_scalar(
        "SELECT c.relname::text FROM pg_class c \
         JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = 'croffle' AND c.relkind IN ('r', 'p') AND NOT c.relispartition \
         ORDER BY c.relname",
    )
    .fetch_all(conn)
    .await
    .map_err(sql)
}

async fn lock_tables(conn: &mut PgConnection) -> Result<()> {
    // No view is used: events/bots/sessions intentionally omit hidden records.
    let names = table_names(conn).await?;
    if !names.is_empty() {
        execute(
            conn,
            format!(
                "LOCK TABLE {} IN ACCESS EXCLUSIVE MODE",
                names
                    .iter()
                    .map(|name| table_name(name))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        )
        .await?;
    }
    Ok(())
}

async fn tables(conn: &mut PgConnection) -> Result<Vec<Table>> {
    let mut tables = Vec::new();
    for name in table_names(conn).await? {
        let columns: Vec<(String, String, bool)> = sqlx::query_as(
            "SELECT a.attname::text, format_type(a.atttypid, a.atttypmod), a.attgenerated <> '' \
             FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid \
             JOIN pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = 'croffle' AND c.relname = $1 \
             AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum",
        )
        .bind(&name)
        .fetch_all(&mut *conn)
        .await
        .map_err(sql)?;
        tables.push(Table {
            name,
            columns: columns
                .into_iter()
                .map(|(name, data_type, generated)| Column {
                    name,
                    data_type,
                    generated,
                })
                .collect(),
        });
    }
    Ok(tables)
}

fn validate_tables(destination: &[Table], source: &[Table]) -> Result<()> {
    if !destination
        .iter()
        .map(|table| &table.name)
        .eq(source.iter().map(|table| &table.name))
    {
        return Err(failure("import_schema_tables"));
    }
    for (destination, source) in destination.iter().zip(source) {
        // What comes from 0190 on is newer than any source, `workspace_id`
        // first. Copied rows take the defaults of those columns. Generated
        // columns are never copied, and 0203 made one of them anew.
        let expected = destination
            .columns
            .iter()
            .take_while(|column| column.name != "workspace_id")
            .filter(|column| !column.generated);
        let copied = source.columns.iter().filter(|column| !column.generated);
        if !expected.eq(copied) {
            return Err(failure("import_schema_columns"));
        }
    }
    Ok(())
}

async fn require_empty(destination: &mut PgConnection, name: &str, workspace: &str) -> Result<()> {
    let existing: bool = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT 1 FROM {name} WHERE workspace_id = $1)"
    )))
    .bind(workspace)
    .fetch_one(destination)
    .await
    .map_err(sql)?;
    if existing {
        return Err(failure("import_destination_not_empty"));
    }
    Ok(())
}

async fn copy_table(
    source: &mut PgConnection,
    destination: &mut PgConnection,
    source_table: &Table,
    destination_table: &Table,
    workspace: &str,
) -> Result<u64> {
    let name = table_name(&source_table.name);
    require_empty(destination, &name, workspace).await?;
    let count: i64 = sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {name}")))
        .fetch_one(&mut *source)
        .await
        .map_err(sql)?;
    let count = u64::try_from(count).map_err(|_| failure("import_count_overflow"))?;
    let columns = source_table
        .columns
        .iter()
        .filter(|column| !column.generated)
        .map(|column| ident(&column.name))
        .collect::<Vec<_>>()
        .join(", ");
    if columns.is_empty()
        || !destination_table
            .columns
            .iter()
            .any(|column| column.name == "workspace_id")
    {
        return Err(failure("import_schema_columns"));
    }
    execute(
        destination,
        format!("CREATE TEMP TABLE croffle_workspace_import ON COMMIT DROP AS SELECT {columns} FROM {name} WITH NO DATA"),
    )
    .await?;
    let mut incoming = destination
        .copy_in_raw(&format!(
            "COPY {STAGING} ({columns}) FROM STDIN WITH (FORMAT text)"
        ))
        .await
        .map_err(sql)?;
    let mut outgoing = match source
        .copy_out_raw(&format!(
            "COPY {name} ({columns}) TO STDOUT WITH (FORMAT text)"
        ))
        .await
    {
        Ok(outgoing) => outgoing,
        Err(error) => {
            let _ = incoming.abort("workspace import aborted").await;
            return Err(sql(error));
        }
    };
    loop {
        let chunk = match outgoing.try_next().await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(error) => {
                let _ = incoming.abort("workspace import aborted").await;
                return Err(sql(error));
            }
        };
        if let Err(error) = incoming.send(chunk).await {
            let _ = incoming.abort("workspace import aborted").await;
            return Err(sql(error));
        }
    }
    drop(outgoing);
    let copied = incoming.finish().await.map_err(sql)?;
    if copied != count {
        return Err(failure("import_copy_count"));
    }
    let inserted = sqlx::query(AssertSqlSafe(format!(
        "INSERT INTO {name} (workspace_id, {columns}) OVERRIDING SYSTEM VALUE \
         SELECT $1, {columns} FROM {STAGING}"
    )))
    .bind(workspace)
    .execute(&mut *destination)
    .await
    .map_err(sql)?;
    let verified: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT count(*) FROM {name} WHERE workspace_id = $1"
    )))
    .bind(workspace)
    .fetch_one(&mut *destination)
    .await
    .map_err(sql)?;
    if inserted.rows_affected() != count || u64::try_from(verified).ok() != Some(count) {
        return Err(failure("import_copy_count"));
    }
    execute(destination, format!("DROP TABLE {STAGING}")).await?;
    // Never log table contents, account IDs, connection options or SQL errors.
    tracing::info!(
        table = source_table.name,
        rows = count,
        "workspace table verified"
    );
    Ok(count)
}

async fn disable_triggers(conn: &mut PgConnection) -> Result<Vec<Trigger>> {
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT c.relname::text, t.tgname::text, t.tgenabled::text \
         FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid \
         JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = 'croffle' AND NOT t.tgisinternal AND t.tgenabled <> 'D' \
         ORDER BY c.relname, t.tgname",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(sql)?;
    let mut triggers = Vec::new();
    for (table, name, enabled) in rows {
        execute(
            conn,
            format!(
                "ALTER TABLE {} DISABLE TRIGGER {}",
                table_name(&table),
                ident(&name)
            ),
        )
        .await?;
        triggers.push(Trigger {
            table,
            name,
            enabled,
        });
    }
    Ok(triggers)
}

async fn restore_triggers(conn: &mut PgConnection, triggers: Vec<Trigger>) -> Result<()> {
    for trigger in triggers {
        let mode = match trigger.enabled.as_str() {
            "O" => "ENABLE",
            "A" => "ENABLE ALWAYS",
            "R" => "ENABLE REPLICA",
            _ => return Err(failure("import_trigger_state")),
        };
        execute(
            conn,
            format!(
                "ALTER TABLE {} {mode} TRIGGER {}",
                table_name(&trigger.table),
                ident(&trigger.name)
            ),
        )
        .await?;
    }
    Ok(())
}

async fn defer_foreign_keys(conn: &mut PgConnection) -> Result<Vec<ForeignKey>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT c.relname::text, k.conname::text FROM pg_constraint k \
         JOIN pg_class c ON c.oid = k.conrelid JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = 'croffle' AND k.contype = 'f' AND NOT k.condeferrable \
         ORDER BY c.relname, k.conname",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(sql)?;
    let mut keys = Vec::new();
    for (table, name) in rows {
        execute(
            conn,
            format!(
                "ALTER TABLE {} ALTER CONSTRAINT {} DEFERRABLE INITIALLY DEFERRED",
                table_name(&table),
                ident(&name)
            ),
        )
        .await?;
        keys.push(ForeignKey { table, name });
    }
    execute(conn, "SET CONSTRAINTS ALL DEFERRED".into()).await?;
    Ok(keys)
}

async fn sequences(conn: &mut PgConnection) -> Result<Vec<Sequence>> {
    // Include standalone lease/claim/revision sequences as well as identities.
    // pg_get_serial_sequence alone would silently lose those allocated gaps.
    let rows: Vec<(String, i64, bool)> = sqlx::query_as(
        "SELECT s.relname::text, q.seqincrement, q.seqcycle \
         FROM pg_class s JOIN pg_namespace n ON n.oid = s.relnamespace \
         JOIN pg_sequence q ON q.seqrelid = s.oid \
         WHERE n.nspname = 'croffle' AND s.relkind = 'S' ORDER BY s.relname",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(sql)?;
    let mut sequences = Vec::new();
    for (name, increment, cycle) in rows {
        // Engine allocators are ascending, noncycling sequences. Fail closed
        // if an operator customized one instead of guessing at its semantics.
        if increment != 1 || cycle {
            return Err(failure("import_sequence_options"));
        }
        let (last, called): (i64, bool) = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT last_value, is_called FROM {}",
            table_name(&name)
        )))
        .fetch_one(&mut *conn)
        .await
        .map_err(sql)?;
        let next = if called {
            last.checked_add(1)
                .ok_or_else(|| failure("import_sequence_exhausted"))?
        } else {
            last
        };
        let columns = sequence_columns(conn, &name).await?;
        sequences.push(Sequence {
            name,
            columns,
            next,
        });
    }
    Ok(sequences)
}

async fn sequence_columns(
    conn: &mut PgConnection,
    sequence: &str,
) -> Result<Vec<(String, String)>> {
    // Catalog dependencies cover identity/serial ownership and every nextval
    // default, even when several columns share the same standalone allocator.
    // Leases and review claims are assigned in UPDATE statements, so those
    // existing engine contracts have no pg_attrdef dependency to discover.
    sqlx::query_as(
        "WITH targets AS ( \
             SELECT d.refobjid AS table_oid, d.refobjsubid AS attnum \
             FROM pg_depend d \
             WHERE d.classid = 'pg_class'::regclass \
               AND d.objid = to_regclass(format('croffle.%I', $1::text)) \
               AND d.refclassid = 'pg_class'::regclass AND d.deptype IN ('a', 'i') \
             UNION \
             SELECT ad.adrelid, ad.adnum \
             FROM pg_depend d JOIN pg_attrdef ad ON ad.oid = d.objid \
             WHERE d.classid = 'pg_attrdef'::regclass \
               AND d.refclassid = 'pg_class'::regclass \
               AND d.refobjid = to_regclass(format('croffle.%I', $1::text)) \
             UNION \
             SELECT c.oid, a.attnum FROM pg_class c \
             JOIN pg_namespace n ON n.oid = c.relnamespace \
             JOIN pg_attribute a ON a.attrelid = c.oid \
             WHERE n.nspname = 'croffle' AND c.relkind IN ('r', 'p') \
               AND a.attnum > 0 AND NOT a.attisdropped \
               AND (($1 = 'session_leases' AND c.relname IN ('sessions', 'session_records') \
                     AND a.attname = 'lease') \
                 OR ($1 = 'idle_claims' \
                     AND c.relname IN ('idle_reviews', 'skill_reviews', 'dream_reviews') \
                     AND a.attname = 'claim')) \
         ) \
         SELECT c.relname::text, a.attname::text FROM targets x \
         JOIN pg_class c ON c.oid = x.table_oid \
         JOIN pg_namespace n ON n.oid = c.relnamespace \
         JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = x.attnum \
         WHERE n.nspname = 'croffle' AND a.attnum > 0 AND NOT a.attisdropped \
         ORDER BY c.relname, a.attname",
    )
    .bind(sequence)
    .fetch_all(conn)
    .await
    .map_err(sql)
}

async fn protect_sequences(conn: &mut PgConnection) -> Result<()> {
    let sequences = sequences(conn).await?;
    restart_sequences(conn, &sequences).await
}

async fn restart_sequences(conn: &mut PgConnection, sequences: &[Sequence]) -> Result<()> {
    for sequence in sequences {
        execute(
            conn,
            format!(
                "ALTER SEQUENCE {} RESTART WITH {}",
                table_name(&sequence.name),
                sequence.next
            ),
        )
        .await?;
    }
    Ok(())
}

async fn raise_from_rows(
    conn: &mut PgConnection,
    sequences: &mut [Sequence],
    scoped: bool,
) -> Result<()> {
    // Explicit scope also matters for an operator connected as a superuser:
    // that role bypasses FORCE RLS, unlike the ordinary migration owner.
    let predicate = if scoped {
        " WHERE workspace_id = croffle.workspace()"
    } else {
        ""
    };
    for sequence in sequences {
        for (table, column) in &sequence.columns {
            let maximum: Option<i64> = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT max({})::bigint FROM {}{predicate}",
                ident(column),
                table_name(table),
            )))
            .fetch_one(&mut *conn)
            .await
            .map_err(sql)?;
            if let Some(maximum) = maximum {
                sequence.next = sequence.next.max(
                    maximum
                        .checked_add(1)
                        .ok_or_else(|| failure("import_sequence_exhausted"))?,
                );
            }
        }
    }
    Ok(())
}

fn merge_sequences(destination: &mut [Sequence], source: &[Sequence]) -> Result<()> {
    let mut legacy = destination.iter_mut().filter(|sequence| {
        !matches!(sequence.columns.as_slice(), [(table, column)] if POST_RLS_TABLES.contains(&table.as_str()) && column == "id")
    });
    for source in source {
        let destination = legacy
            .next()
            .ok_or_else(|| failure("import_schema_sequences"))?;
        if destination.name != source.name || destination.columns != source.columns {
            return Err(failure("import_schema_sequences"));
        }
        destination.next = destination.next.max(source.next);
    }
    if legacy.next().is_some() {
        return Err(failure("import_schema_sequences"));
    }
    Ok(())
}
