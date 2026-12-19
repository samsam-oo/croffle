//! The single settings table: the telemetry answer surviving the upgrade
//! that replaced `croffle.telemetry`, the fixed key registry, value
//! validation, writer checks, one `settings_changed` event per write, and
//! the device-less seed of the default AI provider.

use croffle_engine::Fault;
use croffle_engine::db;
use croffle_engine::events::Events;
use croffle_engine::settings::{self, EVENT_KIND, bot_key};
use croffle_proto::v1;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::support::TestDb;

/// Last migration before the settings table.
const BEFORE_SETTINGS: i64 = 9;
/// Fixed answer time, so the upgrade check compares exact values.
const ANSWERED_AT: &str = "2026-01-02 03:04:05+00";
/// Shaped like a provider API key, which must never be stored. Built at run
/// time so the repository's leak scan stays clean.
fn fake_key() -> String {
    format!("sk-{}-{}", "proj", "Ab1".repeat(14))
}

async fn migrated() -> (TestDb, PgPool) {
    let test_db = TestDb::create().await;
    let pool = test_db.pool().await;
    db::migrate(&pool).await.expect("apply migrations");
    (test_db, pool)
}

async fn teardown(test_db: TestDb, pool: PgPool) {
    pool.close().await;
    test_db.drop_database().await;
}

/// A device row of `kind` with a key hash derived from `n`.
async fn device(pool: &PgPool, kind: &str, n: u8) -> i64 {
    sqlx::query_scalar("INSERT INTO croffle.devices (kind, key_hash) VALUES ($1, $2) RETURNING id")
        .bind(kind)
        .bind(vec![n; 32])
        .fetch_one(pool)
        .await
        .expect("insert device")
}

async fn bot(pool: &PgPool, device: i64) -> i64 {
    sqlx::query_scalar("INSERT INTO croffle.bots (name, created_by) VALUES ('b', $1) RETURNING id")
        .bind(device)
        .fetch_one(pool)
        .await
        .expect("insert bot")
}

/// [`settings::put`] in its own transaction, committed only on success.
async fn put(
    pool: &PgPool,
    device: i64,
    key: &str,
    value: Value,
    first: bool,
) -> Result<bool, Fault> {
    let mut tx = pool.begin().await.expect("begin");
    let written = settings::put(&mut tx, device, key, &value, first).await;
    if written.is_ok() {
        tx.commit().await.expect("commit");
    } else {
        tx.rollback().await.expect("rollback");
    }
    written
}

async fn events(pool: &PgPool) -> Vec<v1::Event> {
    Events::new(pool.clone())
        .page(0)
        .await
        .expect("read events")
}

fn changed(actor: i64, bot: i64, key: &str) -> (i64, String, i64, i64, String) {
    (actor, EVENT_KIND.to_owned(), bot, 0, key.to_owned())
}

fn summary(events: &[v1::Event]) -> Vec<(i64, String, i64, i64, String)> {
    events
        .iter()
        .map(|event| {
            (
                event.actor_id,
                event.kind.clone(),
                event.bot_id,
                event.session_id,
                event.text.clone(),
            )
        })
        .collect()
}

async fn rows(pool: &PgPool) -> Vec<(String, Value, Option<i64>)> {
    sqlx::query_as("SELECT key, value, updated_by FROM croffle.settings ORDER BY key")
        .fetch_all(pool)
        .await
        .expect("read settings")
}

async fn has_telemetry_table(pool: &PgPool) -> bool {
    sqlx::query_scalar("SELECT to_regclass('croffle.telemetry') IS NOT NULL")
        .fetch_one(pool)
        .await
        .expect("look up croffle.telemetry")
}

