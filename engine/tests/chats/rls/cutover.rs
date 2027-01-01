//! Operator cutover from a real original database and two independently
//! migrated legacy databases. Only the databases created here are removed.

use croffle_engine::accounts;
use croffle_engine::db::{self, PgPool};
use serde_json::{Value, json};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{AssertSqlSafe, PgPool as LegacyPool};

use crate::support::TestDb;

const LEGACY: i64 = 170;
const COLLISION: i64 = 701;
const HIGH_WATER: i64 = 30_000;
const PROFILE: &str = "11111111111111111111111111111111";
const PRESERVED: &[&str] = &[
    "actors",
    "devices",
    "bot_records",
    "session_records",
    "event_records",
    "chat_files",
    "documents",
    "bot_contexts",
    "document_versions",
    "document_sources",
    "ai_accounts",
    "ai_sessions",
    "skill_activations",
    "rpc_uploads",
];

#[derive(Debug, PartialEq)]
struct Snapshot {
    tables: Vec<(String, Value)>,
    versions: Vec<i64>,
    columns: Vec<(String, String)>,
    sequences: Vec<(String, i64, bool)>,
}

async fn table(pool: &LegacyPool, name: &str) -> Value {
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT coalesce(jsonb_agg(to_jsonb(t) ORDER BY to_jsonb(t)::text), '[]'::jsonb) \
         FROM {name} t"
    )))
    .fetch_one(pool)
    .await
    .expect("snapshot fixture table")
}

async fn snapshot(pool: &LegacyPool) -> Snapshot {
    // PostgreSQL quotes the catalog-derived identifiers before they enter SQL.
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT format('%I.%I', n.nspname, c.relname) \
         FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = 'croffle' AND c.relkind = 'r' ORDER BY c.relname",
    )
    .fetch_all(pool)
    .await
    .expect("list fixture tables");
    let mut tables = Vec::new();
    for name in names {
        let rows = table(pool, &name).await;
        tables.push((name, rows));
    }
    let versions =
        sqlx::query_scalar("SELECT version FROM public._sqlx_migrations ORDER BY version")
            .fetch_all(pool)
            .await
            .expect("snapshot migration versions");
    let columns = sqlx::query_as(
        "SELECT table_name, column_name FROM information_schema.columns \
         WHERE table_schema = 'croffle' ORDER BY table_name, ordinal_position",
    )
    .fetch_all(pool)
    .await
    .expect("snapshot legacy schema");
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT format('%I.%I', schemaname, sequencename) FROM pg_sequences \
         WHERE schemaname = 'croffle' ORDER BY sequencename",
    )
    .fetch_all(pool)
    .await
    .expect("list fixture sequences");
    let mut sequences = Vec::new();
    for name in names {
        let (value, called): (i64, bool) = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT last_value, is_called FROM {name}"
        )))
        .fetch_one(pool)
        .await
        .expect("snapshot fixture sequence");
        sequences.push((name, value, called));
    }
    Snapshot {
        tables,
        versions,
        columns,
        sequences,
    }
}

struct Member {
    id: String,
    name: String,
    pool: LegacyPool,
}

struct Fixture {
    original: TestDb,
    pool: LegacyPool,
    primary_id: String,
    members: Vec<Member>,
}

