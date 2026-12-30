//! Upgrades of existing connections of external AI apps. Migration `0056`
//! withdraws `knowledge:read`, which used to cover published notes only, and
//! `0058` withdraws `questions:ask`, which used to cover one isolated answer
//! only, until the user allows each again; nothing else about a connection
//! changes. `0068` drops the profiles and turns published notes into
//! documents of their bot.

use croffle_engine::db;
use croffle_engine::db::PgPool;

use crate::support::TestDb;

/// The last migration in which `knowledge:read` covers published notes only.
const NOTES_ONLY: i64 = 55;
const LIVE_KNOWLEDGE: i64 = 56;
/// The last migration in which `questions:ask` covers isolated answers only.
const ISOLATED_ASKS: i64 = 57;
const FULL_CHAT: i64 = 58;
/// The last migration with profiles and published notes.
const WITH_SHARING: i64 = 67;
const WITHOUT_SHARING: i64 = 68;
/// The last migration in which a connected app's chat is like any other.
const UNMARKED_CHATS: i64 = 80;
const MARKED_CHATS: i64 = 81;
/// Largest passage in bytes that the embedding model takes whole.
const MAX_PASSAGE: usize = 1200;

const CLIENT: &str = "0123456789abcdef0123456789abcdef";
const RESOURCE: &str = "https://engine.example.com/mcp";
const REDIRECT: &str = "https://app.example.com/callback";

/// Every grant but its scopes in force and what `0058` adds, as JSON text.
const GRANTS: &str = "\
    SELECT (to_jsonb(g) - 'scopes' - 'session_id' - 'chat_epoch')::text \
    FROM croffle.connect_grants g ORDER BY id";
const CODES: &str = "SELECT to_jsonb(c)::text FROM croffle.connect_codes c ORDER BY hash";
const REQUESTS: &str = "SELECT to_jsonb(r)::text FROM croffle.connect_requests r ORDER BY hash";
/// What the user and the apps wrote, and the registered apps.
const DATA: &str = "\
    SELECT to_jsonb(c)::text FROM croffle.connect_clients c \
    UNION ALL SELECT to_jsonb(p)::text FROM croffle.connect_profiles p \
    UNION ALL SELECT to_jsonb(n)::text FROM croffle.connect_notes n \
    UNION ALL SELECT to_jsonb(i)::text FROM croffle.connect_items i \
    ORDER BY 1";
/// Everything around profiles and notes that outlives them.
const KEPT: &str = "\
    SELECT 'bot ' || to_jsonb(b)::text FROM croffle.bots b \
    UNION ALL SELECT 'context ' || to_jsonb(x)::text FROM croffle.bot_contexts x \
    UNION ALL SELECT 'chat ' || to_jsonb(s)::text FROM croffle.sessions s \
    UNION ALL SELECT 'client ' || to_jsonb(c)::text FROM croffle.connect_clients c \
    UNION ALL SELECT 'grant ' || to_jsonb(g)::text FROM croffle.connect_grants g \
    UNION ALL SELECT 'code ' || to_jsonb(o)::text FROM croffle.connect_codes o \
    UNION ALL SELECT 'request ' || to_jsonb(r)::text FROM croffle.connect_requests r \
    UNION ALL SELECT 'item ' || to_jsonb(i)::text FROM croffle.connect_items i \
    ORDER BY 1";
const DOCUMENTS: &str = "SELECT to_jsonb(d)::text FROM croffle.documents d ORDER BY id";

async fn rows(pool: &PgPool, query: &'static str) -> Vec<String> {
    sqlx::query_scalar(query)
        .fetch_all(pool)
        .await
        .expect("read rows")
}

/// The scopes in force of every grant.
async fn in_force(pool: &PgPool) -> Vec<(i64, Vec<String>)> {
    sqlx::query_as("SELECT id, scopes FROM croffle.connect_grants ORDER BY id")
        .fetch_all(pool)
        .await
        .expect("read the scopes in force")
}

fn held(id: i64, scopes: &[&str]) -> (i64, Vec<String>) {
    (id, scopes.iter().map(|&scope| scope.to_owned()).collect())
}

/// A bot and the device that connects apps to it, with the approved client
/// [`CLIENT`].
async fn legacy_owner(pool: &PgPool) -> (i64, i64) {
    let device: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', $1) RETURNING id",
    )
    .bind(vec![9_u8; 32])
    .fetch_one(pool)
    .await
    .expect("insert a device");
    sqlx::query(
        "INSERT INTO croffle.connect_clients (id, name, redirect_uris, approved) \
         VALUES ($1, 'Example app', ARRAY[$2], TRUE)",
    )
    .bind(CLIENT)
    .bind(REDIRECT)
    .execute(pool)
    .await
    .expect("insert a client");
    (legacy_bot(pool, device, "Croffle").await, device)
}

