//! Isolation is a property of every table, not just tables with application
//! fixtures. The synthetic test changes only a throwaway transaction and rolls
//! back its DDL as well as its rows; the other tests keep real constraints.

use croffle_engine::db;
use sqlx::{AssertSqlSafe, Row};

use crate::support::TestDb;

mod cutover;

const ALICE: &str = "a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1";
const BOB: &str = "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";

#[tokio::test]
async fn every_table_key_foreign_key_and_view_preserves_the_workspace_boundary() {
    let database = TestDb::migrated().await;
    let admin = database.pool().await;
    sqlx::raw_sql(
        r#"
DO $$
DECLARE
    relation record;
    workspace smallint;
    runtime oid;
    seen integer := 0;
BEGIN
    SELECT oid INTO STRICT runtime FROM pg_roles
    WHERE rolname = 'croffle_runtime' AND rolcanlogin AND NOT rolsuper AND NOT rolbypassrls;
    IF has_schema_privilege(runtime, 'croffle', 'CREATE') THEN
        RAISE EXCEPTION 'runtime may create objects in croffle';
    END IF;
    FOR relation IN
        SELECT c.* FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'croffle' AND c.relkind IN ('r', 'p', 'f', 'v', 'm')
    LOOP
        IF relation.relkind = 'v' THEN
            IF NOT coalesce(relation.reloptions @> ARRAY['security_invoker=true'], false) THEN
                RAISE EXCEPTION 'view % is not security_invoker', relation.relname;
            END IF;
            CONTINUE;
        END IF;
        IF relation.relkind NOT IN ('r', 'p') THEN
            RAISE EXCEPTION 'relation % cannot enforce table RLS', relation.relname;
        END IF;
        seen := seen + 1;
        IF NOT relation.relrowsecurity OR NOT relation.relforcerowsecurity
            OR relation.relowner = runtime THEN
            RAISE EXCEPTION 'table % does not force non-owner RLS', relation.relname;
        END IF;
        SELECT a.attnum INTO STRICT workspace
        FROM pg_attribute a JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum
        WHERE a.attrelid = relation.oid AND a.attname = 'workspace_id'
          AND a.atttypid = 'text'::regtype AND a.attnotnull AND NOT a.attisdropped
          AND pg_get_expr(d.adbin, d.adrelid) IN ('croffle.workspace()', 'workspace()');
        IF EXISTS (
            SELECT FROM pg_index i WHERE i.indrelid = relation.oid AND i.indisunique
            AND NOT EXISTS (
                SELECT FROM unnest(i.indkey) WITH ORDINALITY AS key(column_number, position)
                WHERE key.position <= i.indnkeyatts AND key.column_number = workspace
            )
        ) THEN
            RAISE EXCEPTION 'table % has a globally unique key', relation.relname;
        END IF;
        IF EXISTS (
            SELECT FROM pg_constraint f
            WHERE f.conrelid = relation.oid AND f.contype = 'f'
            AND NOT EXISTS (
                SELECT FROM unnest(f.conkey, f.confkey) AS keys(local_column, remote_column)
                JOIN pg_attribute remote ON remote.attrelid = f.confrelid
                    AND remote.attnum = keys.remote_column
                WHERE keys.local_column = workspace AND remote.attname = 'workspace_id'
            )
        ) THEN
            RAISE EXCEPTION 'table % has an unscoped foreign key', relation.relname;
        END IF;
        IF NOT has_table_privilege(runtime, relation.oid, 'SELECT')
            OR NOT has_table_privilege(runtime, relation.oid, 'INSERT')
            OR NOT has_table_privilege(runtime, relation.oid, 'UPDATE')
            OR NOT has_table_privilege(runtime, relation.oid, 'DELETE')
            OR has_table_privilege(runtime, relation.oid, 'TRUNCATE') THEN
            RAISE EXCEPTION 'table % has unsafe runtime privileges', relation.relname;
        END IF;
    END LOOP;
    IF seen = 0 THEN
        RAISE EXCEPTION 'no tables were covered';
    END IF;
    IF EXISTS (
        SELECT FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'croffle'
          AND CASE WHEN c.relkind = 'S'
              THEN has_sequence_privilege(runtime, c.oid, 'UPDATE')
              ELSE false END
    ) THEN
        RAISE EXCEPTION 'runtime may reset shared sequences';
    END IF;
END $$;
"#,
    )
    .execute(&admin)
    .await
    .expect("all current and future croffle relations must enforce isolation");
    admin.close().await;
    database.drop_database().await;
}