impl Fixture {
    async fn new() -> Self {
        let original = TestDb::create().await;
        let pool = legacy_pool(original.options()).await;
        db::migrator()
            .run_to(LEGACY, &pool)
            .await
            .expect("migrate original to the real legacy schema");
        seed(&pool, "Original", 10_000).await;
        let primary_id: String =
            sqlx::query_scalar("SELECT id FROM croffle.users WHERE is_primary")
                .fetch_one(&pool)
                .await
                .expect("legacy original identity");
        let member = async |username: &str, suspended: bool, high_water: i64| {
            let id: String = sqlx::query_scalar(
                "INSERT INTO croffle.users \
                 (username, name, status, provisioned, suspended, invited_by) \
                 VALUES ($1, $1, 'Keep this profile', true, $2, $3) RETURNING id",
            )
            .bind(username)
            .bind(suspended)
            .bind(&primary_id)
            .fetch_one(&pool)
            .await
            .expect("provision a legacy directory member");
            // The ID comes from PostgreSQL's 32-lowercase-hex default, not
            // from DATABASE_URL or a database discovered in the cluster.
            let name = format!("croffle_user_{id}");
            sqlx::raw_sql(AssertSqlSafe(format!("CREATE DATABASE {name}")))
                .execute(&pool)
                .await
                .expect("create this fixture's legacy member database");
            let source = legacy_pool(original.options().database(&name)).await;
            db::migrator()
                .run_to(LEGACY, &source)
                .await
                .expect("migrate a real independent legacy database");
            seed(&source, username, high_water).await;
            sqlx::raw_sql(AssertSqlSafe(format!(
                "COMMENT ON DATABASE {name} IS 'croffle:{primary_id}:{id}'"
            )))
            .execute(&pool)
            .await
            .expect("bind fixture source to original and member");
            Member {
                id,
                name,
                pool: source,
            }
        };
        let (active, suspended) = tokio::join!(
            member("active_member", false, 20_000),
            member("suspended_member", true, HIGH_WATER),
        );
        Self {
            original,
            pool,
            primary_id,
            members: vec![active, suspended],
        }
    }

    async fn runtime(&self) -> PgPool {
        let admin = db::connect(self.original.options())
            .await
            .expect("open migrated admin pool");
        let runtime = db::runtime(&admin).await.expect("open runtime pool");
        admin.close().await;
        runtime
    }

    async fn marker(&self, index: usize, valid: bool) {
        let member = &self.members[index];
        let marker = if valid {
            format!("croffle:{}:{}", self.primary_id, member.id)
        } else {
            // A well-formed marker for a different installation must not
            // authorize importing an otherwise valid, owned database.
            format!("croffle:{}:{}", "0".repeat(32), member.id)
        };
        sqlx::raw_sql(AssertSqlSafe(format!(
            "COMMENT ON DATABASE {} IS '{marker}'",
            member.name
        )))
        .execute(&self.pool)
        .await
        .expect("change only the generated fixture's marker");
    }

    async fn drop_databases(self) {
        for member in self.members {
            member.pool.close().await;
            sqlx::raw_sql(AssertSqlSafe(format!(
                "DROP DATABASE {} WITH (FORCE)",
                member.name
            )))
            .execute(&self.pool)
            .await
            .expect("drop only a member database created by this fixture");
        }
        self.pool.close().await;
        self.original.drop_database().await;
    }
}

async fn legacy_pool(options: PgConnectOptions) -> LegacyPool {
    PgPoolOptions::new()
        .max_connections(2)
        .connect_with(options)
        .await
        .expect("connect to generated legacy fixture")
}