async fn legacy_bot(pool: &PgPool, device: i64, name: &str) -> i64 {
    sqlx::query_scalar("INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id")
        .bind(name)
        .bind(device)
        .fetch_one(pool)
        .await
        .expect("insert a bot")
}

async fn legacy_note(pool: &PgPool, bot: i64, title: &str, body: &str) {
    sqlx::query("INSERT INTO croffle.connect_notes (bot_id, title, body) VALUES ($1, $2, $3)")
        .bind(bot)
        .bind(title)
        .bind(body)
        .execute(pool)
        .await
        .expect("insert a note");
}

/// A profile and a note of `bot`, and a question under `grant` with its
/// answer.
async fn legacy_data(pool: &PgPool, bot: i64, grant: i64) {
    sqlx::query(
        "INSERT INTO croffle.connect_profiles (bot_id, name, description, capabilities) \
         VALUES ($1, 'Croffle', 'Helps out', '{}')",
    )
    .bind(bot)
    .execute(pool)
    .await
    .expect("insert a profile");
    legacy_note(pool, bot, "Release", "Friday").await;
    sqlx::query(
        "WITH question AS ( \
             INSERT INTO croffle.connect_items (grant_id, kind, text, status) \
             VALUES ($1, 'question', 'When?', 'done') RETURNING grant_id, id) \
         INSERT INTO croffle.connect_items (grant_id, kind, text, reply_to, status) \
         SELECT grant_id, 'message', 'Hello', NULL, 'pending' FROM question \
         UNION ALL SELECT grant_id, 'answer', 'Friday', id, 'sent' FROM question",
    )
    .bind(grant)
    .execute(pool)
    .await
    .expect("insert items");
}

/// A grant whose three digests are made of `seed`.
async fn legacy_grant(
    pool: &PgPool,
    (bot, device): (i64, i64),
    seed: u8,
    scopes: &[&str],
    allowed: &[&str],
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO croffle.connect_grants \
         (bot_id, device_id, client_id, client_name, resource, scopes, allowed_scopes, \
          expires_at, access_hash, access_expires_at, refresh_family, refresh_hash) \
         VALUES ($1, $2, $3, 'Example app', $4, $5, $6, now() + interval '90 days', \
                 $7, now() + interval '1 hour', $7, $7) \
         RETURNING id",
    )
    .bind(bot)
    .bind(device)
    .bind(CLIENT)
    .bind(RESOURCE)
    .bind(scopes)
    .bind(allowed)
    .bind(vec![seed; 32])
    .fetch_one(pool)
    .await
    .expect("insert a grant")
}

/// A live code whose digest is made of `seed`, used if it has a `grant`.
async fn legacy_code(
    pool: &PgPool,
    (bot, device): (i64, i64),
    seed: u8,
    scopes: &[&str],
    grant: Option<i64>,
) {
    sqlx::query(
        "INSERT INTO croffle.connect_codes \
         (hash, client_id, redirect_uri, challenge, resource, bot_id, device_id, scopes, \
          grant_id, expires_at) \
         VALUES ($1, $2, $3, $1, $4, $5, $6, $7, $8, now() + interval '5 minutes')",
    )
    .bind(vec![seed; 32])
    .bind(CLIENT)
    .bind(REDIRECT)
    .bind(RESOURCE)
    .bind(bot)
    .bind(device)
    .bind(scopes)
    .bind(grant)
    .execute(pool)
    .await
    .expect("insert a code");
}

/// An undecided request whose digest is made of `seed`.
async fn legacy_request(pool: &PgPool, seed: u8, scopes: &[&str]) {
    sqlx::query(
        "INSERT INTO croffle.connect_requests \
         (hash, client_id, redirect_uri, state, challenge, resource, scopes, expires_at) \
         VALUES ($1, $2, $3, 'state', $1, $4, $5, now() + interval '10 minutes')",
    )
    .bind(vec![seed; 32])
    .bind(CLIENT)
    .bind(REDIRECT)
    .bind(RESOURCE)
    .bind(scopes)
    .execute(pool)
    .await
    .expect("insert a request");
}