#[tokio::test]
async fn every_table_rejects_adversarial_reads_and_writes_even_when_normally_empty() {
    let database = TestDb::migrated().await;
    let admin = database.pool().await;
    let mut transaction = admin.begin().await.expect("throwaway admin transaction");
    // Never disable RLS or its policies. Only unrelated row shape, reference,
    // append-only and singleton rules are relaxed, all transactionally. NULL
    // payloads avoid knowing every feature's fixtures or inventing fake values.
    sqlx::raw_sql(
        r#"
DO $$
DECLARE
    relation record;
    item record;
    tables text;
    context text;
BEGIN
    FOR relation IN
        SELECT c.oid, c.oid::regclass AS name FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'croffle' AND c.relkind IN ('r', 'p')
    LOOP
        EXECUTE format('ALTER TABLE %s DISABLE TRIGGER USER', relation.name);
        FOR item IN SELECT conname FROM pg_constraint
            WHERE conrelid = relation.oid AND contype IN ('c', 'f', 'p', 'u', 'x')
        LOOP
            EXECUTE format('ALTER TABLE %s DROP CONSTRAINT IF EXISTS %I CASCADE', relation.name, item.conname);
        END LOOP;
        FOR item IN SELECT attname, attidentity, attgenerated FROM pg_attribute
            WHERE attrelid = relation.oid AND attnum > 0 AND NOT attisdropped
              AND attname <> 'workspace_id'
        LOOP
            IF item.attidentity <> '' THEN
                EXECUTE format('ALTER TABLE %s ALTER COLUMN %I DROP IDENTITY', relation.name, item.attname);
            END IF;
            IF item.attgenerated = '' THEN
                EXECUTE format('ALTER TABLE %s ALTER COLUMN %I DROP DEFAULT', relation.name, item.attname);
            END IF;
            EXECUTE format('ALTER TABLE %s ALTER COLUMN %I DROP NOT NULL', relation.name, item.attname);
        END LOOP;
    END LOOP;
    SELECT string_agg(format('%I.%I', n.nspname, c.relname), ', ') INTO STRICT tables
    FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = 'croffle' AND c.relkind = 'r';
    EXECUTE 'TRUNCATE TABLE ' || tables;
    FOR relation IN
        SELECT c.oid::regclass AS name FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'croffle' AND c.relkind IN ('r', 'p')
    LOOP
        FOREACH context IN ARRAY ARRAY[
            'primary', 'a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1', 'b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2'
        ] LOOP
            PERFORM set_config('croffle.workspace', context, true);
            EXECUTE format('INSERT INTO %s (workspace_id) VALUES ($1)', relation.name) USING context;
        END LOOP;
    END LOOP;
END $$;
SET LOCAL ROLE croffle_runtime;
DO $$
DECLARE
    relation record;
    context text;
    other text;
    amount bigint;
    seen integer := 0;
    workspaces text[] := ARRAY['primary', 'a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1', 'b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2'];
BEGIN
    IF current_user <> 'croffle_runtime' THEN
        RAISE EXCEPTION 'adversarial statements are not using the runtime role';
    END IF;
    FOR relation IN
        SELECT c.oid::regclass AS name FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'croffle' AND c.relkind IN ('r', 'p')
    LOOP
        seen := seen + 1;
        PERFORM set_config('croffle.workspace', '', true);
        EXECUTE format('SELECT count(*) FROM %s', relation.name) INTO amount;
        IF amount <> 0 THEN RAISE EXCEPTION '% readable without context', relation.name; END IF;
        EXECUTE format('UPDATE %s SET workspace_id = workspace_id', relation.name);
        GET DIAGNOSTICS amount = ROW_COUNT;
        IF amount <> 0 THEN RAISE EXCEPTION '% updated without context', relation.name; END IF;
        EXECUTE format('DELETE FROM %s', relation.name);
        GET DIAGNOSTICS amount = ROW_COUNT;
        IF amount <> 0 THEN RAISE EXCEPTION '% deleted without context', relation.name; END IF;
        BEGIN
            EXECUTE format('INSERT INTO %s (workspace_id) VALUES (DEFAULT)', relation.name);
            RAISE EXCEPTION '% accepted a context-free default insert', relation.name;
        EXCEPTION WHEN insufficient_privilege OR not_null_violation THEN NULL;
        END;
        FOREACH other IN ARRAY workspaces LOOP
            BEGIN
                EXECUTE format('INSERT INTO %s (workspace_id) VALUES ($1)', relation.name) USING other;
                RAISE EXCEPTION '% accepted context-free insert into %', relation.name, other;
            EXCEPTION WHEN insufficient_privilege THEN NULL;
            END;
        END LOOP;
        FOREACH context IN ARRAY workspaces LOOP
            PERFORM set_config('croffle.workspace', context, true);
            EXECUTE format('SELECT count(*) FROM %s', relation.name) INTO amount;
            IF amount <> 1 THEN RAISE EXCEPTION '% exposes % rows to %', relation.name, amount, context; END IF;
            EXECUTE format('SELECT count(*) FROM %s WHERE workspace_id <> $1', relation.name)
                INTO amount USING context;
            IF amount <> 0 THEN RAISE EXCEPTION '% exposes a foreign workspace to %', relation.name, context; END IF;
            EXECUTE format('UPDATE %s SET workspace_id = workspace_id WHERE workspace_id <> $1', relation.name)
                USING context;
            GET DIAGNOSTICS amount = ROW_COUNT;
            IF amount <> 0 THEN RAISE EXCEPTION '% updated a foreign workspace', relation.name; END IF;
            EXECUTE format('DELETE FROM %s WHERE workspace_id <> $1', relation.name) USING context;
            GET DIAGNOSTICS amount = ROW_COUNT;
            IF amount <> 0 THEN RAISE EXCEPTION '% deleted a foreign workspace', relation.name; END IF;
            FOREACH other IN ARRAY workspaces LOOP
                IF other = context THEN CONTINUE; END IF;
                BEGIN
                    EXECUTE format('INSERT INTO %s (workspace_id) VALUES ($1)', relation.name) USING other;
                    RAISE EXCEPTION '% accepted foreign insert by % into %', relation.name, context, other;
                EXCEPTION WHEN insufficient_privilege THEN NULL;
                END;
                BEGIN
                    EXECUTE format('UPDATE %s SET workspace_id = $1', relation.name) USING other;
                    RAISE EXCEPTION '% allowed moving a row from % into %', relation.name, context, other;
                EXCEPTION WHEN insufficient_privilege THEN NULL;
                END;
            END LOOP;
            EXECUTE format('UPDATE %s SET workspace_id = workspace_id', relation.name);
            GET DIAGNOSTICS amount = ROW_COUNT;
            IF amount <> 1 THEN RAISE EXCEPTION '% cannot update its own row', relation.name; END IF;
            EXECUTE format('DELETE FROM %s', relation.name);
            GET DIAGNOSTICS amount = ROW_COUNT;
            IF amount <> 1 THEN RAISE EXCEPTION '% cannot delete its own row', relation.name; END IF;
            EXECUTE format('INSERT INTO %s (workspace_id) VALUES (DEFAULT)', relation.name);
            EXECUTE format('SELECT count(*) FROM %s WHERE workspace_id = $1', relation.name)
                INTO amount USING context;
            IF amount <> 1 THEN RAISE EXCEPTION '% default insert used the wrong context', relation.name; END IF;
        END LOOP;
    END LOOP;
    IF seen = 0 THEN RAISE EXCEPTION 'no tables were exercised'; END IF;
END $$;
"#,
    )
    .execute(&mut *transaction)
    .await
    .expect("each table must isolate real synthetic rows under the non-owner role");
    transaction
        .rollback()
        .await
        .expect("restore all data and DDL");
    admin.close().await;
    database.drop_database().await;
}