async fn seed(pool: &LegacyPool, name: &str, high_water: i64) {
    sqlx::query(
        "INSERT INTO croffle.devices (id, kind, key_hash) OVERRIDING SYSTEM VALUE \
         VALUES (701, 'device', $1)",
    )
    .bind(vec![7_u8; 32])
    .execute(pool)
    .await
    .expect("seed colliding paired device and actor");
    sqlx::query(
        "INSERT INTO croffle.bot_records (id, name, created_by) OVERRIDING SYSTEM VALUE \
         VALUES (701, $1, 701)",
    )
    .bind(name)
    .execute(pool)
    .await
    .expect("seed colliding bot and its SOUL and MEMORY");
    sqlx::query(
        "INSERT INTO croffle.session_records (id, bot_id, title) OVERRIDING SYSTEM VALUE \
         VALUES (701, 701, $1)",
    )
    .bind(name)
    .execute(pool)
    .await
    .expect("seed colliding chat");
    sqlx::query(
        "INSERT INTO croffle.event_records \
         (cursor, actor_id, kind, bot_id, session_id, approval_id, text, file_count, \
          hidden_by, origin, reply_to) OVERRIDING SYSTEM VALUE VALUES \
         (701, 701, 'user', 701, 701, 0, $1, 1, 0, 0, 0), \
         (702, 701, 'assistant', 701, 701, 0, 'Taken back', 0, 703, 0, 0), \
         (703, 701, 'chat_rewound', 701, 701, 0, '{}', 0, 0, 0, 0), \
         (704, 701, 'user', 701, 701, 0, 'Reply', 0, 0, 0, 701), \
         (705, 701, 'user', 701, 701, 0, $1, 1, 0, 701, 0)",
    )
    .bind(name)
    .execute(pool)
    .await
    .expect("seed visible, hidden, replied-to and copied events");
    sqlx::query(
        "INSERT INTO croffle.chat_files \
         (id, event_cursor, position, name, type, data) OVERRIDING SYSTEM VALUE \
         VALUES (701, 701, 0, 'notes.txt', 'text', $1)",
    )
    .bind(format!("Private file of {name}\n").into_bytes())
    .execute(pool)
    .await
    .expect("seed file bytes and event FK");
    sqlx::query("UPDATE croffle.documents SET content = $1 WHERE bot_id IS NULL")
        .bind(format!("USER profile for {name}"))
        .execute(pool)
        .await
        .expect("seed USER profile continuity");
    sqlx::query(
        "UPDATE croffle.documents SET content = $1 \
         WHERE id = (SELECT soul_document_id FROM croffle.bot_contexts WHERE bot_id = 701)",
    )
    .bind(format!("SOUL of {name}"))
    .execute(pool)
    .await
    .expect("seed bot identity continuity");
    sqlx::query(
        "INSERT INTO croffle.document_versions (document_id, version, snapshot, actor_id) \
         SELECT soul_document_id, 1, $1, 701 FROM croffle.bot_contexts WHERE bot_id = 701",
    )
    .bind(json!({"content": format!("Earlier SOUL of {name}")}))
    .execute(pool)
    .await
    .expect("seed document history and actor FK");
    sqlx::query(
        "INSERT INTO croffle.document_sources (document_id, event_cursor) \
         SELECT memory_document_id, 701 FROM croffle.bot_contexts WHERE bot_id = 701",
    )
    .execute(pool)
    .await
    .expect("seed document-to-event FK");
    sqlx::query(
        "INSERT INTO croffle.ai_accounts \
         (id, provider, label, dir, status, account_label, last_check) OVERRIDING SYSTEM VALUE \
         VALUES (701, 'codex', 'Existing login', $1, 'signed_in', 'Example account', now())",
    )
    .bind(PROFILE)
    .execute(pool)
    .await
    .expect("seed unchanged on-volume AI profile identifier");
    sqlx::query(
        "INSERT INTO croffle.ai_sessions (session_id, account_id, remote, context) \
         VALUES (701, 701, '12345678-1234-1234-1234-123456789abc', ARRAY[2, 1, 3, 1, 1, 1])",
    )
    .execute(pool)
    .await
    .expect("seed resumable provider session and profile revision stamp");
    for (table, column) in [
        ("devices", "id"),
        ("bot_records", "id"),
        ("session_records", "id"),
        ("event_records", "cursor"),
        ("chat_files", "id"),
        ("ai_accounts", "id"),
    ] {
        sqlx::query("SELECT setval(pg_get_serial_sequence($1, $2)::regclass, $3, true)")
            .bind(format!("croffle.{table}"))
            .bind(column)
            .bind(high_water)
            .execute(pool)
            .await
            .expect("seed allocated sequence high-water beyond surviving rows");
    }
    for sequence in [
        "croffle.session_leases",
        "croffle.idle_claims",
        "croffle.bot_share_revisions",
    ] {
        sqlx::query("SELECT setval($1::regclass, $2, true)")
            .bind(sequence)
            .bind(high_water + 7)
            .execute(pool)
            .await
            .expect("seed standalone allocator gaps without matching table rows");
    }
}

