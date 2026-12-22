//! The single settings table: the telemetry answer surviving the upgrade
//! that replaced `croffle.telemetry`, the fixed key registry, value
//! validation, writer checks, one `settings_changed` event per write, the
//! device-less seed of the default AI provider, the upgrade that turns
//! the removed `echo` provider into no provider, the upgrade that turns
//! one provider's account order into ordered account and model steps, and
//! the upgrade that turns a stored empty order into the one unbound Auto
//! step, since a bot always has at least one step, and each bot's
//! approvals over `GET`/`POST /api/ai/approvals`: the engine's fallback
//! mode until a bot stores its own, strict writes, and a damaged stored
//! value failing closed.

use croffle_engine::Fault;
use croffle_engine::ai::data;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::config::ApprovalMode;
use croffle_engine::db;
use croffle_engine::events::Events;
use croffle_engine::settings::{self, Approvals, EVENT_KIND, approvals_key, bot_key};
use croffle_proto::v1;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::support::{self, Harness, RawResponse, TestDb};

const JSON: &str = "Content-Type: application/json";
const APPROVALS: &str = "/api/ai/approvals";
/// The seven kinds of action a bot's approvals decide, as the API names
/// them.
const KINDS: [&str; 7] = [
    "commands",
    "computer",
    "channels",
    "soul",
    "skills",
    "schedules",
    "bots",
];

/// Last migration before the settings table.
const BEFORE_SETTINGS: i64 = 9;
/// Last migration while `echo` was a provider.
const BEFORE_NO_ECHO: i64 = 12;
/// Last migration before ordered model steps.
const BEFORE_STEPS: i64 = 17;
/// Last migration while a stored order could be empty.
const BEFORE_AUTO: i64 = 18;
/// Fixed answer time, so the upgrade check compares exact values.
const ANSWERED_AT: &str = "2026-01-02 03:04:05+00";
/// Shaped like a provider API key, which must never be stored. Built at run
/// time so the repository's leak scan stays clean.
fn fake_key() -> String {
    format!("sk-{}-{}", "proj", "Ab1".repeat(14))
}

/// One step of a stored `bot.<id>.ai` order.
fn step(provider: &str, account: Option<i64>, model: &str) -> Value {
    json!({"provider": provider, "account_id": account, "model": model})
}

/// The unbound Auto step: no provider, account, or model yet, and nothing
/// to tune. A bot whose order would be empty has this one step.
fn unbound() -> Value {
    json!({"provider": null, "account_id": null, "model": ""})
}

/// One step of account 1 with `model`, `effort`, and `fast` as given.
fn tuned(provider: &str, model: &str, effort: Value, fast: Value) -> Value {
    json!({"provider": provider, "account_id": 1, "model": model, "effort": effort, "fast": fast})
}

/// An AI account row with a directory name derived from `n`.
async fn account(pool: &PgPool, provider: &str, n: u8) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO croffle.ai_accounts (provider, label, dir) VALUES ($1, 'a', $2) RETURNING id",
    )
    .bind(provider)
    .bind(format!("{n:032x}"))
    .fetch_one(pool)
    .await
    .expect("insert AI account")
}

/// Stores `value` under `key` as an older release did: written by
/// `writer` at [`ANSWERED_AT`], without an event.
async fn store_legacy(pool: &PgPool, key: &str, value: &Value, writer: Option<i64>) {
    sqlx::query(
        "INSERT INTO croffle.settings (key, value, updated_by, updated_at) \
         VALUES ($1, $2::jsonb, $3, $4::timestamptz)",
    )
    .bind(key)
    .bind(value.to_string())
    .bind(writer)
    .bind(ANSWERED_AT)
    .execute(pool)
    .await
    .expect("store a legacy value");
}