/// No approval given for published notes opens the bot's memory: not one in
/// force, not one whose code is still out, and not one still on screen.
/// Connections keep their tokens, other permissions, and data, the user can
/// turn the permission on again, and a used code is still known as used.
#[tokio::test(flavor = "multi_thread")]
async fn approvals_for_published_notes_do_not_open_live_knowledge() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(NOTES_ONLY, pool.raw())
        .await
        .expect("migrate to before live knowledge");
    let owner = legacy_owner(&pool).await;
    let several: &[&str] = &["questions:ask", "knowledge:read", "tasks:read"];
    let knowledge: &[&str] = &["knowledge:read"];
    let other: &[&str] = &["messages:read", "questions:ask"];
    let mixed = legacy_grant(&pool, owner, 1, several, several).await;
    let sole = legacy_grant(&pool, owner, 2, knowledge, knowledge).await;
    // The user had already turned the permission off here.
    let narrowed = legacy_grant(&pool, owner, 3, &["tasks:read"], several).await;
    let unrelated = legacy_grant(&pool, owner, 4, other, other).await;
    legacy_code(&pool, owner, 1, several, Some(mixed)).await;
    legacy_code(&pool, owner, 2, several, None).await;
    legacy_code(&pool, owner, 3, other, None).await;
    legacy_request(&pool, 1, several).await;
    legacy_request(&pool, 2, other).await;
    legacy_data(&pool, owner.0, mixed).await;
    let grants = rows(&pool, GRANTS).await;
    let mut codes = rows(&pool, CODES).await;
    let mut requests = rows(&pool, REQUESTS).await;
    let data = rows(&pool, DATA).await;

    db::migrator()
        .run_to(LIVE_KNOWLEDGE, pool.raw())
        .await
        .expect("open live knowledge");

    assert_eq!(
        in_force(&pool).await,
        [
            held(mixed, &["questions:ask", "tasks:read"]),
            held(sole, &[]),
            held(narrowed, &["tasks:read"]),
            held(unrelated, other),
        ]
    );
    assert_eq!(rows(&pool, GRANTS).await, grants);
    // Only the code and the request that would still grant it are gone.
    codes.remove(1);
    assert_eq!(rows(&pool, CODES).await, codes);
    requests.remove(0);
    assert_eq!(rows(&pool, REQUESTS).await, requests);
    assert_eq!(rows(&pool, DATA).await, data);

    pool.close().await;
    db.drop_database().await;
}

/// No approval given for isolated answers opens a full chat with the bot,
/// while `knowledge:read`, allowed for live knowledge by now, stays in
/// force. Connections keep their tokens, their other permissions, and the
/// questions and answers in the inbox, have no chat yet, and can be allowed
/// to chat again.
#[tokio::test(flavor = "multi_thread")]
async fn approvals_for_isolated_answers_do_not_open_a_full_chat() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(ISOLATED_ASKS, pool.raw())
        .await
        .expect("migrate to before full chat");
    let owner = legacy_owner(&pool).await;
    let several: &[&str] = &["questions:ask", "knowledge:read", "tasks:read"];
    let sole: &[&str] = &["questions:ask"];
    let other: &[&str] = &["messages:read", "knowledge:read"];
    let mixed = legacy_grant(&pool, owner, 1, several, several).await;
    let asker = legacy_grant(&pool, owner, 2, sole, sole).await;
    // `0056` or the user had already narrowed this one.
    let narrowed = legacy_grant(&pool, owner, 3, &["tasks:read"], several).await;
    let unrelated = legacy_grant(&pool, owner, 4, other, other).await;
    legacy_code(&pool, owner, 1, several, Some(mixed)).await;
    legacy_code(&pool, owner, 2, several, None).await;
    legacy_code(&pool, owner, 3, other, None).await;
    legacy_request(&pool, 1, several).await;
    legacy_request(&pool, 2, other).await;
    legacy_data(&pool, owner.0, mixed).await;
    let grants = rows(&pool, GRANTS).await;
    let mut codes = rows(&pool, CODES).await;
    let mut requests = rows(&pool, REQUESTS).await;
    let data = rows(&pool, DATA).await;

    db::migrator()
        .run_to(FULL_CHAT, pool.raw())
        .await
        .expect("open full chat");

    assert_eq!(
        in_force(&pool).await,
        [
            held(mixed, &["knowledge:read", "tasks:read"]),
            held(asker, &[]),
            held(narrowed, &["tasks:read"]),
            held(unrelated, other),
        ]
    );
    // `allowed_scopes` is among what stays.
    assert_eq!(rows(&pool, GRANTS).await, grants);
    // Only the code and the request that would still grant it are gone.
    codes.remove(1);
    assert_eq!(rows(&pool, CODES).await, codes);
    requests.remove(0);
    assert_eq!(rows(&pool, REQUESTS).await, requests);
    assert_eq!(rows(&pool, DATA).await, data);
    let unused: bool = sqlx::query_scalar(
        "SELECT bool_and(session_id IS NULL AND chat_epoch = 0) FROM croffle.connect_grants",
    )
    .fetch_one(&pool)
    .await
    .expect("read the chats");
    assert!(unused, "no connection has a chat yet");

    pool.close().await;
    db.drop_database().await;
}