async fn assert_preserved(runtime: &PgPool, source: &Snapshot) {
    for name in PRESERVED {
        let qualified = format!("croffle.{name}");
        let rows = source
            .tables
            .iter()
            .find(|(name, _)| name == &qualified)
            .map(|(_, rows)| {
                rows.as_array()
                    .expect("snapshot is a JSON array")
                    .as_slice()
            })
            .unwrap_or_else(|| {
                assert_eq!(
                    *name, "rpc_uploads",
                    "preserved table exists in legacy snapshot"
                );
                &[]
            });
        let count: i64 =
            sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {qualified}")))
                .fetch_one(runtime)
                .await
                .expect("read only this runtime workspace");
        assert_eq!(count, rows.len() as i64, "workspace row count: {name}");
        for row in rows {
            let matches: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT count(*) FROM {qualified} t WHERE to_jsonb(t) @> $1"
            )))
            .bind(row)
            .fetch_one(runtime)
            .await
            .expect("read preserved legacy columns");
            assert_eq!(matches, 1, "legacy row survived exactly once: {name}");
        }
    }
    let cursors: Vec<i64> = sqlx::query_scalar("SELECT cursor FROM croffle.events ORDER BY cursor")
        .fetch_all(runtime)
        .await
        .expect("replay visible event view");
    assert_eq!(cursors, [701, 703, 704, 705]);
    let joined: Vec<(String, String, Vec<u8>)> = sqlx::query_as(
        "SELECT b.name, e.text, f.data FROM croffle.bots b \
         JOIN croffle.sessions s ON s.bot_id = b.id \
         JOIN croffle.events e ON e.session_id = s.id \
         JOIN croffle.chat_files f ON f.event_cursor = e.cursor WHERE e.cursor = 701",
    )
    .fetch_all(runtime)
    .await
    .expect("join imported FKs through security-invoker views");
    assert_eq!(joined.len(), 1);
    assert_eq!(joined[0].0, joined[0].1);
    assert_eq!(
        joined[0].2,
        format!("Private file of {}\n", joined[0].0).as_bytes()
    );
}