#[tokio::test]
async fn an_answered_telemetry_question_survives_the_upgrade() {
    let test_db = TestDb::create().await;
    let pool = test_db.pool().await;
    db::migrator()
        .run_to(BEFORE_SETTINGS, &pool)
        .await
        .expect("migrate to the release before settings");
    let first = device(&pool, "device", 1).await;
    let answered_by = device(&pool, "device", 2).await;
    assert_ne!(first, answered_by);
    // Off, the non-default answer, so a lost row cannot pass as the default.
    sqlx::query(
        "INSERT INTO croffle.telemetry (enabled, answered_by, answered_at) \
         VALUES (false, $1, $2::timestamptz)",
    )
    .bind(answered_by)
    .bind(ANSWERED_AT)
    .execute(&pool)
    .await
    .expect("store the old answer");

    db::migrate(&pool).await.expect("upgrade");

    assert!(!has_telemetry_table(&pool).await, "the old table is gone");
    let preserved: (Value, Option<i64>, bool) = sqlx::query_as(
        "SELECT value, updated_by, updated_at = $1::timestamptz \
         FROM croffle.settings WHERE key = 'telemetry'",
    )
    .bind(ANSWERED_AT)
    .fetch_one(&pool)
    .await
    .expect("the answer moved to settings");
    assert_eq!(preserved, (json!(false), Some(answered_by), true));
    assert_eq!(rows(&pool).await.len(), 1, "nothing else was written");
    assert_eq!(
        settings::get(&pool, "telemetry").await,
        Ok(Some(json!(false)))
    );
    assert!(
        events(&pool).await.is_empty(),
        "the upgrade is not a change"
    );

    teardown(test_db, pool).await;
}

#[tokio::test]
async fn an_unanswered_telemetry_question_stays_unanswered_after_the_upgrade() {
    let test_db = TestDb::create().await;
    let pool = test_db.pool().await;
    db::migrator()
        .run_to(BEFORE_SETTINGS, &pool)
        .await
        .expect("migrate to the release before settings");

    db::migrate(&pool).await.expect("upgrade");

    assert!(!has_telemetry_table(&pool).await);
    assert!(rows(&pool).await.is_empty());
    assert_eq!(settings::get(&pool, "telemetry").await, Ok(None));

    teardown(test_db, pool).await;
}

#[tokio::test]
async fn every_write_is_attributed_and_announced() {
    let (test_db, pool) = migrated().await;
    let first = device(&pool, "device", 1).await;
    let second = device(&pool, "device", 2).await;

    assert_eq!(
        put(&pool, first, "telemetry", json!(true), true).await,
        Ok(true)
    );
    // A stale first answer neither overwrites nor announces anything.
    assert_eq!(
        put(&pool, second, "telemetry", json!(false), true).await,
        Ok(false)
    );
    assert_eq!(
        settings::get(&pool, "telemetry").await,
        Ok(Some(json!(true)))
    );
    // A deliberate change always writes, even when the value is the same.
    assert_eq!(
        put(&pool, second, "telemetry", json!(true), false).await,
        Ok(true)
    );
    assert_eq!(
        put(&pool, second, "ai.default", json!("claude"), false).await,
        Ok(true)
    );

    let bot = bot(&pool, first).await;
    let key = bot_key(bot);
    let choice = json!({"provider": "codex", "model": "", "accounts": [7, 3]});
    assert_eq!(
        put(&pool, first, &key, choice.clone(), false).await,
        Ok(true)
    );

    assert_eq!(
        summary(&events(&pool).await),
        [
            changed(first, 0, "telemetry"),
            changed(second, 0, "telemetry"),
            changed(second, 0, "ai.default"),
            changed(first, bot, &key),
        ]
    );
    assert_eq!(
        rows(&pool).await,
        [
            ("ai.default".to_owned(), json!("claude"), Some(second)),
            (key.clone(), choice.clone(), Some(first)),
            ("telemetry".to_owned(), json!(true), Some(second)),
        ]
    );
    let mut tx = pool.begin().await.expect("begin");
    assert_eq!(settings::read_in(&mut tx, &key).await, Ok(Some(choice)));
    assert_eq!(settings::read_in(&mut tx, "channels").await, Ok(None));
    tx.rollback().await.expect("rollback");

    teardown(test_db, pool).await;
}