/// Every published note becomes an ordinary document of its bot, word for
/// word and ready for search, whatever its title and however often it is
/// there. Profiles go; the bots with their names, SOUL and MEMORY, the
/// shared USER, chats with their notes, connections, permissions, and the
/// whole inbox stay.
#[tokio::test(flavor = "multi_thread")]
async fn published_notes_become_documents_and_profiles_go() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(WITH_SHARING, pool.raw())
        .await
        .expect("migrate to before the end of sharing");
    let owner = legacy_owner(&pool).await;
    let bot = owner.0;
    let other = legacy_bot(&pool, owner.1, "Bea").await;
    let several: &[&str] = &["questions:ask", "knowledge:read", "tasks:read"];
    let full = legacy_grant(&pool, owner, 1, several, several).await;
    legacy_grant(&pool, owner, 2, &[], several).await;
    legacy_code(&pool, owner, 1, several, Some(full)).await;
    legacy_code(&pool, owner, 2, several, None).await;
    legacy_request(&pool, 1, several).await;
    sqlx::query(
        "WITH chat AS ( \
             INSERT INTO croffle.sessions (bot_id, is_primary, notes, notes_version) \
             VALUES ($1, false, 'Only for this chat', 1) RETURNING id) \
         UPDATE croffle.connect_grants SET session_id = chat.id FROM chat \
         WHERE connect_grants.id = $2",
    )
    .bind(bot)
    .bind(full)
    .execute(&pool)
    .await
    .expect("give the connection a chat");
    sqlx::query(
        "UPDATE croffle.documents SET content = 'Written before: ' || title, version = 2 \
         WHERE title IN ('SOUL', 'MEMORY', 'USER')",
    )
    .execute(&pool)
    .await
    .expect("write SOUL, MEMORY, and USER");
    legacy_data(&pool, bot, full).await;
    sqlx::query(
        "INSERT INTO croffle.connect_items (grant_id, kind, text, status) \
         VALUES ($1, 'information', 'Friday', 'done'), \
                ($1, 'information', 'Not read yet', 'pending')",
    )
    .bind(full)
    .execute(&pool)
    .await
    .expect("insert information");
    let longest_title = "t".repeat(128);
    // The most bytes a note could have, in the widest characters.
    let widest = "😀".repeat(2048);
    let prose = "  한국어와 English 문장이 섞인 긴 기록입니다. \n\n".repeat(100);
    let notes = [
        (bot, "Release", "Friday"),
        (bot, "MEMORY", "Not the memory"),
        (other, "SOUL", "Not the soul"),
        (other, "Blank", " \n "),
        (other, longest_title.as_str(), widest.as_str()),
        (bot, "Prose", prose.as_str()),
    ];
    for (bot, title, body) in notes {
        legacy_note(&pool, bot, title, body).await;
    }
    let kept = rows(&pool, KEPT).await;
    let documents = rows(&pool, DOCUMENTS).await;

    db::migrator()
        .run_to(WITHOUT_SHARING, pool.raw())
        .await
        .expect("end sharing");

    let gone: bool = sqlx::query_scalar(
        "SELECT to_regclass('croffle.connect_profiles') IS NULL \
            AND to_regclass('croffle.connect_notes') IS NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("look for the tables");
    assert!(gone, "both tables are gone");
    assert_eq!(rows(&pool, KEPT).await, kept);
    let mut after = rows(&pool, DOCUMENTS).await;
    after.truncate(documents.len());
    assert_eq!(after, documents, "earlier documents are untouched");

    let moved: Vec<(i64, i64, String, String, bool)> = sqlx::query_as(
        "SELECT id, bot_id, title, content, \
                status = 'active' AND version = 1 AND summary = '' AND tags = '{}' \
                AND aliases = '{}' AND metadata = '{}' \
         FROM croffle.documents ORDER BY id OFFSET $1",
    )
    .bind(i64::try_from(documents.len()).expect("a small count"))
    .fetch_all(&pool)
    .await
    .expect("read the new documents");
    // The first one comes from `legacy_data`.
    let expected: Vec<_> = std::iter::once((bot, "Release", "Friday"))
        .chain(notes)
        .collect();
    let found: Vec<_> = moved
        .iter()
        .map(|(_, bot, title, content, _)| (*bot, title.as_str(), content.as_str()))
        .collect();
    assert_eq!(found, expected);
    for (id, _, title, content, ordinary) in &moved {
        assert!(ordinary, "{title} is an ordinary document");
        let passages: Vec<(String, bool)> = sqlx::query_as(
            "SELECT content, embedding IS NULL FROM croffle.document_chunks \
             WHERE document_id = $1 ORDER BY position",
        )
        .bind(id)
        .fetch_all(&pool)
        .await
        .expect("read the passages");
        for (passage, queued) in &passages {
            assert!(*queued, "{title} waits for its embeddings");
            assert!(!passage.trim().is_empty() && passage.len() <= MAX_PASSAGE);
        }
        let text: String = passages
            .iter()
            .map(|(passage, _)| passage.as_str())
            .collect();
        assert_eq!(
            text.split_whitespace().collect::<String>(),
            content.split_whitespace().collect::<String>(),
            "the passages of {title} hold all of its text"
        );
    }

    pool.close().await;
    db.drop_database().await;
}

