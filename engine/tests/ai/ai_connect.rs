//! Connecting AI from the chat over the real HTTP API with fake vendor
//! CLIs: the first sign-in ever, started for a bot that follows an
//! untouched default without a provider, switches the default to its
//! provider once (one `settings_changed` event); explicit choices, choices
//! made while signing in, sign-ins without a bot, later sign-ins, status
//! checks, and upgraded engines never switch it, while failed or cancelled
//! logins keep the chance. An upgrade turns stored `echo` choices into no
//! provider without changing who made them, so only an untouched seed is
//! still switched. Renaming an account follows the rules of creating one. A
//! real engine process shows none of the login values in its tables,
//! events, or logs. No real CLI, login, or credential is ever used.

use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::time::Duration;

use croffle_engine::ai::data;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::db;
use croffle_engine::events::Events;
use croffle_engine::settings::{self, EVENT_KIND, bot_key};
use croffle_proto::v1;
use serde_json::{Value, json};

use crate::ai_login::{Harness, PASTED, ended, parse};
use crate::fakes::{
    self, CLAUDE_CODE, CLAUDE_STATE, CLAUDE_URL, CODEX_CODE, CODEX_URL, Fakes, TOKEN_A, TOKEN_B,
};
use crate::support::{self, TestDb};

const JSON: &str = "Content-Type: application/json";
/// Last migration before sign-ins were tracked.
const BEFORE_FIRST_SIGN_IN: i64 = 11;
/// Last migration while `echo` was a provider.
const BEFORE_NO_ECHO: i64 = 12;
const WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(50);

/// Finishes the waiting login of `account` as the vendor would.
async fn complete(harness: &Harness, key: &str, account: i64, provider: &str, token: &str) {
    if provider == "codex" {
        harness.approve(account, token).await;
    } else {
        let submitted = harness.submit(key, account, PASTED).await;
        assert_eq!(submitted.status, 200, "{}", submitted.body);
    }
    assert_eq!(harness.finished(key, account).await, ended("done"));
}

/// Adds a `provider` account and signs it in, on behalf of `bot` if any.
async fn sign_in(harness: &Harness, key: &str, provider: &str, bot: Option<i64>) -> i64 {
    let label = if provider == "codex" {
        "ChatGPT 1"
    } else {
        "Claude 1"
    };
    let account = harness.account(key, provider, label).await;
    let started = match bot {
        Some(bot) => harness.start_for(key, account, bot).await,
        None => harness.prompt(key, account, "start").await,
    };
    assert_eq!(started["phase"], "waiting", "{started}");
    complete(harness, key, account, provider, TOKEN_A).await;
    account
}

/// Every change of `ai.default` in the event log, as (actor, bot, text).
fn default_changes(events: &[v1::Event]) -> Vec<(i64, i64, String)> {
    events
        .iter()
        .filter(|event| event.kind == EVENT_KIND && event.text == "ai.default")
        .map(|event| (event.actor_id, event.bot_id, event.text.clone()))
        .collect()
}

/// The listed steps of a bot that follows `provider` automatically, or of
/// a bot without a provider when `provider` is `None`: the one unbound
/// Auto step, never an empty order.
fn automatic(provider: Option<&str>) -> Value {
    json!([{ "provider": provider, "account_id": null, "model": "" }])
}

/// The steps `bot` answers with.
async fn effective(harness: &Harness, key: &str, bot: i64) -> Value {
    let bearer = format!("Authorization: Bearer {key}");
    let response = support::request(harness.addr(), "GET", "/api/ai", &[&bearer]).await;
    assert_eq!(response.status, 200, "{}", response.body);
    parse(&response)["bots"]
        .as_array()
        .expect("bot list")
        .iter()
        .find(|choice| choice["bot_id"] == bot)
        .map(|choice| choice["steps"].clone())
        .expect("the bot is listed")
}

/// Gives `bot` its own `steps` through the API.
async fn choose(harness: &Harness, key: &str, bot: i64, steps: Value) {
    let response = harness
        .post(
            key,
            "/api/ai/settings",
            &json!({ "bot_id": bot, "steps": steps }).to_string(),
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);
}