async fn allocate_after_import(runtime: &PgPool) {
    let device: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', $1) RETURNING id",
    )
    .bind(vec![8_u8; 32])
    .fetch_one(runtime)
    .await
    .expect("allocate a device after import");
    let bot: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ('New bot', $1) RETURNING id",
    )
    .bind(device)
    .fetch_one(runtime)
    .await
    .expect("allocate a bot and document context after import");
    let chat: i64 =
        sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id")
            .bind(bot)
            .fetch_one(runtime)
            .await
            .expect("allocate a chat after import");
    let cursor: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.events \
         (actor_id, kind, bot_id, session_id, approval_id, text, file_count) \
         VALUES ($1, 'user', $2, $3, 0, 'After import', 1) RETURNING cursor",
    )
    .bind(device)
    .bind(bot)
    .bind(chat)
    .fetch_one(runtime)
    .await
    .expect("append a new event after import");
    let file: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.chat_files (event_cursor, position, name, type, data) \
         VALUES ($1, 0, 'new.txt', 'text', $2) RETURNING id",
    )
    .bind(cursor)
    .bind(b"New private file".as_slice())
    .fetch_one(runtime)
    .await
    .expect("attach a new file after import");
    let account: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.ai_accounts (provider, label, dir) \
         VALUES ('codex', 'New login', '22222222222222222222222222222222') RETURNING id",
    )
    .fetch_one(runtime)
    .await
    .expect("allocate an AI account after import");
    for (kind, id) in [
        ("device", device),
        ("bot", bot),
        ("chat", chat),
        ("event", cursor),
        ("file", file),
        ("AI account", account),
    ] {
        assert!(
            id > HIGH_WATER,
            "{kind} must not reuse IDs allocated by any legacy database"
        );
    }
    for sequence in [
        "croffle.session_leases",
        "croffle.idle_claims",
        "croffle.bot_share_revisions",
    ] {
        let next: i64 = sqlx::query_scalar("SELECT nextval($1::regclass)")
            .bind(sequence)
            .fetch_one(runtime)
            .await
            .expect("allocate a standalone lease, review claim or share revision");
        assert!(
            next > HIGH_WATER + 7,
            "{sequence} must preserve legacy allocations even without surviving rows"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn operator_dry_run_import_and_offline_rerun_preserve_colliding_legacy_workspaces() {
    let fixture = Fixture::new().await;
    // Mix an old source with one that already has the parallel feature
    // migrations. The importer must preserve both shapes without modifying
    // either source or losing receipts and selected-skill activations.
    let modern = &fixture.members[0].pool;
    db::migrator()
        .run_to(189, modern)
        .await
        .expect("upgrade one source through every pre-RLS feature migration");
    let mut modern_tx = modern.begin().await.expect("begin newer source fixture");
    sqlx::raw_sql(
        "SET LOCAL croffle.skill_scope_aware = 'on'; \
         INSERT INTO croffle.bot_records (id, name, created_by) OVERRIDING SYSTEM VALUE \
             VALUES (702, 'Chosen recipient', 701); \
         INSERT INTO croffle.documents \
             (id, bot_id, title, summary, content, metadata, skill_bot_ids) \
             OVERRIDING SYSTEM VALUE \
             VALUES (701, 701, 'Chosen procedure', 'When asked', '1. Test', \
                     '{\"kind\":\"skill\"}', ARRAY[702]); \
         INSERT INTO croffle.skill_activations \
             (bot_id, document_id, version, approved_by) VALUES (701, 701, 1, 701); \
         INSERT INTO croffle.rpc_uploads (device_id, token, fingerprint, upload_id) \
             VALUES (701, decode(repeat('11', 16), 'hex'), \
                     decode(repeat('22', 32), 'hex'), repeat('f', 32));",
    )
    .execute(&mut *modern_tx)
    .await
    .expect("seed chosen skill and RPC retry receipt in the newer source");
    modern_tx
        .commit()
        .await
        .expect("commit newer source fixture");
    let before = snapshot(&fixture.pool).await;
    let mut sources = Vec::new();
    for member in &fixture.members {
        sources.push(snapshot(&member.pool).await);
    }

    db::importer::run(fixture.original.options(), true)
        .await
        .expect("dry-run validates a real pre-RLS installation");
    assert_eq!(
        snapshot(&fixture.pool).await,
        before,
        "dry-run rolls back schema, rows and sequences"
    );
    for (member, source) in fixture.members.iter().zip(&sources) {
        assert_eq!(
            snapshot(&member.pool).await,
            *source,
            "dry-run never upgrades or writes a source"
        );
    }

    db::importer::run(fixture.original.options(), false)
        .await
        .expect("import active and suspended members atomically");
    let runtime = fixture.runtime().await;
    accounts::check_primary(&runtime)
        .await
        .expect("startup allowed only after every member is imported");
    assert_preserved(&runtime, &before).await;
    let directory: Vec<(String, bool, bool, String)> = sqlx::query_as(
        "SELECT username, suspended, workspace_imported, status \
         FROM croffle.users WHERE NOT is_primary ORDER BY username",
    )
    .fetch_all(&runtime)
    .await
    .expect("original runtime sees the authoritative directory");
    assert_eq!(
        directory,
        [
            (
                "active_member".into(),
                false,
                true,
                "Keep this profile".into()
            ),
            (
                "suspended_member".into(),
                true,
                true,
                "Keep this profile".into()
            ),
        ]
    );
    for (member, source) in fixture.members.iter().zip(&sources) {
        let workspace = runtime.workspace(&member.id);
        assert_preserved(&workspace, source).await;
        if member.id == fixture.members[0].id {
            let audience: (bool, bool) = sqlx::query_as(
                "SELECT COALESCE(croffle.document_reachable(d, 702), false), \
                        COALESCE(croffle.document_reachable(d, 703), false) \
                 FROM croffle.documents d WHERE d.id = 701",
            )
            .fetch_one(&workspace)
            .await
            .expect("selected skill remains usable after composite-type migration");
            assert_eq!(audience, (true, false));
        }
        let users: Vec<(String, String)> =
            sqlx::query_as("SELECT id, username FROM croffle.users ORDER BY id")
                .fetch_all(&workspace)
                .await
                .expect("member runtime sees only its unused legacy directory copy");
        let expected: Vec<(String, String)> =
            sqlx::query_as("SELECT id, username FROM croffle.users ORDER BY id")
                .fetch_all(&member.pool)
                .await
                .expect("read original source directory copy");
        assert_eq!(users, expected);
        assert!(
            users
                .iter()
                .all(|(id, _)| id != &fixture.primary_id && id != &member.id)
        );
        assert_eq!(
            snapshot(&member.pool).await,
            *source,
            "source data, schema and sequences stay untouched"
        );
        let updated =
            sqlx::query("UPDATE croffle.bots SET name = 'Edited after import' WHERE id = $1")
                .bind(COLLISION)
                .execute(&workspace)
                .await
                .expect("member edits imported bot");
        assert_eq!(updated.rows_affected(), 1);
        // A completed import no longer depends on a reachable old database.
        sqlx::raw_sql(AssertSqlSafe(format!(
            "ALTER DATABASE {} ALLOW_CONNECTIONS false",
            member.name
        )))
        .execute(&fixture.pool)
        .await
        .expect("make only this fixture's already-imported source unavailable");
    }
    allocate_after_import(&runtime).await;
    let after = snapshot(&fixture.pool).await;
    for dry_run in [true, false] {
        db::importer::run(fixture.original.options(), dry_run)
            .await
            .expect("offline rerun skips completed imports without overwriting newer data");
        assert_eq!(
            snapshot(&fixture.pool).await,
            after,
            "rerun changes no rows or sequence state"
        );
    }
    runtime.close().await;
    fixture.drop_databases().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_source_marker_aborts_without_cutover_and_pending_members_block_startup() {
    let fixture = Fixture::new().await;
    fixture.marker(1, false).await;
    let before = snapshot(&fixture.pool).await;
    for dry_run in [true, false] {
        assert!(
            db::importer::run(fixture.original.options(), dry_run)
                .await
                .is_err()
        );
        assert_eq!(
            snapshot(&fixture.pool).await,
            before,
            "a rejected source cannot partially upgrade or import the original"
        );
    }
    // Also cover an operator who applied 0190 before running the importer:
    // even a suspended account's unimported data must prevent serving.
    let admin = db::connect(fixture.original.options())
        .await
        .expect("admin pool");
    db::migrate(&admin)
        .await
        .expect("apply RLS migrations separately");
    let failure = db::runtime(&admin)
        .await
        .expect_err("runtime creation refuses any unimported member");
    assert_eq!(failure.kind(), "workspace_import_required");
    let pending: Vec<bool> = sqlx::query_scalar(
        "SELECT workspace_imported FROM croffle.users WHERE NOT is_primary ORDER BY id",
    )
    .fetch_all(&admin)
    .await
    .expect("inspect pending directory members through the admin's primary scope");
    assert_eq!(pending, [false, false]);
    let pending_state = snapshot(&fixture.pool).await;
    assert!(
        db::importer::run(fixture.original.options(), false)
            .await
            .is_err()
    );
    assert_eq!(snapshot(&fixture.pool).await, pending_state);
    fixture.marker(1, true).await;
    sqlx::raw_sql(AssertSqlSafe(format!(
        "ALTER DATABASE {} ALLOW_CONNECTIONS false",
        fixture.members[1].name
    )))
    .execute(&fixture.pool)
    .await
    .expect("make only an unimported fixture source unavailable");
    assert!(
        db::importer::run(fixture.original.options(), false)
            .await
            .is_err()
    );
    assert_eq!(
        snapshot(&fixture.pool).await,
        pending_state,
        "an unavailable suspended member still prevents the entire cutover"
    );
    sqlx::raw_sql(AssertSqlSafe(format!(
        "ALTER DATABASE {} ALLOW_CONNECTIONS true",
        fixture.members[1].name
    )))
    .execute(&fixture.pool)
    .await
    .expect("restore the generated source's connection permission");
    db::importer::run(fixture.original.options(), true)
        .await
        .expect("dry-run also supports an installation already migrated to RLS");
    assert_eq!(
        snapshot(&fixture.pool).await,
        pending_state,
        "dry-run must not publish pending workspaces"
    );
    // Legacy sources cannot contain coding workers. An existing destination
    // worker must still block the import, not get mixed into the old data.
    let workspace = admin.workspace(&fixture.members[0].id);
    sqlx::query(
        "INSERT INTO croffle.acp_sessions
         (id, bot_id, chat_id, turn, device_id, node_id, worker_key, title, folder, task, manual, state)
         OVERRIDING SYSTEM VALUE VALUES (701,701,701,701,701,701,'fixture','Check','shop','Check',true,'starting')",
    )
    .execute(&workspace)
    .await
    .expect("seed a destination-only table");
    let failure = db::importer::run(fixture.original.options(), true)
        .await
        .expect_err("do not overwrite a nonempty workspace");
    assert_eq!(failure.kind(), "import_destination_not_empty");
    sqlx::query("DELETE FROM croffle.acp_sessions WHERE id=701")
        .execute(&workspace)
        .await
        .expect("remove the fixture worker");
    // A corrupt reference in a later member must roll back all destination
    // rows, not merely leave workspace_imported=false beside partial data.
    // NOT VALID lets this fixture model a restored, inconsistent old backup
    // without requiring a superuser or disabling PostgreSQL's system triggers.
    let damaged = &fixture.members[1].pool;
    sqlx::raw_sql(
        "ALTER TABLE croffle.chat_files DROP CONSTRAINT chat_files_event_cursor_fkey; \
         UPDATE croffle.chat_files SET event_cursor = 999999 WHERE id = 701; \
         ALTER TABLE croffle.chat_files ADD CONSTRAINT chat_files_event_cursor_fkey \
         FOREIGN KEY (event_cursor) REFERENCES croffle.event_records (cursor) NOT VALID",
    )
    .execute(damaged)
    .await
    .expect("damage only a generated source fixture's event reference");
    let damaged_state = snapshot(damaged).await;
    assert!(
        db::importer::run(fixture.original.options(), false)
            .await
            .is_err()
    );
    assert_eq!(
        snapshot(&fixture.pool).await,
        pending_state,
        "a source FK failure must roll back every workspace and import flag"
    );
    assert_eq!(
        snapshot(damaged).await,
        damaged_state,
        "failure must not repair or upgrade a legacy source in place"
    );
    let failure = db::runtime(&admin)
        .await
        .expect_err("failed import still refuses runtime startup");
    assert_eq!(failure.kind(), "workspace_import_required");
    sqlx::raw_sql(
        "UPDATE croffle.chat_files SET event_cursor = 701 WHERE id = 701; \
         ALTER TABLE croffle.chat_files VALIDATE CONSTRAINT chat_files_event_cursor_fkey",
    )
    .execute(damaged)
    .await
    .expect("repair the generated legacy source");
    db::importer::run(fixture.original.options(), false)
        .await
        .expect("repairing the source permits a retry without manual cleanup");
    let runtime = db::runtime(&admin)
        .await
        .expect("runtime pool after recovery");
    accounts::check_primary(&runtime)
        .await
        .expect("startup allowed after recovery");
    runtime.close().await;
    admin.close().await;
    fixture.drop_databases().await;
}