/// The chats of connected apps are marked, also under a title a person gave
/// and, by the title the engine gave, after the connection ended; no other
/// chat is.
#[tokio::test(flavor = "multi_thread")]
async fn chats_of_connected_apps_are_marked() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(UNMARKED_CHATS, pool.raw())
        .await
        .expect("migrate to before the mark");
    let owner = legacy_owner(&pool).await;
    let scopes: &[&str] = &["questions:ask"];
    let grant = legacy_grant(&pool, owner, 1, scopes, scopes).await;
    for title in ["MCP", "MCP · Desk app", "Renamed", "MCP servers", "General"] {
        sqlx::query(
            "INSERT INTO croffle.sessions (bot_id, is_primary, title) VALUES ($1, false, $2)",
        )
        .bind(owner.0)
        .bind(title)
        .execute(&pool)
        .await
        .expect("insert a chat");
    }
    sqlx::query(
        "UPDATE croffle.connect_grants g SET session_id = s.id \
         FROM croffle.sessions s WHERE g.id = $1 AND s.title = 'Renamed'",
    )
    .bind(grant)
    .execute(&pool)
    .await
    .expect("give the connection a chat");

    db::migrator()
        .run_to(MARKED_CHATS, pool.raw())
        .await
        .expect("mark the chats");
    assert_eq!(
        rows(
            &pool,
            "SELECT title FROM croffle.sessions WHERE connected_app ORDER BY id"
        )
        .await,
        ["MCP", "MCP · Desk app", "Renamed"]
    );

    pool.close().await;
    db.drop_database().await;
}

/// The database itself keeps a connection out of another bot's chats and
/// out of the chat of another connection.
#[tokio::test(flavor = "multi_thread")]
async fn a_connection_holds_only_a_chat_of_its_own() {
    let db = TestDb::migrated().await;
    let pool = db.pool().await;
    let owner = legacy_owner(&pool).await;
    let stranger = legacy_bot(&pool, owner.1, "Stranger").await;
    let scopes: &[&str] = &["questions:ask"];
    let first = legacy_grant(&pool, owner, 1, scopes, scopes).await;
    let second = legacy_grant(&pool, owner, 2, scopes, scopes).await;
    let chat = async |bot: i64| -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary) VALUES ($1, false) RETURNING id",
        )
        .bind(bot)
        .fetch_one(&pool)
        .await
        .expect("insert a chat")
    };
    let (own, foreign) = (chat(owner.0).await, chat(stranger).await);
    let hold = async |grant: i64, session: i64| -> Option<String> {
        sqlx::query("UPDATE croffle.connect_grants SET session_id = $2 WHERE id = $1")
            .bind(grant)
            .bind(session)
            .execute(&pool)
            .await
            .err()
            .map(|err| {
                let err = err.into_database_error().expect("a database error");
                err.constraint().unwrap_or_default().to_owned()
            })
    };
    assert_eq!(
        hold(first, foreign).await.as_deref(),
        Some("connect_grants_session")
    );
    assert_eq!(hold(first, own).await, None);
    assert_eq!(
        hold(second, own).await.as_deref(),
        Some("connect_grants_session_id_key")
    );

    pool.close().await;
    db.drop_database().await;
}