#[tokio::test]
async fn real_rows_cannot_cross_foreign_keys_or_invoker_views() {
    let database = TestDb::migrated().await;
    let admin = database.pool().await;
    let runtime = db::runtime(&admin).await.expect("validated runtime pool");
    let alice = runtime.workspace(ALICE);
    let bob = runtime.workspace(BOB);
    for (pool, id, name) in [(&alice, 91001_i64, "Alice"), (&bob, 91002, "Bob")] {
        sqlx::query(
            "INSERT INTO croffle.devices (id, kind, key_hash) OVERRIDING SYSTEM VALUE \
             VALUES ($1, 'device', decode(repeat('aa', 32), 'hex'))",
        )
        .bind(id)
        .execute(pool)
        .await
        .expect("real device; the same credential digest is unique only inside its workspace");
        sqlx::query(
            "INSERT INTO croffle.bots (id, name, created_by) OVERRIDING SYSTEM VALUE \
             VALUES (92001, $1, $2)",
        )
        .bind(name)
        .bind(id)
        .execute(pool)
        .await
        .expect("real bot; the same numeric ID can exist in both workspaces");
        sqlx::query(
            "INSERT INTO croffle.events \
             (cursor, actor_id, kind, bot_id, session_id, approval_id, text) \
             OVERRIDING SYSTEM VALUE VALUES (93001, $1, 'rls_test', 0, 0, 0, $2)",
        )
        .bind(id)
        .bind(name)
        .execute(pool)
        .await
        .expect("real event through the invoker view");
    }
    let violation =
        sqlx::query("INSERT INTO croffle.bots (name, created_by) VALUES ('Foreign', 91002)")
            .execute(&alice)
            .await
            .expect_err("a hidden foreign device cannot satisfy Alice's foreign key");
    assert_sqlstate(&violation, "23503");
    for (pool, name) in [(&alice, "Alice"), (&bob, "Bob")] {
        let names: Vec<String> = sqlx::query_scalar("SELECT name FROM croffle.bots")
            .fetch_all(pool)
            .await
            .expect("invoker bot view");
        assert_eq!(names, [name]);
        let texts: Vec<String> = sqlx::query_scalar("SELECT text FROM croffle.events")
            .fetch_all(pool)
            .await
            .expect("invoker event view");
        assert_eq!(texts, [name]);
        assert_eq!(
            sqlx::query("UPDATE croffle.bots SET name = 'Stolen' WHERE name <> $1")
                .bind(name)
                .execute(pool)
                .await
                .expect("cross-workspace update through view")
                .rows_affected(),
            0,
        );
    }
    let denied = sqlx::query(
        "INSERT INTO croffle.bot_records (workspace_id, name, created_by) VALUES ($1, 'Stolen', 91002)",
    )
    .bind(BOB)
    .execute(&alice)
    .await
    .expect_err("an explicit base-table insert cannot override the current workspace");
    assert_sqlstate(&denied, "42501");
    let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.events")
        .fetch_one(&runtime)
        .await
        .expect("primary view");
    assert_eq!(visible, 0);
    runtime.close().await;
    admin.close().await;
    database.drop_database().await;
}