/// Every attempt `bot` makes, as (account, provider, model, step).
async fn attempts(pool: &PgPool, bot: i64) -> Vec<(i64, data::Provider, String, usize)> {
    data::choices(pool, bot)
        .await
        .expect("choices")
        .into_iter()
        .map(|attempt| {
            (
                attempt.account_id,
                attempt.provider,
                attempt.model,
                attempt.step,
            )
        })
        .collect()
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
    // The same account may come back with another model; each step keeps
    // its own effort and Fast mode, Auto and off as they were before
    // either existed. Any well-formed effort is stored whatever the
    // provider: which levels a model takes is the CLI's to say.
    let choice = json!({"steps": [
        {"provider": "codex", "account_id": 7, "model": "", "effort": "minimal"},
        {"provider": "claude", "account_id": 3, "model": "fake-claude-swift", "effort": "ultra", "fast": true},
        {"provider": "codex", "account_id": 7, "model": "fake-codex-plain"},
        {"provider": "codex", "account_id": 7, "model": "fake-codex-swift", "effort": "x2_deep-think", "fast": true},
    ]});
    assert_eq!(
        put(&pool, first, &key, choice.clone(), false).await,
        Ok(true)
    );
    // The unbound Auto step stands alone as a whole order of its own.
    let other = self::bot(&pool, first).await;
    let alone = json!({"steps": [unbound()]});
    assert_eq!(
        put(&pool, first, &bot_key(other), alone.clone(), false).await,
        Ok(true)
    );
    assert!(
        attempts(&pool, other).await.is_empty(),
        "nothing to run yet"
    );

    assert_eq!(
        summary(&events(&pool).await),
        [
            changed(first, 0, "telemetry"),
            changed(second, 0, "telemetry"),
            changed(second, 0, "ai.default"),
            changed(first, bot, &key),
            changed(first, other, &bot_key(other)),
        ]
    );
    let mut expected = vec![
        ("ai.default".to_owned(), json!("claude"), Some(second)),
        (key.clone(), choice.clone(), Some(first)),
        (bot_key(other), alone, Some(first)),
        ("telemetry".to_owned(), json!(true), Some(second)),
    ];
    expected.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(rows(&pool).await, expected);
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
    // Well-formed as an effort, yet shaped like a provider key.
    let secret_effort = format!("sk-{}", "ab1".repeat(9));
    let long_effort = format!("e{}", "f".repeat(croffle_proto::MAX_EFFORT_BYTES));

    let refused = [
        ("unknown", json!(true)),
        ("Telemetry", json!(true)),
        ("bot.0.ai", json!({"steps": []})),
        ("telemetry", json!("yes")),
        ("telemetry", json!(null)),
        ("ai.default", json!("gemini")),
        ("ai.default", json!("echo")),
        ("ai.default", json!("")),
        (missing.as_str(), json!({"steps": []})),
        (key.as_str(), json!(null)),
        (key.as_str(), json!({})),
        // A bot always has at least one step.
        (key.as_str(), json!({"steps": []})),
        // The unbound Auto step only alone, as it is: no model, account,
        // effort, or Fast mode, and only once.
        (key.as_str(), json!({"steps": [unbound(), unbound()]})),
        (
            key.as_str(),
            json!({"steps": [unbound(), step("codex", Some(1), "")]}),
        ),
        (
            key.as_str(),
            json!({"steps": [step("claude", None, ""), unbound()]}),
        ),
        (
            key.as_str(),
            json!({"steps": [{"provider": null, "account_id": null, "model": "m"}]}),
        ),
        (
            key.as_str(),
            json!({"steps": [{"provider": null, "account_id": 1, "model": ""}]}),
        ),
        (
            key.as_str(),
            json!({"steps": [{"provider": null, "account_id": null, "model": "", "effort": "low"}]}),
        ),
        (
            key.as_str(),
            json!({"steps": [{"provider": null, "account_id": null, "model": "", "fast": true}]}),
        ),
        (
            key.as_str(),
            json!({"steps": [{"provider": null, "account_id": null}]}),
        ),
        (
            key.as_str(),
            json!({"steps": [{"provider": null, "model": ""}]}),
        ),
        // The shape before ordered model steps.
        (
            key.as_str(),
            json!({"provider": "codex", "model": "", "accounts": []}),
        ),
        (key.as_str(), json!({"steps": [], "token": "x"})),
        (key.as_str(), json!({"steps": [step("echo", Some(1), "")]})),
        (key.as_str(), json!({"steps": [step("Codex", Some(1), "")]})),
        (
            key.as_str(),
            json!({"steps": [{"provider": "codex", "account_id": 1}]}),
        ),
        (
            key.as_str(),
            json!({"steps": [{"provider": "codex", "model": ""}]}),
        ),
        (
            key.as_str(),
            json!({"steps": [{"provider": "codex", "account_id": 1, "model": "", "token": "x"}]}),
        ),
        (key.as_str(), json!({"steps": [step("codex", Some(0), "")]})),
        (
            key.as_str(),
            json!({"steps": [step("codex", Some(-1), "")]}),
        ),
        // Every account of a provider is a step of its own only.
        (
            key.as_str(),
            json!({"steps": [step("codex", None, ""), step("codex", Some(1), "")]}),
        ),
        (
            key.as_str(),
            json!({"steps": [step("claude", Some(1), ""), step("codex", None, "")]}),
        ),
        (
            key.as_str(),
            json!({"steps": [step("codex", None, ""), step("claude", None, "")]}),
        ),
        // The same account with the same model twice.
        (
            key.as_str(),
            json!({"steps": [
                step("codex", Some(1), "m"),
                step("claude", Some(2), ""),
                step("codex", Some(1), "m"),
            ]}),
        ),
        // The same account with the same model, whatever the efforts and
        // Fast modes.
        (
            key.as_str(),
            json!({"steps": [
                {"provider": "codex", "account_id": 1, "model": "gpt-5.5", "effort": "low"},
                {"provider": "codex", "account_id": 1, "model": "gpt-5.5", "effort": "high", "fast": true},
            ]}),
        ),
        // A malformed or credential-shaped effort, or none spelled out,
        // even in a later step.
        (
            key.as_str(),
            json!({"steps": [step("codex", Some(2), ""), tuned("claude", "", json!("Low"), json!(false))]}),
        ),
        (
            key.as_str(),
            json!({"steps": [tuned("codex", "", json!(" low"), json!(false))]}),
        ),
        (
            key.as_str(),
            json!({"steps": [tuned("codex", "", json!("2x"), json!(false))]}),
        ),
        (
            key.as_str(),
            json!({"steps": [tuned("codex", "", json!("high effort"), json!(false))]}),
        ),
        (
            key.as_str(),
            json!({"steps": [tuned("codex", "", json!(long_effort), json!(false))]}),
        ),
        (
            key.as_str(),
            json!({"steps": [tuned("claude", "", json!(secret_effort), json!(false))]}),
        ),
        (
            key.as_str(),
            json!({"steps": [tuned("codex", "", json!(""), json!(false))]}),
        ),
        (
            key.as_str(),
            json!({"steps": [tuned("codex", "", Value::Null, json!(false))]}),
        ),
        (
            key.as_str(),
            json!({"steps": [tuned("codex", "", json!(3), json!(false))]}),
        ),
        // Fast mode without a model of its own, or not a boolean.
        (
            key.as_str(),
            json!({"steps": [tuned("codex", "", json!("low"), json!(true))]}),
        ),
        (
            key.as_str(),
            json!({"steps": [step("codex", Some(2), ""), {"provider": "claude", "account_id": 1, "model": "", "fast": true}]}),
        ),
        (
            key.as_str(),
            json!({"steps": [{"provider": "codex", "account_id": 1, "model": "gpt-5.5", "fast": null}]}),
        ),
        (
            key.as_str(),
            json!({"steps": [{"provider": "codex", "account_id": 1, "model": "gpt-5.5", "fast": "true"}]}),
        ),
        // A bad or credential-shaped model, even in a later step.
        (
            key.as_str(),
            json!({"steps": [step("codex", Some(1), ""), step("codex", Some(2), "-m")]}),
        ),
        (
            key.as_str(),
            json!({"steps": [step("codex", Some(1), ""), step("claude", Some(2), &fake_key)]}),
        ),
        (
            key.as_str(),
            json!({"steps": [step("codex", None, &fake_key)]}),
        ),
        (
            key.as_str(),
            json!({"steps": (1..=513).map(|id| step("codex", Some(id), "")).collect::<Vec<_>>()}),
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

/// The largest order, 512 steps of the longest provider, account ID,
/// model, and effort with Fast mode, fits the table's own bound on its
/// `jsonb` text and reads back whole.
#[tokio::test]
async fn the_largest_order_with_efforts_is_stored_whole() {
    let (test_db, pool) = migrated().await;
    let device = device(&pool, "device", 1).await;
    let bot = bot(&pool, device).await;
    let key = bot_key(bot);
    let model_digits = croffle_proto::MAX_MODEL_BYTES - 1;
    let effort_digits = croffle_proto::MAX_EFFORT_BYTES - 1;
    let largest = json!({"steps": (0..settings::MAX_STEPS as i64)
        .map(|n| json!({
            "provider": "claude",
            "account_id": i64::MAX - n,
            "model": format!("m{n:0>model_digits$}"),
            "effort": format!("e{n:0>effort_digits$}"),
            "fast": true,
        }))
        .collect::<Vec<_>>()});
    assert_eq!(
        put(&pool, device, &key, largest.clone(), false).await,
        Ok(true)
    );
    assert_eq!(
        rows(&pool).await,
        [(key.clone(), largest.clone(), Some(device))]
    );
    let mut tx = pool.begin().await.expect("begin");
    assert_eq!(settings::read_in(&mut tx, &key).await, Ok(Some(largest)));
    tx.rollback().await.expect("rollback");

    teardown(test_db, pool).await;
}

#[tokio::test]
async fn only_active_devices_write_and_only_the_sponsor_links_rooms() {
    let (test_db, pool) = migrated().await;
    let sponsor = device(&pool, "device", 1).await;
    let other = device(&pool, "device", 2).await;
    let node = device(&pool, "node", 3).await;
    let revoked = device(&pool, "device", 4).await;
    Auth::new(pool.clone())
        .revoke(revoked)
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

    for refused in ["openai", "echo", "Codex"] {
        assert_eq!(
            settings::seed_ai(&pool, refused).await,
            Err(Fault::Invalid),
            "{refused}"
        );
    }
    assert!(rows(&pool).await.is_empty());

    // No provider is stored as JSON null, not as a stand-in provider.
    settings::seed_ai(&pool, "").await.expect("seed");
    settings::seed_ai(&pool, "codex")
        .await
        .expect("seeding again keeps the first value");
    assert_eq!(
        rows(&pool).await,
        [("ai.default".to_owned(), Value::Null, None)]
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

    // A device may also choose no provider; that choice is attributed and
    // kept like any other.
    assert_eq!(
        put(&pool, device, "ai.default", Value::Null, false).await,
        Ok(true)
    );
    settings::seed_ai(&pool, "claude")
        .await
        .expect("seed after choosing none");
    assert_eq!(
        rows(&pool).await,
        [("ai.default".to_owned(), Value::Null, Some(device))]
    );
    assert_eq!(
        summary(&events(&pool).await),
        [
            changed(device, 0, "ai.default"),
            changed(device, 0, "ai.default"),
        ]
    );

    teardown(test_db, pool).await;
}

/// An engine upgraded from the release with the `echo` provider: every
/// stored `echo` becomes no provider with its writer and time, so an
/// untouched seed stays untouched and an explicit choice stays explicit;
/// other values keep their meaning and nothing is announced.
#[tokio::test]
async fn stored_echo_becomes_no_provider_on_the_upgrade() {
    for explicit in [false, true] {
        let test_db = TestDb::create().await;
        let pool = test_db.pool().await;
        db::migrator()
            .run_to(BEFORE_NO_ECHO, &pool)
            .await
            .expect("migrate to the release with echo");
        let device = device(&pool, "device", 1).await;
        let echo_bot = bot(&pool, device).await;
        let kept_bot = bot(&pool, device).await;
        let plain_bot = bot(&pool, device).await;
        let first = account(&pool, "claude", 1).await;
        let second = account(&pool, "claude", 2).await;
        let writer = explicit.then_some(device);
        let legacy = [
            ("ai.default".to_owned(), json!("echo"), writer),
            (
                bot_key(echo_bot),
                json!({"provider": "echo", "model": "", "accounts": []}),
                Some(device),
            ),
            (
                bot_key(kept_bot),
                json!({"provider": "claude", "model": "opus", "accounts": [second, first]}),
                Some(device),
            ),
            ("telemetry".to_owned(), json!(true), Some(device)),
        ];
        for (key, value, updated_by) in &legacy {
            store_legacy(&pool, key, value, *updated_by).await;
        }

        db::migrate(&pool).await.expect("upgrade");

        let mut expected = vec![
            ("ai.default".to_owned(), Value::Null, writer),
            (
                bot_key(echo_bot),
                json!({"steps": [unbound()]}),
                Some(device),
            ),
            (
                bot_key(kept_bot),
                json!({"steps": [
                    step("claude", Some(second), "opus"),
                    step("claude", Some(first), "opus"),
                ]}),
                Some(device),
            ),
            ("telemetry".to_owned(), json!(true), Some(device)),
        ];
        expected.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(rows(&pool).await, expected, "explicit: {explicit}");
        assert_kept_times(&pool).await;
        assert!(
            events(&pool).await.is_empty(),
            "the upgrade is not a change"
        );

        // The bot that chose echo keeps a choice of its own: the unbound
        // Auto step, with nothing to run, and the bot without one inherits
        // the default, no AI either.
        for bot in [echo_bot, plain_bot] {
            assert!(
                attempts(&pool, bot).await.is_empty(),
                "bot {bot}, explicit: {explicit}"
            );
        }

        teardown(test_db, pool).await;
    }
}

/// Fails unless every stored value keeps the write time [`ANSWERED_AT`].
async fn assert_kept_times(pool: &PgPool) {
    let timed: bool =
        sqlx::query_scalar("SELECT bool_and(updated_at = $1::timestamptz) FROM croffle.settings")
            .bind(ANSWERED_AT)
            .fetch_one(pool)
            .await
            .expect("compare write times");
    assert!(timed, "the upgrade keeps every write time");
}

/// An engine upgraded from the release with one provider, model, and
/// account order per bot: each account becomes a step of its own in the
/// same order, with the old model only on accounts of the old provider
/// (the model never applied to the others), an order of every account
/// becomes one automatic step keeping its model, no provider becomes the
/// unbound Auto step, and accounts removed meanwhile are dropped without
/// ever widening an order to every account. Writers, times, the seeded
/// default, and the first sign-in stay; nothing is announced, and every
/// upgraded order can be saved again as it is.
#[tokio::test]
async fn ordered_accounts_become_model_steps_on_the_upgrade() {
    let test_db = TestDb::create().await;
    let pool = test_db.pool().await;
    db::migrator()
        .run_to(BEFORE_STEPS, &pool)
        .await
        .expect("migrate to the release before model steps");
    let device = device(&pool, "device", 1).await;
    let codex = account(&pool, "codex", 1).await;
    let spare = account(&pool, "codex", 2).await;
    let claude = account(&pool, "claude", 3).await;
    let gone = account(&pool, "codex", 4).await;
    sqlx::query("DELETE FROM croffle.ai_accounts WHERE id = $1")
        .bind(gone)
        .execute(&pool)
        .await
        .expect("remove an account the old way");
    let codex_led = bot(&pool, device).await;
    let claude_led = bot(&pool, device).await;
    let automatic = bot(&pool, device).await;
    let none = bot(&pool, device).await;
    let vanished = bot(&pool, device).await;
    let plain = bot(&pool, device).await;

    let legacy = [
        ("ai.default".to_owned(), json!("codex"), None),
        ("ai.first_sign_in".to_owned(), json!(true), None),
        ("telemetry".to_owned(), json!(true), Some(device)),
        (
            bot_key(codex_led),
            json!({"provider": "codex", "model": "gpt-5.1", "accounts": [spare, claude, gone, codex]}),
            Some(device),
        ),
        (
            bot_key(claude_led),
            json!({"provider": "claude", "model": "opus", "accounts": [claude, codex]}),
            Some(device),
        ),
        (
            bot_key(automatic),
            json!({"provider": "claude", "model": "opus", "accounts": []}),
            Some(device),
        ),
        (
            bot_key(none),
            json!({"provider": null, "model": "", "accounts": []}),
            Some(device),
        ),
        (
            bot_key(vanished),
            json!({"provider": "codex", "model": "gpt-5.1", "accounts": [gone]}),
            Some(device),
        ),
    ];
    for (key, value, writer) in &legacy {
        store_legacy(&pool, key, value, *writer).await;
    }

    db::migrate(&pool).await.expect("upgrade");

    let codex_steps = json!({"steps": [
        step("codex", Some(spare), "gpt-5.1"),
        step("claude", Some(claude), ""),
        step("codex", Some(codex), "gpt-5.1"),
    ]});
    let claude_steps = json!({"steps": [
        step("claude", Some(claude), "opus"),
        step("codex", Some(codex), ""),
    ]});
    let mut expected = vec![
        ("ai.default".to_owned(), json!("codex"), None),
        ("ai.first_sign_in".to_owned(), json!(true), None),
        ("telemetry".to_owned(), json!(true), Some(device)),
        (bot_key(codex_led), codex_steps.clone(), Some(device)),
        (bot_key(claude_led), claude_steps.clone(), Some(device)),
        (
            bot_key(automatic),
            json!({"steps": [step("claude", None, "opus")]}),
            Some(device),
        ),
        (bot_key(none), json!({"steps": [unbound()]}), Some(device)),
        (
            bot_key(vanished),
            json!({"steps": [unbound()]}),
            Some(device),
        ),
    ];
    expected.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(rows(&pool).await, expected);
    assert_kept_times(&pool).await;
    assert!(
        events(&pool).await.is_empty(),
        "the upgrade is not a change"
    );

    use data::Provider::{Claude, Codex};
    assert_eq!(
        attempts(&pool, codex_led).await,
        [
            (spare, Codex, "gpt-5.1".to_owned(), 0),
            (claude, Claude, String::new(), 1),
            (codex, Codex, "gpt-5.1".to_owned(), 2),
        ]
    );
    assert_eq!(
        attempts(&pool, claude_led).await,
        [
            (claude, Claude, "opus".to_owned(), 0),
            (codex, Codex, String::new(), 1),
        ]
    );
    assert_eq!(
        attempts(&pool, automatic).await,
        [(claude, Claude, "opus".to_owned(), 0)]
    );
    for bot in [none, vanished] {
        assert!(attempts(&pool, bot).await.is_empty(), "bot {bot}");
    }
    assert_eq!(
        attempts(&pool, plain).await,
        [
            (codex, Codex, String::new(), 0),
            (spare, Codex, String::new(), 0),
        ],
        "a bot without its own order still follows the default"
    );

    // Every upgraded order is a value the engine accepts again.
    for (bot, steps) in [
        (codex_led, codex_steps),
        (claude_led, claude_steps),
        (none, json!({"steps": [unbound()]})),
    ] {
        assert_eq!(
            put(&pool, device, &bot_key(bot), steps, false).await,
            Ok(true),
            "bot {bot}"
        );
    }

    teardown(test_db, pool).await;
}

/// The longest order the upgrade takes: 512 accounts that still exist.
/// Accounts removed meanwhile do not count, so a longer old order of which
/// 512 remain upgrades in full and can be saved again; one with more than
/// 512 existing accounts (possible only through a direct database write)
/// fails the upgrade as a whole rather than losing steps, leaving the old
/// value as it was.
#[tokio::test]
async fn an_order_longer_than_512_steps_fails_the_upgrade_without_a_trace() {
    const STEPS: usize = 512;
    for existing in [STEPS, STEPS + 1] {
        let test_db = TestDb::create().await;
        let pool = test_db.pool().await;
        db::migrator()
            .run_to(BEFORE_STEPS, &pool)
            .await
            .expect("migrate to the release before model steps");
        let device = device(&pool, "device", 1).await;
        let long = bot(&pool, device).await;
        let mut accounts: Vec<i64> = sqlx::query_scalar(
            "INSERT INTO croffle.ai_accounts (provider, label, dir) \
             SELECT 'codex', 'a', lpad(to_hex(n), 32, '0') FROM generate_series(1, 600) AS n \
             RETURNING id",
        )
        .fetch_all(&pool)
        .await
        .expect("insert many accounts");
        accounts.reverse();
        let removed = &accounts[existing..];
        sqlx::query("DELETE FROM croffle.ai_accounts WHERE id = ANY($1)")
            .bind(removed)
            .execute(&pool)
            .await
            .expect("remove accounts the old way");
        let legacy = json!({"provider": "codex", "model": "gpt-5.1", "accounts": accounts});
        store_legacy(&pool, &bot_key(long), &legacy, Some(device)).await;

        if existing > STEPS {
            assert!(
                db::migrate(&pool).await.is_err(),
                "{existing} steps upgrade"
            );
            assert_eq!(rows(&pool).await, [(bot_key(long), legacy, Some(device))]);
            teardown(test_db, pool).await;
            continue;
        }

        db::migrate(&pool).await.expect("upgrade");
        let kept = json!({"steps": accounts[..existing]
            .iter()
            .map(|&id| step("codex", Some(id), "gpt-5.1"))
            .collect::<Vec<_>>()});
        assert_eq!(
            rows(&pool).await,
            [(bot_key(long), kept.clone(), Some(device))]
        );
        let tried = attempts(&pool, long).await;
        assert_eq!(
            (tried.len(), tried[0].0, tried[STEPS - 1].3),
            (STEPS, accounts[0], STEPS - 1)
        );
        assert!(
            events(&pool).await.is_empty(),
            "the upgrade is not a change"
        );
        assert_eq!(
            put(&pool, device, &bot_key(long), kept, false).await,
            Ok(true)
        );

        teardown(test_db, pool).await;
    }
}

/// An engine upgraded from the release that stored a bot without AI as an
/// empty order: each stored empty order becomes the one unbound Auto step
/// with its writer and time, so the bot still has nothing to run and keeps
/// a choice of its own. Every other value stays as it was, a bot without a
/// stored order gains none, nothing is announced, and the upgraded order
/// can be saved again as it is.
#[tokio::test]
async fn a_stored_empty_order_becomes_the_unbound_auto_step_on_the_upgrade() {
    let test_db = TestDb::create().await;
    let pool = test_db.pool().await;
    db::migrator()
        .run_to(BEFORE_AUTO, &pool)
        .await
        .expect("migrate to the release with empty orders");
    let device = device(&pool, "device", 1).await;
    let codex = account(&pool, "codex", 1).await;
    let claude = account(&pool, "claude", 2).await;
    let emptied = bot(&pool, device).await;
    let kept = bot(&pool, device).await;
    let automatic = bot(&pool, device).await;
    let plain = bot(&pool, device).await;
    let kept_steps = json!({"steps": [
        {"provider": "claude", "account_id": claude, "model": "fake-claude-1", "effort": "max"},
        step("codex", Some(codex), ""),
    ]});
    let automatic_steps = json!({"steps": [step("codex", None, "")]});
    let legacy = [
        ("ai.default".to_owned(), Value::Null, None),
        ("telemetry".to_owned(), json!(true), Some(device)),
        (bot_key(emptied), json!({"steps": []}), Some(device)),
        (bot_key(kept), kept_steps.clone(), Some(device)),
        (bot_key(automatic), automatic_steps.clone(), None),
    ];
    for (key, value, writer) in &legacy {
        store_legacy(&pool, key, value, *writer).await;
    }

    db::migrate(&pool).await.expect("upgrade");

    let mut expected = vec![
        ("ai.default".to_owned(), Value::Null, None),
        ("telemetry".to_owned(), json!(true), Some(device)),
        (
            bot_key(emptied),
            json!({"steps": [unbound()]}),
            Some(device),
        ),
        (bot_key(kept), kept_steps.clone(), Some(device)),
        (bot_key(automatic), automatic_steps, None),
    ];
    expected.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(rows(&pool).await, expected, "no order is ever empty");
    assert_kept_times(&pool).await;
    assert!(
        events(&pool).await.is_empty(),
        "the upgrade is not a change"
    );

    use data::Provider::{Claude, Codex};
    assert!(
        attempts(&pool, emptied).await.is_empty(),
        "the unbound step reaches no account"
    );
    assert_eq!(
        attempts(&pool, kept).await,
        [
            (claude, Claude, "fake-claude-1".to_owned(), 0),
            (codex, Codex, String::new(), 1),
        ]
    );
    assert_eq!(
        attempts(&pool, automatic).await,
        [(codex, Codex, String::new(), 0)]
    );
    assert!(
        attempts(&pool, plain).await.is_empty(),
        "a bot following no default provider has nothing to run"
    );

    // The upgraded order is a value the engine accepts again.
    assert_eq!(
        put(
            &pool,
            device,
            &bot_key(emptied),
            json!({"steps": [unbound()]}),
            false
        )
        .await,
        Ok(true)
    );

    teardown(test_db, pool).await;
}

/// Every kind of action under `mode`, as the API spells it.
fn uniform(mode: &str) -> Value {
    KINDS
        .iter()
        .map(|kind| (kind.to_string(), json!(mode)))
        .collect()
}

/// Issues a pairing token of `kind` and pairs it over HTTP; answers the
/// device ID and its key.
async fn pair(harness: &Harness, kind: Kind) -> (i64, String) {
    let token = Auth::new(harness.pool.clone())
        .issue(kind)
        .await
        .expect("issue a pairing token");
    let response = support::request_with_body(
        harness.addr(),
        "POST",
        "/api/pair",
        &[JSON],
        &json!({ "token": token, "kind": kind.as_str() }).to_string(),
    )
    .await;
    let body = parsed(&response, 200);
    (
        body["id"].as_i64().expect("device ID"),
        body["key"].as_str().expect("device key").to_owned(),
    )
}

fn bearer(key: &str) -> String {
    format!("Authorization: Bearer {key}")
}

/// The JSON body of `response`, which must have `status`.
fn parsed(response: &RawResponse, status: u16) -> Value {
    assert_eq!(response.status, status, "{response:?}");
    assert_eq!(
        response.header("content-type"),
        Some("application/json"),
        "{response:?}"
    );
    response.assert_security_headers();
    serde_json::from_str(&response.body).expect("JSON body")
}

async fn get_approvals(harness: &Harness, key: &str) -> RawResponse {
    support::request(harness.addr(), "GET", APPROVALS, &[&bearer(key)]).await
}

/// Every bot's effective approvals as `GET /api/ai/approvals` lists them.
async fn listed(harness: &Harness, key: &str) -> Value {
    parsed(&get_approvals(harness, key).await, 200)
}

/// The listing of `bots`, each `(bot, approvals)`, in the order given.
fn listing(bots: &[(i64, &Value)]) -> Value {
    let bots: Vec<Value> = bots
        .iter()
        .map(|(bot, approvals)| json!({ "bot_id": bot, "approvals": approvals }))
        .collect();
    json!({ "bots": bots })
}

async fn post(harness: &Harness, target: &str, key: &str, body: &str) -> RawResponse {
    support::request_with_body(harness.addr(), "POST", target, &[JSON, &bearer(key)], body).await
}

async fn set_approvals(harness: &Harness, key: &str, bot: i64, approvals: &Value) -> RawResponse {
    let body = json!({ "bot_id": bot, "approvals": approvals }).to_string();
    post(harness, APPROVALS, key, &body).await
}

/// The `settings_changed` events, summarized.
async fn setting_changes(pool: &PgPool) -> Vec<(i64, String, i64, i64, String)> {
    summary(&events(pool).await)
        .into_iter()
        .filter(|(_, kind, ..)| kind == EVENT_KIND)
        .collect()
}

/// Stores `value` as bot `bot`'s approvals directly, bypassing every
/// check, as a damaged or hand-edited row would hold it.
async fn store_raw_approvals(pool: &PgPool, bot: i64, value: &Value) {
    sqlx::query(
        "INSERT INTO croffle.settings (key, value) VALUES ($1, $2::jsonb) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
    )
    .bind(approvals_key(bot))
    .bind(value.to_string())
    .execute(pool)
    .await
    .expect("store raw approvals");
}

#[tokio::test]
async fn each_bot_keeps_its_own_approvals_over_the_fallback() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let (device, key) = pair(&harness, Kind::Device).await;
    assert_eq!(listed(&harness, &key).await, json!({ "bots": [] }));

    let first = bot(&pool, device).await;
    let second = bot(&pool, device).await;
    let auto = uniform("auto");
    let manual = uniform("manual");
    assert_eq!(
        listed(&harness, &key).await,
        listing(&[(first, &auto), (second, &auto)])
    );

    let mut custom = uniform("auto");
    custom["computer"] = json!("manual");
    custom["bots"] = json!("manual");
    set_approvals(&harness, &key, second, &custom)
        .await
        .assert_json(200, r#"{"ok":true}"#);
    assert_eq!(
        listed(&harness, &key).await,
        listing(&[(first, &auto), (second, &custom)])
    );
    // The stored value wins over either fallback; a bot without one follows
    // the fallback whatever it is.
    let expected = Approvals {
        computer: ApprovalMode::Manual,
        bots: ApprovalMode::Manual,
        ..Approvals::uniform(ApprovalMode::Auto)
    };
    for fallback in [ApprovalMode::Auto, ApprovalMode::Manual] {
        assert_eq!(
            settings::approvals(&pool, second, fallback).await,
            Ok(expected)
        );
        assert_eq!(
            settings::approvals(&pool, first, fallback).await,
            Ok(Approvals::uniform(fallback))
        );
    }
    // Approvals and the AI choice are separate settings: neither write
    // touches the other, and `GET /api/ai` keeps its shape.
    assert_eq!(settings::get(&pool, &bot_key(second)).await, Ok(None));
    post(
        &harness,
        "/api/ai/settings",
        &key,
        &json!({ "bot_id": first, "steps": [unbound()] }).to_string(),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
    assert_eq!(
        listed(&harness, &key).await,
        listing(&[(first, &auto), (second, &custom)])
    );
    let ai = parsed(
        &support::request(harness.addr(), "GET", "/api/ai", &[&bearer(&key)]).await,
        200,
    );
    for entry in ai["bots"].as_array().expect("bots") {
        let mut fields: Vec<&String> = entry.as_object().expect("bot entry").keys().collect();
        fields.sort();
        assert_eq!(fields, ["bot_id", "steps"], "{entry}");
    }

    // Each bot's approvals change alone; a repeated value is written and
    // announced again, like every deliberate change.
    set_approvals(&harness, &key, first, &manual)
        .await
        .assert_json(200, r#"{"ok":true}"#);
    set_approvals(&harness, &key, second, &custom)
        .await
        .assert_json(200, r#"{"ok":true}"#);
    assert_eq!(
        listed(&harness, &key).await,
        listing(&[(first, &manual), (second, &custom)])
    );
    assert_eq!(
        settings::approvals(&pool, first, ApprovalMode::Auto).await,
        Ok(Approvals::uniform(ApprovalMode::Manual))
    );
    assert_eq!(
        setting_changes(&pool).await,
        [
            changed(device, second, &approvals_key(second)),
            changed(device, first, &bot_key(first)),
            changed(device, first, &approvals_key(first)),
            changed(device, second, &approvals_key(second)),
        ]
    );
    let stored: Vec<(String, Value, Option<i64>)> = rows(&pool)
        .await
        .into_iter()
        .filter(|(name, ..)| name.ends_with(".approvals"))
        .collect();
    let mut expected = vec![
        (approvals_key(first), manual.clone(), Some(device)),
        (approvals_key(second), custom.clone(), Some(device)),
    ];
    expected.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(stored, expected);

    harness.finish().await;
}

#[tokio::test]
async fn a_manual_fallback_holds_only_bots_without_their_own_approvals() {
    let harness = Harness::manual().await;
    let pool = harness.pool.clone();
    let (device, key) = pair(&harness, Kind::Device).await;
    let first = bot(&pool, device).await;
    let second = bot(&pool, device).await;
    let auto = uniform("auto");
    let manual = uniform("manual");
    assert_eq!(
        listed(&harness, &key).await,
        listing(&[(first, &manual), (second, &manual)])
    );

    set_approvals(&harness, &key, second, &auto)
        .await
        .assert_json(200, r#"{"ok":true}"#);
    assert_eq!(
        listed(&harness, &key).await,
        listing(&[(first, &manual), (second, &auto)])
    );
    assert_eq!(
        settings::approvals(&pool, second, ApprovalMode::Manual).await,
        Ok(Approvals::uniform(ApprovalMode::Auto))
    );
    assert_eq!(
        settings::approvals(&pool, first, ApprovalMode::Manual).await,
        Ok(Approvals::uniform(ApprovalMode::Manual))
    );

    harness.finish().await;
}

#[tokio::test]
async fn approval_writes_are_strict_and_refusals_leave_no_trace() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let addr = harness.addr();
    let (device, key) = pair(&harness, Kind::Device).await;
    let (_, node_key) = pair(&harness, Kind::Node).await;
    let bot = bot(&pool, device).await;
    let auto = uniform("auto");
    let manual = uniform("manual");
    let valid = json!({ "bot_id": bot, "approvals": manual }).to_string();

    // Only an active paired device reads or writes.
    let unauthorized = r#"{"error":"unauthorized"}"#;
    support::request(addr, "GET", APPROVALS, &[])
        .await
        .assert_json(401, unauthorized);
    support::request_with_body(addr, "POST", APPROVALS, &[JSON], &valid)
        .await
        .assert_json(401, unauthorized);
    let wrong = "0".repeat(64);
    get_approvals(&harness, &wrong)
        .await
        .assert_json(401, unauthorized);
    post(&harness, APPROVALS, &wrong, &valid)
        .await
        .assert_json(401, unauthorized);
    get_approvals(&harness, &node_key)
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
    post(&harness, APPROVALS, &node_key, &valid)
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
    support::request(addr, "PUT", APPROVALS, &[&bearer(&key)])
        .await
        .assert_json(405, r#"{"error":"method_not_allowed"}"#);

    // Every policy names all seven kinds, each exactly `auto` or `manual`.
    let mut bodies = Vec::new();
    for kind in KINDS {
        let mut missing = manual.clone();
        missing.as_object_mut().expect("object").remove(kind);
        bodies.push(json!({ "bot_id": bot, "approvals": missing }).to_string());
        for value in [
            json!(null),
            json!("Auto"),
            json!("MANUAL"),
            json!(""),
            json!("ask"),
            json!(true),
            json!(0),
        ] {
            let mut wrong = manual.clone();
            wrong[kind] = value;
            bodies.push(json!({ "bot_id": bot, "approvals": wrong }).to_string());
        }
    }
    let mut extra = manual.clone();
    extra["documents"] = json!("manual");
    let unknown = bot + 1000;
    bodies.extend([
        json!({ "bot_id": bot, "approvals": extra }).to_string(),
        json!({ "bot_id": bot, "approvals": null }).to_string(),
        json!({ "bot_id": bot, "approvals": "manual" }).to_string(),
        json!({ "bot_id": bot, "approvals": {} }).to_string(),
        json!({ "bot_id": bot }).to_string(),
        json!({ "approvals": manual }).to_string(),
        json!({ "bot_id": bot, "approvals": manual, "mode": "manual" }).to_string(),
        json!({ "bot_id": 0, "approvals": manual }).to_string(),
        json!({ "bot_id": -1, "approvals": manual }).to_string(),
        json!({ "bot_id": bot.to_string(), "approvals": manual }).to_string(),
        json!({ "bot_id": null, "approvals": manual }).to_string(),
        json!({ "bot_id": unknown, "approvals": manual }).to_string(),
        format!(r#"{{"bot_id":{bot},"bot_id":{bot},"approvals":{manual}}}"#),
        format!(
            r#"{{"bot_id":{bot},"approvals":{{"commands":"auto","commands":"manual","computer":"manual","channels":"manual","soul":"manual","skills":"manual","schedules":"manual","bots":"manual"}}}}"#
        ),
        format!("{valid} {valid}"),
        "[]".to_owned(),
        "null".to_owned(),
        "{}".to_owned(),
        String::new(),
    ]);
    for body in &bodies {
        post(&harness, APPROVALS, &key, body)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    support::request_with_body(
        addr,
        "POST",
        APPROVALS,
        &["Content-Type: text/plain", &bearer(&key)],
        &valid,
    )
    .await
    .assert_json(415, r#"{"error":"unsupported_media_type"}"#);
    let padded = format!("{valid}{}", " ".repeat(1024));
    post(&harness, APPROVALS, &key, &padded)
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);
    assert_eq!(listed(&harness, &key).await, listing(&[(bot, &auto)]));
    assert!(rows(&pool).await.is_empty(), "nothing was stored");
    assert!(
        setting_changes(&pool).await.is_empty(),
        "nothing was announced"
    );

    // A revoked device can no longer read or write.
    Auth::new(pool.clone())
        .revoke(device)
        .await
        .expect("revoke the device");
    get_approvals(&harness, &key)
        .await
        .assert_json(401, unauthorized);
    post(&harness, APPROVALS, &key, &valid)
        .await
        .assert_json(401, unauthorized);
    assert!(rows(&pool).await.is_empty(), "nothing was stored");
    assert!(
        setting_changes(&pool).await.is_empty(),
        "nothing was announced"
    );

    harness.finish().await;
}

#[tokio::test]
async fn damaged_stored_approvals_fail_closed() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let (device, key) = pair(&harness, Kind::Device).await;
    let damaged = bot(&pool, device).await;
    let intact = bot(&pool, device).await;
    let auto = uniform("auto");
    let manual = uniform("manual");
    let mut extra = manual.clone();
    extra["documents"] = json!("auto");
    let mut unknown_mode = manual.clone();
    unknown_mode["soul"] = json!("ask");
    for value in [
        json!({ "commands": "manual" }),
        extra,
        unknown_mode,
        json!("manual"),
        json!([]),
        json!(false),
    ] {
        store_raw_approvals(&pool, damaged, &value).await;
        // Neither fallback stands in for the damaged row; other bots are
        // unaffected.
        for fallback in [ApprovalMode::Auto, ApprovalMode::Manual] {
            assert_eq!(
                settings::approvals(&pool, damaged, fallback).await,
                Err(Fault::Unavailable),
                "{value}"
            );
        }
        assert_eq!(
            settings::approvals(&pool, intact, ApprovalMode::Auto).await,
            Ok(Approvals::uniform(ApprovalMode::Auto))
        );
        get_approvals(&harness, &key)
            .await
            .assert_json(503, r#"{"error":"unavailable"}"#);
    }

    // Saving a valid policy replaces the damaged one.
    set_approvals(&harness, &key, damaged, &manual)
        .await
        .assert_json(200, r#"{"ok":true}"#);
    assert_eq!(
        listed(&harness, &key).await,
        listing(&[(damaged, &manual), (intact, &auto)])
    );

    harness.finish().await;
}