#[tokio::test]
async fn unknown_keys_and_invalid_values_are_refused_without_a_trace() {
    let (test_db, pool) = migrated().await;
    let device = device(&pool, "device", 1).await;
    let bot = bot(&pool, device).await;
    let key = bot_key(bot);
    let missing = bot_key(bot + 1);
    let fake_key = fake_key();

    let refused = [
        ("unknown", json!(true)),
        ("Telemetry", json!(true)),
        (
            "bot.0.ai",
            json!({"provider": "echo", "model": "", "accounts": []}),
        ),
        ("telemetry", json!("yes")),
        ("telemetry", json!(null)),
        ("ai.default", json!("gemini")),
        (
            missing.as_str(),
            json!({"provider": "echo", "model": "", "accounts": []}),
        ),
        (
            key.as_str(),
            json!({"provider": "echo", "model": "", "accounts": [1]}),
        ),
        (
            key.as_str(),
            json!({"provider": "codex", "model": "", "accounts": [], "token": "x"}),
        ),
        (
            key.as_str(),
            json!({"provider": "codex", "model": fake_key, "accounts": []}),
        ),
        (
            "channels",
            json!({"sponsor": device, "slack": fake_key, "discord": null, "telegram": null}),
        ),
        (
            "channels",
            json!({"sponsor": device, "slack": null, "discord": null}),
        ),
    ];
    for (key, value) in refused {
        assert_eq!(
            put(&pool, device, key, value.clone(), false).await,
            Err(Fault::Invalid),
            "{key} = {value}"
        );
    }
    for key in ["unknown", "bot.01.ai", ""] {
        assert_eq!(
            settings::get(&pool, key).await,
            Err(Fault::Invalid),
            "{key:?}"
        );
        let mut tx = pool.begin().await.expect("begin");
        assert_eq!(settings::read_in(&mut tx, key).await, Err(Fault::Invalid));
        tx.rollback().await.expect("rollback");
    }
    assert!(rows(&pool).await.is_empty(), "nothing stored");
    assert!(events(&pool).await.is_empty(), "nothing announced");

    teardown(test_db, pool).await;
}

#[tokio::test]
async fn only_active_devices_write_and_only_the_sponsor_links_rooms() {
    let (test_db, pool) = migrated().await;
    let sponsor = device(&pool, "device", 1).await;
    let other = device(&pool, "device", 2).await;
    let node = device(&pool, "node", 3).await;
    let revoked = device(&pool, "device", 4).await;
    sqlx::query("UPDATE croffle.devices SET revoked_at = now() WHERE id = $1")
        .bind(revoked)
        .execute(&pool)
        .await
        .expect("revoke");

    let answer = || json!(true);
    assert_eq!(
        put(&pool, revoked, "telemetry", answer(), false).await,
        Err(Fault::Unauthorized)
    );
    assert_eq!(
        put(&pool, node + 100, "telemetry", answer(), false).await,
        Err(Fault::Unauthorized)
    );
    assert_eq!(
        put(&pool, node, "telemetry", answer(), false).await,
        Err(Fault::Forbidden)
    );

    let rooms = json!({"sponsor": sponsor, "slack": "C0123", "discord": null, "telegram": null});
    assert_eq!(
        put(&pool, other, "channels", rooms.clone(), false).await,
        Err(Fault::Forbidden)
    );
    assert!(rows(&pool).await.is_empty());
    assert!(events(&pool).await.is_empty());

    assert_eq!(
        put(&pool, sponsor, "channels", rooms.clone(), false).await,
        Ok(true)
    );
    assert_eq!(settings::get(&pool, "channels").await, Ok(Some(rooms)));
    assert_eq!(
        summary(&events(&pool).await),
        [changed(sponsor, 0, "channels")]
    );

    teardown(test_db, pool).await;
}

#[tokio::test]
async fn the_default_provider_is_seeded_once_without_a_device_or_event() {
    let (test_db, pool) = migrated().await;

    assert_eq!(
        settings::seed_ai(&pool, "openai").await,
        Err(Fault::Invalid)
    );
    assert!(rows(&pool).await.is_empty());

    settings::seed_ai(&pool, "echo").await.expect("seed");
    settings::seed_ai(&pool, "codex")
        .await
        .expect("seeding again keeps the first value");
    assert_eq!(
        rows(&pool).await,
        [("ai.default".to_owned(), json!("echo"), None)]
    );
    assert!(
        events(&pool).await.is_empty(),
        "bootstrapping is not a change"
    );

    // A device's choice wins over a later startup's environment default.
    let device = device(&pool, "device", 1).await;
    assert_eq!(
        put(&pool, device, "ai.default", json!("claude"), false).await,
        Ok(true)
    );
    settings::seed_ai(&pool, "codex")
        .await
        .expect("seed after a choice");
    assert_eq!(
        settings::get(&pool, "ai.default").await,
        Ok(Some(json!("claude")))
    );

    teardown(test_db, pool).await;
}