#[tokio::test]
async fn the_actual_runtime_login_cannot_bypass_its_row_policies() {
    let database = TestDb::migrated().await;
    let admin = database.pool().await;
    let owner_role: String = sqlx::query_scalar("SELECT format('SET ROLE %I', current_user)")
        .fetch_one(&admin)
        .await
        .expect("migration role name, quoted by PostgreSQL");
    let runtime = db::runtime(&admin).await.expect("validated runtime pool");
    let login: (String, String) = sqlx::query_as("SELECT session_user::text, current_user::text")
        .fetch_one(&runtime)
        .await
        .expect("identity of the real authenticated connection");
    assert_eq!(
        login,
        ("croffle_runtime".to_owned(), "croffle_runtime".to_owned()),
    );
    for statement in [
        "ALTER TABLE croffle.devices DISABLE ROW LEVEL SECURITY",
        "ALTER TABLE croffle.devices NO FORCE ROW LEVEL SECURITY",
        "ALTER TABLE croffle.devices DISABLE TRIGGER ALL",
        "DROP POLICY workspace_isolation ON croffle.devices",
        "TRUNCATE TABLE croffle.devices",
        "CREATE TABLE croffle.rls_escape (value text)",
        "SELECT setval(pg_get_serial_sequence('croffle.devices', 'id'), 1)",
        owner_role.as_str(),
    ] {
        let denied = sqlx::query(AssertSqlSafe(statement))
            .execute(&runtime)
            .await
            .expect_err("the runtime login cannot change or bypass database isolation");
        assert_sqlstate(&denied, "42501");
    }
    runtime.close().await;
    admin.close().await;
    database.drop_database().await;
}

#[tokio::test]
async fn runtime_startup_refuses_a_table_with_missing_or_unforced_rls() {
    let database = TestDb::migrated().await;
    let admin = database.pool().await;
    for alteration in [
        "ALTER TABLE croffle.devices DISABLE ROW LEVEL SECURITY",
        "ALTER TABLE croffle.devices NO FORCE ROW LEVEL SECURITY",
    ] {
        sqlx::query(AssertSqlSafe(alteration))
            .execute(&admin)
            .await
            .expect("simulate an unsafe deployment");
        assert!(
            db::runtime(&admin).await.is_err(),
            "startup must fail closed before returning a serving pool",
        );
        sqlx::raw_sql(
            "ALTER TABLE croffle.devices ENABLE ROW LEVEL SECURITY; \
             ALTER TABLE croffle.devices FORCE ROW LEVEL SECURITY",
        )
        .execute(&admin)
        .await
        .expect("restore the table before the next startup scenario");
    }
    admin.close().await;
    database.drop_database().await;
}