/// Stores `provider` (a name, or null for none) as the default on behalf
/// of `device`.
async fn set_default(harness: &Harness, device: i64, provider: Value) {
    let mut tx = harness.pool.begin().await.expect("begin");
    let written = settings::put(&mut tx, device, "ai.default", &provider, false)
        .await
        .expect("store the default");
    tx.commit().await.expect("commit");
    assert!(written);
}

/// Signs the profile of `account` in on disk, as a login outside the app
/// would; the fake Codex reports it signed in.
async fn signed_in_on_disk(harness: &Harness, account: i64, token: &str) {
    let dir = harness.profile_dir(account).await;
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .expect("create the profile");
    fs::write(dir.join("auth.json"), format!(r#"{{"token":"{token}"}}"#))
        .expect("write the fake login");
}

/// Stores a value of the release with `echo` the way that release did.
async fn store_legacy(
    pool: &croffle_engine::db::PgPool,
    key: &str,
    value: Value,
    writer: Option<i64>,
) {
    sqlx::query("INSERT INTO croffle.settings (key, value, updated_by) VALUES ($1, $2::jsonb, $3)")
        .bind(key)
        .bind(value.to_string())
        .bind(writer)
        .execute(pool)
        .await
        .expect("store a legacy value");
}

#[tokio::test]
async fn the_first_sign_in_switches_an_untouched_default_without_a_provider() {
    // Unseeded, and seeded from an empty or missing `CROFFLE_AI`.
    for (seed, provider) in [(None, "codex"), (Some(""), "claude")] {
        let harness = Harness::start().await;
        if let Some(seed) = seed {
            data::seed(&harness.pool, seed).await.expect("seed");
            assert_eq!(harness.default_ai().await, Some((Value::Null, None)));
        }
        let key = harness.pair(Kind::Device).await;
        let device = harness.device_id(&key).await;
        let bot = harness.add_bot(&key, "Main").await;
        let other = harness.add_bot(&key, "Other").await;
        assert_eq!(effective(&harness, &key, bot).await, automatic(None));

        let account = sign_in(&harness, &key, provider, Some(bot)).await;
        assert_eq!(
            harness.default_ai().await,
            Some((json!(provider), Some(device))),
            "{seed:?}"
        );
        assert_eq!(
            default_changes(&harness.events().await),
            [(device, 0, "ai.default".to_owned())],
            "one change everyone sees"
        );
        for bot in [bot, other] {
            assert_eq!(
                effective(&harness, &key, bot).await,
                automatic(Some(provider))
            );
        }
        assert_eq!(harness.listed(&key, account).await["status"], "signed_in");
        harness.assert_nothing_stored().await;
        harness.stop().await;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    /// A device stored no provider as the default.
    ExplicitNone,
    /// A device stored a provider as the default.
    ExplicitClaude,
    /// The engine was seeded with a provider.
    SeededClaude,
    /// The bot has its own choice of a provider.
    BotClaude,
    /// The bot was disconnected on purpose: its own unbound Auto step.
    BotNone,
    /// The login names no bot.
    NoBot,
}

#[tokio::test]
async fn explicit_choices_are_never_overridden() {
    for choice in [
        Choice::ExplicitNone,
        Choice::ExplicitClaude,
        Choice::SeededClaude,
        Choice::BotClaude,
        Choice::BotNone,
        Choice::NoBot,
    ] {
        let harness = Harness::start().await;
        let key = harness.pair(Kind::Device).await;
        let device = harness.device_id(&key).await;
        let bot = harness.add_bot(&key, "Main").await;
        match choice {
            Choice::ExplicitNone => set_default(&harness, device, Value::Null).await,
            Choice::ExplicitClaude => set_default(&harness, device, json!("claude")).await,
            Choice::SeededClaude => data::seed(&harness.pool, "claude").await.expect("seed"),
            Choice::BotClaude => choose(&harness, &key, bot, automatic(Some("claude"))).await,
            Choice::BotNone => choose(&harness, &key, bot, automatic(None)).await,
            Choice::NoBot => {}
        }
        let default = harness.default_ai().await;
        let changes = default_changes(&harness.events().await);

        let first = sign_in(
            &harness,
            &key,
            "codex",
            (choice != Choice::NoBot).then_some(bot),
        )
        .await;
        assert_eq!(harness.default_ai().await, default, "{choice:?}");
        assert_eq!(
            default_changes(&harness.events().await),
            changes,
            "{choice:?}"
        );

        // The chance is used up, even with the first account gone: a later
        // sign-in for a bot without a choice changes nothing either.
        let removed = harness.remove(&key, first).await;
        assert_eq!(removed.status, 200, "{}", removed.body);
        let other = harness.add_bot(&key, "Other").await;
        sign_in(&harness, &key, "claude", Some(other)).await;
        assert_eq!(harness.default_ai().await, default, "{choice:?}");
        assert_eq!(
            default_changes(&harness.events().await),
            changes,
            "{choice:?}"
        );
        harness.stop().await;
    }
}

#[tokio::test]
async fn later_sign_ins_keep_the_switched_default() {
    let harness = Harness::start().await;
    let key = harness.pair(Kind::Device).await;
    let device = harness.device_id(&key).await;
    let bot = harness.add_bot(&key, "Main").await;
    let first = sign_in(&harness, &key, "codex", Some(bot)).await;
    let switched = Some((json!("codex"), Some(device)));
    assert_eq!(harness.default_ai().await, switched);

    sign_in(&harness, &key, "claude", Some(bot)).await;
    harness.start_for(&key, first, bot).await;
    complete(&harness, &key, first, "codex", TOKEN_B).await;
    assert_eq!(harness.default_ai().await, switched);
    assert_eq!(default_changes(&harness.events().await).len(), 1);
    assert_eq!(
        effective(&harness, &key, bot).await,
        automatic(Some("codex"))
    );
    harness.assert_nothing_stored().await;
    harness.stop().await;
}

#[tokio::test]
async fn simultaneous_first_sign_ins_switch_once() {
    let harness = Harness::start().await;
    let key = harness.pair(Kind::Device).await;
    let device = harness.device_id(&key).await;
    let bot = harness.add_bot(&key, "Main").await;
    let codex = harness.account(&key, "codex", "ChatGPT 1").await;
    let claude = harness.account(&key, "claude", "Claude 1").await;
    harness.start_for(&key, codex, bot).await;
    harness.start_for(&key, claude, bot).await;

    tokio::join!(
        complete(&harness, &key, codex, "codex", TOKEN_A),
        complete(&harness, &key, claude, "claude", TOKEN_A),
    );
    let (default, writer) = harness.default_ai().await.expect("a switched default");
    assert!(default == "codex" || default == "claude", "{default}");
    assert_eq!(writer, Some(device));
    assert_eq!(
        default_changes(&harness.events().await),
        [(device, 0, "ai.default".to_owned())],
        "only one sign-in is the first"
    );
    harness.stop().await;
}

#[tokio::test]
async fn choices_made_while_signing_in_win() {
    for bot_choice in [true, false] {
        let harness = Harness::start().await;
        let owner = harness.pair(Kind::Device).await;
        let other = harness.pair(Kind::Device).await;
        let bot = harness.add_bot(&owner, "Main").await;
        let account = harness.account(&owner, "codex", "ChatGPT 1").await;
        harness.start_for(&owner, account, bot).await;

        // The bot gets Claude, or the default becomes no provider on purpose.
        let chosen = if bot_choice {
            choose(&harness, &other, bot, automatic(Some("claude"))).await;
            automatic(Some("claude"))
        } else {
            set_default(&harness, harness.device_id(&other).await, Value::Null).await;
            automatic(None)
        };
        let default = harness.default_ai().await;
        let changes = default_changes(&harness.events().await);
        complete(&harness, &owner, account, "codex", TOKEN_A).await;
        assert_eq!(harness.default_ai().await, default, "bot: {bot_choice}");
        assert_eq!(
            default_changes(&harness.events().await),
            changes,
            "bot: {bot_choice}"
        );
        assert_eq!(effective(&harness, &owner, bot).await, chosen);
        harness.stop().await;
    }
}

#[tokio::test]
async fn failed_and_cancelled_logins_keep_the_chance() {
    let harness = Harness::start().await;
    let key = harness.pair(Kind::Device).await;
    let device = harness.device_id(&key).await;
    let bot = harness.add_bot(&key, "Main").await;
    let codex = harness.account(&key, "codex", "ChatGPT 1").await;
    let claude = harness.account(&key, "claude", "Claude 1").await;

    harness.start_for(&key, codex, bot).await;
    assert_eq!(harness.prompt(&key, codex, "cancel").await, ended("failed"));
    harness.start_for(&key, claude, bot).await;
    let submitted = harness.submit(&key, claude, "wrong-code").await;
    assert_eq!(submitted.status, 200, "{}", submitted.body);
    assert_eq!(harness.finished(&key, claude).await, ended("failed"));
    harness.start_for(&key, codex, bot).await;
    harness.approve(codex, "deny").await;
    assert_eq!(harness.finished(&key, codex).await, ended("failed"));
    assert_eq!(harness.prompt(&key, codex, "check").await, ended("failed"));
    assert_eq!(harness.default_ai().await, None);
    assert!(default_changes(&harness.events().await).is_empty());

    // The login after the failed attempts is the first sign-in.
    harness.start_for(&key, codex, bot).await;
    complete(&harness, &key, codex, "codex", TOKEN_A).await;
    assert_eq!(
        harness.default_ai().await,
        Some((json!("codex"), Some(device)))
    );
    assert_eq!(
        default_changes(&harness.events().await),
        [(device, 0, "ai.default".to_owned())]
    );
    harness.assert_nothing_stored().await;
    harness.stop().await;
}

#[tokio::test]
async fn a_status_check_never_switches_and_uses_up_the_chance() {
    let harness = Harness::start().await;
    let key = harness.pair(Kind::Device).await;
    let bot = harness.add_bot(&key, "Main").await;
    let account = harness.account(&key, "codex", "ChatGPT 1").await;
    signed_in_on_disk(&harness, account, TOKEN_A).await;

    assert_eq!(harness.prompt(&key, account, "check").await, ended("done"));
    assert_eq!(harness.default_ai().await, None);
    sign_in(&harness, &key, "claude", Some(bot)).await;
    assert_eq!(harness.default_ai().await, None);
    assert!(default_changes(&harness.events().await).is_empty());
    assert_eq!(effective(&harness, &key, bot).await, automatic(None));
    harness.stop().await;
}

#[tokio::test]
async fn an_upgraded_engine_switches_only_without_an_earlier_sign_in() {
    // An account last seen signed in before the upgrade used up the
    // chance; one that only ever failed did not.
    for (status, switches) in [
        ("signed_in", false),
        ("signed_out", true),
        ("unknown", true),
    ] {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        db::migrator()
            .run_to(BEFORE_FIRST_SIGN_IN, pool.raw())
            .await
            .expect("migrate to the release before tracked sign-ins");
        let old: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.ai_accounts (provider, label, dir, status, last_check) \
             VALUES ('codex', 'Old', '0123456789abcdef0123456789abcdef', $1, \
                     CASE WHEN $1 = 'unknown' THEN NULL ELSE now() END) RETURNING id",
        )
        .bind(status)
        .fetch_one(&pool)
        .await
        .expect("an account from before the upgrade");
        db::migrate(&pool).await.expect("upgrade");
        let harness = Harness::serve(db, pool).await;
        let key = harness.pair(Kind::Device).await;
        let device = harness.device_id(&key).await;
        let bot = harness.add_bot(&key, "Main").await;
        signed_in_on_disk(&harness, old, TOKEN_A).await;
        let dir = harness.profile_dir(old).await;

        // Its login data predates the upgrade and survives a cancelled
        // login.
        harness.start_for(&key, old, bot).await;
        assert_eq!(harness.prompt(&key, old, "cancel").await, ended("failed"));
        assert!(
            fs::read_to_string(dir.join("auth.json"))
                .expect("the old login stays")
                .contains(TOKEN_A),
            "{status}"
        );

        sign_in(&harness, &key, "claude", Some(bot)).await;
        let (default, changes) = if switches {
            (
                Some((json!("claude"), Some(device))),
                vec![(device, 0, "ai.default".to_owned())],
            )
        } else {
            (None, Vec::new())
        };
        assert_eq!(harness.default_ai().await, default, "{status}");
        assert_eq!(
            default_changes(&harness.events().await),
            changes,
            "{status}"
        );
        harness.stop().await;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Legacy {
    /// `echo` as seeded, never written by a device.
    SeededDefault,
    /// A device stored `echo` as the default.
    ExplicitDefault,
    /// The bot chose `echo` itself; the default is the untouched seed.
    BotChoice,
}

#[tokio::test]
async fn upgraded_echo_choices_keep_their_meaning_for_the_first_sign_in() {
    for legacy in [
        Legacy::SeededDefault,
        Legacy::ExplicitDefault,
        Legacy::BotChoice,
    ] {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        db::migrator()
            .run_to(BEFORE_NO_ECHO, pool.raw())
            .await
            .expect("migrate to the release with echo");
        let old: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', $1) RETURNING id",
        )
        .bind(vec![7_u8; 32])
        .fetch_one(&pool)
        .await
        .expect("a device from before the upgrade");
        let mut bots = Vec::with_capacity(2);
        for name in ["Echo", "Kept"] {
            let bot: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
            )
            .bind(name)
            .bind(old)
            .fetch_one(&pool)
            .await
            .expect("a bot from before the upgrade");
            bots.push(bot);
        }
        let (echo_bot, kept_bot) = (bots[0], bots[1]);
        let writer = (legacy == Legacy::ExplicitDefault).then_some(old);
        store_legacy(&pool, "ai.default", json!("echo"), writer).await;
        store_legacy(
            &pool,
            &bot_key(kept_bot),
            json!({ "provider": "claude", "model": "", "accounts": [] }),
            Some(old),
        )
        .await;
        if legacy == Legacy::BotChoice {
            store_legacy(
                &pool,
                &bot_key(echo_bot),
                json!({ "provider": "echo", "model": "", "accounts": [] }),
                Some(old),
            )
            .await;
        }
        db::migrate(&pool).await.expect("upgrade");
        let harness = Harness::serve(db, pool).await;
        let key = harness.pair(Kind::Device).await;
        let device = harness.device_id(&key).await;
        assert_eq!(
            harness.default_ai().await,
            Some((Value::Null, writer)),
            "{legacy:?}"
        );
        assert_eq!(effective(&harness, &key, echo_bot).await, automatic(None));
        assert_eq!(
            effective(&harness, &key, kept_bot).await,
            automatic(Some("claude"))
        );
        assert!(default_changes(&harness.events().await).is_empty());

        sign_in(&harness, &key, "codex", Some(echo_bot)).await;
        if legacy == Legacy::SeededDefault {
            assert_eq!(
                harness.default_ai().await,
                Some((json!("codex"), Some(device)))
            );
            assert_eq!(
                default_changes(&harness.events().await),
                [(device, 0, "ai.default".to_owned())]
            );
            assert_eq!(
                effective(&harness, &key, echo_bot).await,
                automatic(Some("codex"))
            );
        } else {
            assert_eq!(
                harness.default_ai().await,
                Some((Value::Null, writer)),
                "{legacy:?}"
            );
            assert!(
                default_changes(&harness.events().await).is_empty(),
                "{legacy:?}"
            );
            assert_eq!(
                effective(&harness, &key, echo_bot).await,
                automatic(None),
                "{legacy:?}"
            );
        }
        assert_eq!(
            effective(&harness, &key, kept_bot).await,
            automatic(Some("claude"))
        );
        harness.stop().await;
    }
}

#[tokio::test]
async fn renaming_follows_the_rules_of_creating() {
    const SHAPED: &str = "ghp_0123456789abcdefghijABCDEFGHIJ012345";
    let harness = Harness::start().await;
    let key = harness.pair(Kind::Device).await;
    let node = harness.pair(Kind::Node).await;
    let revoked = harness.pair(Kind::Device).await;
    harness
        .auth
        .revoke(harness.device_id(&revoked).await)
        .await
        .expect("revoke a device");
    let account = harness.account(&key, "codex", "ChatGPT 1").await;
    let other = harness.account(&key, "claude", "Claude 1").await;
    let shared = &harness;
    let rename = move |key: String, body: Value| async move {
        shared.post(&key, "/api/ai/rename", &body.to_string()).await
    };
    let events = harness.events().await.len();

    let renamed = rename(
        key.clone(),
        json!({ "account_id": account, "label": "  Work laptop_2.b-c " }),
    )
    .await;
    renamed.assert_json(200, r#"{"ok":true}"#);
    assert_eq!(
        harness.listed(&key, account).await["label"],
        "Work laptop_2.b-c"
    );

    for body in [
        json!({ "account_id": account, "label": "" }),
        json!({ "account_id": account, "label": "   " }),
        json!({ "account_id": account, "label": "x".repeat(49) }),
        json!({ "account_id": account, "label": "../escape" }),
        json!({ "account_id": account, "label": "tab\there" }),
        json!({ "account_id": account, "label": "Café" }),
        json!({ "account_id": account, "label": SHAPED }),
        json!({ "account_id": account, "label": 7 }),
        json!({ "account_id": account }),
        json!({ "account_id": account, "label": "Home", "provider": "claude" }),
        json!({ "account_id": 0, "label": "Home" }),
        json!({ "account_id": -1, "label": "Home" }),
        json!({ "account_id": other + 1000, "label": "Home" }),
        json!({ "account_id": "1", "label": "Home" }),
        json!({ "label": "Home" }),
    ] {
        let response = rename(key.clone(), body.clone()).await;
        assert_eq!(response.status, 400, "{body}: {}", response.body);
    }
    for (caller, status) in [(&node, 403), (&revoked, 401)] {
        let response = rename(
            caller.clone(),
            json!({ "account_id": account, "label": "Home" }),
        )
        .await;
        assert_eq!(response.status, status, "{}", response.body);
    }
    let anonymous = support::request_with_body(
        harness.addr(),
        "POST",
        "/api/ai/rename",
        &[JSON],
        &json!({ "account_id": account, "label": "Home" }).to_string(),
    )
    .await;
    assert_eq!(anonymous.status, 401);
    assert_eq!(
        harness.listed(&key, account).await["label"],
        "Work laptop_2.b-c"
    );
    assert_eq!(harness.listed(&key, other).await["label"], "Claude 1");

    // A running login keeps going; only the name changes.
    let started = harness.prompt(&key, account, "start").await;
    rename(
        key.clone(),
        json!({ "account_id": account, "label": "Home" }),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
    assert_eq!(harness.prompt(&key, account, "poll").await, started);
    assert_eq!(harness.listed(&key, account).await["label"], "Home");
    assert_eq!(
        harness.events().await.len(),
        events,
        "renaming adds no event"
    );
    fakes::assert_no_secret(&harness.pool, &[], &[SHAPED]).await;
    harness.stop().await;
}

/// The real engine process started with an empty `CROFFLE_AI`, so without
/// a provider: connecting Codex for the active bot switches the default
/// once, a cancelled Claude Code login leaves no profile behind, and
/// renaming works; no table, event, log line, or stderr output ever holds
/// a fake token, sign-in link, or code.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn connecting_over_the_engine_process_never_leaks() {
    let db = TestDb::create().await;
    let (url, password) = db.url_with_password();
    let fakes = Fakes::new();
    fakes.install();
    let (path, home) = (fakes.path(), fakes.home().display().to_string());
    let engine = crate::support::engine::EngineProcess::start(
        &url,
        &[
            ("PATH", path.as_str()),
            ("CROFFLE_AI_HOME", home.as_str()),
            ("CROFFLE_AI", ""),
        ],
    )
    .await;
    let addr = engine.addr;
    let pool = db.pool().await;
    let auth = Auth::new(pool.clone());
    let token = auth.issue(Kind::Device).await.expect("issue pairing token");
    let device = auth
        .redeem(
            &token,
            Kind::Device,
            std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
        )
        .await
        .expect("redeem pairing token");
    let bearer = format!("Authorization: Bearer {}", device.key);
    let post = |path: &'static str, body: Value| {
        let bearer = bearer.clone();
        async move {
            let response =
                support::request_with_body(addr, "POST", path, &[JSON, &bearer], &body.to_string())
                    .await;
            let value = serde_json::from_str::<Value>(&response.body).unwrap_or(Value::Null);
            (response.status, value)
        }
    };
    let post = &post;
    let poll = move |account: i64, ready: fn(&Value) -> bool| async move {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let (status, prompt) = post(
                "/api/ai/login",
                json!({ "account_id": account, "action": "poll" }),
            )
            .await;
            assert_eq!(status, 200, "{prompt}");
            if ready(&prompt) {
                return prompt;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "login not ready: {prompt}"
            );
            tokio::time::sleep(POLL).await;
        }
    };
    let session = support::create_bot(addr, &device.key, "Main").await;
    let bots = support::request(addr, "GET", "/api/bots", &[&bearer]).await;
    let bots: Value = serde_json::from_str(&bots.body).expect("bot list");
    assert_eq!(bots[0]["session_id"], session);
    let bot = bots[0]["id"].as_i64().expect("bot ID");
    let account = move |provider: &'static str, label: &'static str| async move {
        let (status, body) = post(
            "/api/ai/accounts",
            json!({ "provider": provider, "label": label }),
        )
        .await;
        assert_eq!(status, 201, "{body}");
        body["id"].as_i64().expect("account ID")
    };

    // Codex, connected for the active bot.
    let codex = account("codex", "ChatGPT 1").await;
    let (status, prompt) = post(
        "/api/ai/login",
        json!({ "account_id": codex, "action": "start", "bot_id": bot }),
    )
    .await;
    assert_eq!(status, 200, "{prompt}");
    let prompt = poll(codex, |prompt| prompt["code"].is_string()).await;
    assert_eq!(
        (&prompt["url"], &prompt["code"]),
        (&json!(CODEX_URL), &json!(CODEX_CODE))
    );
    fakes.grant(TOKEN_A);
    assert_eq!(
        poll(codex, |prompt| prompt["phase"] != "waiting").await,
        ended("done")
    );
    let default: (Value, Option<i64>) =
        sqlx::query_as("SELECT value, updated_by FROM croffle.settings WHERE key = 'ai.default'")
            .fetch_one(&pool)
            .await
            .expect("the default");
    assert_eq!(default, (json!("codex"), Some(device.id)));
    let events = Events::new(pool.clone())
        .page(0)
        .await
        .expect("read events");
    assert_eq!(
        default_changes(&events),
        [(device.id, 0, "ai.default".to_owned())]
    );

    // Claude Code, abandoned: its fresh profile is gone when cancel answers.
    let claude = account("claude", "Claude 1").await;
    let dir: String = sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1")
        .bind(claude)
        .fetch_one(&pool)
        .await
        .expect("profile directory name");
    let (status, _) = post(
        "/api/ai/login",
        json!({ "account_id": claude, "action": "start", "bot_id": bot }),
    )
    .await;
    assert_eq!(status, 200);
    let prompt = poll(claude, |prompt| prompt["url"].is_string()).await;
    assert_eq!(prompt["url"], CLAUDE_URL);
    assert!(fakes.home().join(&dir).exists());
    let (status, cancelled) = post(
        "/api/ai/login",
        json!({ "account_id": claude, "action": "cancel" }),
    )
    .await;
    assert_eq!((status, cancelled), (200, ended("failed")));
    assert!(!fakes.home().join(&dir).exists(), "no profile left behind");

    let (status, renamed) = post(
        "/api/ai/rename",
        json!({ "account_id": codex, "label": "Work" }),
    )
    .await;
    assert_eq!((status, renamed), (200, json!({ "ok": true })));

    let (output, mut log) = engine.stop().await;
    log.extend(
        String::from_utf8_lossy(&output.stderr)
            .lines()
            .map(str::to_owned),
    );
    assert!(output.status.success(), "{output:?}");
    for line in &log {
        assert!(!line.contains(&password), "password logged");
    }
    fakes::assert_no_secret(
        &pool,
        &log,
        &[
            TOKEN_A,
            CODEX_URL,
            CODEX_CODE,
            CLAUDE_URL,
            CLAUDE_STATE,
            CLAUDE_CODE,
            "auth.openai.com",
            "claude.com/cai",
        ],
    )
    .await;
    pool.close().await;
    db.drop_database().await;
}