#[tokio::test]
async fn commit_rollback_errors_and_dropped_transactions_do_not_leak_context() {
    let database = TestDb::migrated().await;
    let admin = database.pool().await;
    let runtime = db::runtime(&admin).await.expect("validated runtime pool");
    let alice = runtime.workspace(ALICE);
    let bob = runtime.workspace(BOB);
    assert_eq!(alice.member_id(), Some(ALICE));
    assert_eq!(runtime.member_id(), None);
    for (ending, digest, expected) in [("COMMIT; BEGIN", "cc", 1_i64), ("ROLLBACK; BEGIN", "dd", 0)]
    {
        let mut transaction = alice.begin().await.expect("scoped transaction");
        sqlx::query(
            "INSERT INTO croffle.devices (kind, key_hash) \
             VALUES ('device', decode(repeat($1, 32), 'hex'))",
        )
        .bind(digest)
        .execute(&mut *transaction)
        .await
        .expect("write whose outcome follows the real transaction boundary");
        let row = sqlx::query(
            "SELECT current_user AS role, croffle.workspace() AS workspace, pg_backend_pid() AS backend",
        )
        .fetch_one(&mut *transaction)
        .await
        .expect("transaction identity");
        assert_eq!(row.get::<String, _>("role"), "croffle_runtime");
        assert_eq!(row.get::<String, _>("workspace"), ALICE);
        let backend: i32 = row.get("backend");
        // Keep precisely the same physical connection, but replace its real
        // transaction without invoking wrapper setup. A session-level SET
        // would survive this boundary and expose Alice's rows.
        sqlx::raw_sql(AssertSqlSafe(ending))
            .execute(&mut *transaction)
            .await
            .expect("end the scoped transaction and start an unscoped one");
        let row = sqlx::query(
            "SELECT croffle.workspace() AS workspace, pg_backend_pid() AS backend, \
             (SELECT count(*) FROM croffle.users) AS users",
        )
        .fetch_one(&mut *transaction)
        .await
        .expect("context-free probe of the same backend");
        assert_eq!(row.get::<i32, _>("backend"), backend);
        assert_eq!(row.get::<Option<String>, _>("workspace"), None);
        assert_eq!(row.get::<i64, _>("users"), 0);
        transaction.rollback().await.expect("finish unscoped probe");
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM croffle.devices WHERE key_hash = decode(repeat($1, 32), 'hex')",
        )
        .bind(digest)
        .fetch_one(&alice)
        .await
        .expect("committed writes persist and rolled-back writes disappear");
        assert_eq!(count, expected);
    }

    let mut transaction = alice.begin().await.expect("transaction to drop");
    sqlx::query("INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', decode(repeat('bb', 32), 'hex'))")
        .execute(&mut *transaction)
        .await
        .expect("uncommitted write");
    drop(transaction);
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.devices WHERE key_hash = decode(repeat('bb', 32), 'hex')",
    )
    .fetch_one(&alice)
    .await
    .expect("dropped transaction has rolled back");
    assert_eq!(count, 0);
    let mut transaction = alice.begin().await.expect("transaction that fails");
    let failed = sqlx::query("SELECT 1 / 0")
        .execute(&mut *transaction)
        .await
        .expect_err("statement aborts the transaction");
    assert_sqlstate(&failed, "22012");
    transaction
        .rollback()
        .await
        .expect("rollback aborted transaction");
    for pool in [&bob, &runtime, &alice, &bob] {
        let context: String = sqlx::query_scalar("SELECT croffle.workspace()")
            .fetch_one(pool)
            .await
            .expect("each statement receives its own context");
        assert_eq!(context, pool.member_id().unwrap_or("primary"));
    }
    runtime.close().await;
    admin.close().await;
    database.drop_database().await;
}

fn assert_sqlstate(error: &sqlx::Error, expected: &str) {
    assert_eq!(
        error
            .as_database_error()
            .and_then(|error| error.code())
            .as_deref(),
        Some(expected),
    );
}
