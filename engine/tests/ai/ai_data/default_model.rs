//! Setting a bot's default model while nothing answers it: `POST
//! /api/ai/settings` with `expected_steps` and `default_model`. The choice
//! goes first, every saved step stays behind it, and the answer is the
//! order as saved. A stale order, a working model, or an account that is
//! not signed in is never written over, also when two devices choose at
//! once or a sign-in or sign-out ends meanwhile.

use std::time::Duration;

use croffle_engine::ai::data::{self, Provider};
use croffle_engine::db::PgPool;
use croffle_engine::settings;
use serde_json::{Value, json};

use super::{Engine, JSON, PLAIN, SWIFT, attempts, body, bot_entry, step, tunings, unbound};
use crate::fakes::TOKEN_A;
use crate::support::{self, RawResponse};

const SETTINGS: &str = "/api/ai/settings";

/// The body that puts `choice` before the `shown` steps.
fn choosing(bot: i64, shown: &Value, choice: &Value) -> Value {
    json!({ "bot_id": bot, "expected_steps": shown, "default_model": choice })
}

/// The body that puts `model` of `account` before the `shown` steps.
fn request(bot: i64, shown: &Value, account: i64, model: &str) -> String {
    let choice = json!({ "account_id": account, "model": model });
    choosing(bot, shown, &choice).to_string()
}

/// A Codex step with a low effort, in Fast mode or not.
fn swift(account: Option<i64>, fast: bool) -> Value {
    let mut step = step("codex", account, SWIFT.id);
    step["effort"] = json!("low");
    if fast {
        step["fast"] = json!(true);
    }
    step
}

/// The steps `GET /api/ai` lists for `bot`.
async fn listed(engine: &Engine, bot: i64) -> Value {
    bot_entry(&engine.get().await, bot)["steps"].clone()
}

/// Records whether `account` is signed in, as a status check would.
async fn mark(engine: &Engine, account: i64, signed_in: bool) {
    data::checked(&engine.pool, account, signed_in, None)
        .await
        .expect("record the login status");
}

/// Makes `model` of `account` the default of `bot`, which shows the steps
/// `shown`: the answer and the listing are both `saved`, announced once.
async fn saves(
    engine: &Engine,
    bot: i64,
    shown: &Value,
    (account, model): (i64, &str),
    saved: &Value,
) {
    let changes = engine.changes(Some(bot)).await;
    let response = engine
        .post(SETTINGS, &request(bot, shown, account, model))
        .await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(body(&response), json!({ "ok": true, "steps": saved }));
    assert_eq!(listed(engine, bot).await, *saved);
    assert_eq!(engine.changes(Some(bot)).await, changes + 1);
}

fn refused(response: &RawResponse, status: u16, error: &str, why: &str) {
    assert_eq!(response.status, status, "{why}: {response:?}");
    assert_eq!(body(response), json!({ "error": error }), "{why}");
}

/// Returns once `count` database sessions wait for a lock.
async fn blocked(pool: &PgPool, count: i64) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(pool)
            .await
            .expect("read waiting sessions");
            if waiting == count {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the requests wait for the lock");
}

#[tokio::test]
async fn a_default_goes_first_and_keeps_the_saved_steps() {
    let engine = Engine::start().await;
    let fresh = engine.add_bot("Fresh").await;
    let claude = engine.add_account("claude", "Claude").await;
    mark(&engine, claude, true).await;

    // The unbound step is replaced, and so is an automatic step without
    // any account. Neither asks the CLI, which has no login on disk here.
    let first = json!([step("claude", Some(claude), "")]);
    saves(&engine, fresh, &json!([unbound()]), (claude, ""), &first).await;
    let nobody = engine.add_bot("Nobody").await;
    let automatic = json!([step("codex", None, "gpt-5.1")]);
    let response = engine.choose(nobody, automatic.clone()).await;
    assert_eq!(response.status, 200, "{response:?}");
    let named = json!([step("claude", Some(claude), "opus")]);
    saves(&engine, nobody, &automatic, (claude, "opus"), &named).await;

    // A bot without a choice of its own shows the engine's default, whose
    // accounts follow by ID, checked or not.
    data::seed(&engine.pool, "codex").await.expect("seed");
    let work = engine.add_account("codex", "Work").await;
    let home = engine.add_account("codex", "Home").await;
    let follower = engine.add_bot("Follower").await;
    let saved = json!([
        step("claude", Some(claude), "opus"),
        step("codex", Some(work), ""),
        step("codex", Some(home), ""),
    ]);
    let shown = json!([step("codex", None, "")]);
    saves(&engine, follower, &shown, (claude, "opus"), &saved).await;
    assert_eq!(
        attempts(&engine.pool, follower).await,
        [
            (claude, Provider::Claude, "opus".to_owned(), 0),
            (work, Provider::Codex, String::new(), 1),
            (home, Provider::Codex, String::new(), 2),
        ]
    );

    // An automatic step keeps its model and effort for each account, but
    // not Fast mode; steps that name their account stay as they were.
    let everyone = engine.add_bot("Everyone").await;
    let ordered = engine.add_bot("Ordered").await;
    let every = json!([swift(None, true)]);
    let order = json!([
        step("codex", Some(home), ""),
        swift(Some(work), true),
        step("codex", Some(work), PLAIN.id),
    ]);
    engine.sign_in(work, "codex", TOKEN_A).await;
    engine.fakes.models("codex", TOKEN_A, &[&[PLAIN, SWIFT]]);
    for (bot, steps) in [(everyone, &every), (ordered, &order)] {
        let response = engine.choose(bot, steps.clone()).await;
        assert_eq!(response.status, 200, "{response:?}");
    }
    mark(&engine, work, false).await;
    let saved = json!([
        step("claude", Some(claude), ""),
        swift(Some(work), false),
        swift(Some(home), false),
    ]);
    saves(&engine, everyone, &every, (claude, ""), &saved).await;
    let low = Some("low".to_owned());
    assert_eq!(
        tunings(&engine.pool, everyone).await,
        [(None, false), (low.clone(), false), (low, false)]
    );
    let saved = json!([
        step("claude", Some(claude), ""),
        step("codex", Some(home), ""),
        swift(Some(work), true),
        step("codex", Some(work), PLAIN.id),
    ]);
    saves(&engine, ordered, &order, (claude, ""), &saved).await;

    // The longest order that has room for one more step fits the body, and
    // a full one is refused whole.
    let model_digits = croffle_proto::MAX_MODEL_BYTES - 1;
    let effort_digits = croffle_proto::MAX_EFFORT_BYTES - 1;
    let mut longest: Vec<Value> = (1..settings::MAX_STEPS)
        .map(|n| {
            let mut step = step("codex", Some(work), &format!("m{n:0>model_digits$}"));
            step["effort"] = json!(format!("e{n:0>effort_digits$}"));
            step
        })
        .collect();
    let shown = json!(longest);
    let response = engine.choose(fresh, shown.clone()).await;
    assert_eq!(response.status, 200, "{response:?}");
    longest.insert(0, step("claude", Some(claude), ""));
    let full = json!(longest);
    saves(&engine, fresh, &shown, (claude, ""), &full).await;
    mark(&engine, claude, false).await;
    let spare = engine.add_account("claude", "Spare").await;
    mark(&engine, spare, true).await;
    let changes = engine.changes(None).await;
    let response = engine
        .post(SETTINGS, &request(fresh, &full, spare, ""))
        .await;
    refused(&response, 400, "invalid", "one step too many");
    assert_eq!(listed(&engine, fresh).await, full);
    assert_eq!(engine.changes(None).await, changes);

    engine.finish().await;
}

#[tokio::test]
async fn a_refused_default_changes_nothing() {
    let engine = Engine::start().await;
    let plain = engine.add_bot("Plain").await;
    let ready = engine.add_account("claude", "Ready").await;
    let spare = engine.add_account("claude", "Spare").await;
    let out = engine.add_account("codex", "Out").await;
    let unchecked = engine.add_account("codex", "Unchecked").await;
    mark(&engine, ready, true).await;
    mark(&engine, spare, true).await;
    mark(&engine, out, false).await;

    let idle = engine.add_bot("Idle").await;
    let working = engine.add_bot("Working").await;
    let automatic = engine.add_bot("Automatic").await;
    let first = step("codex", Some(out), "m");
    let second = step("codex", Some(unchecked), "");
    let kept = json!([first, second]);
    let answering = json!([first, step("claude", Some(ready), "opus")]);
    let every = json!([step("claude", None, "")]);
    for (bot, steps) in [(idle, &kept), (working, &answering), (automatic, &every)] {
        let response = engine.choose(bot, steps.clone()).await;
        assert_eq!(response.status, 200, "{response:?}");
    }
    let bots = engine.get().await["bots"].clone();
    let changes = engine.changes(None).await;

    let mut leveled = kept.clone();
    leveled[0]["effort"] = json!("low");
    let codex = json!([step("codex", None, "")]);
    for (why, request) in [
        // Not the steps the bot has now.
        ("unbound", request(idle, &json!([unbound()]), ready, "")),
        (
            "reordered",
            request(idle, &json!([second, first]), ready, ""),
        ),
        ("shorter", request(idle, &json!([first]), ready, "")),
        ("other effort", request(idle, &leveled, ready, "")),
        ("other default", request(plain, &codex, ready, "")),
        // Accounts not known to be signed in.
        ("signed out", request(idle, &kept, out, "")),
        ("unchecked", request(idle, &kept, unchecked, "other")),
        // A model that works already, as a fallback or for every account,
        // also when it is the choice itself.
        ("fallback", request(working, &answering, spare, "")),
        ("same account", request(working, &answering, ready, "")),
        ("same choice", request(working, &answering, ready, "opus")),
        ("every account", request(automatic, &every, spare, "opus")),
    ] {
        let response = engine.post(SETTINGS, &request).await;
        refused(&response, 409, "conflict", why);
    }

    let choice = json!({ "account_id": ready, "model": "" });
    let fake_key = format!("sk-{}-{}", "proj", "Ab1".repeat(14));
    let mut invalid = vec![
        // Exactly one of the two bodies, whole and without extras.
        json!({ "bot_id": idle, "expected_steps": kept }),
        json!({ "bot_id": idle, "default_model": choice }),
        json!({ "bot_id": idle, "steps": kept, "default_model": choice }),
        json!({ "bot_id": idle, "steps": kept, "expected_steps": kept }),
        json!({ "bot_id": idle, "steps": kept, "expected_steps": kept, "default_model": choice }),
        json!({ "bot_id": idle, "steps": null, "expected_steps": kept, "default_model": choice }),
        json!({ "bot_id": idle, "expected_steps": kept, "default_model": choice, "extra": 1 }),
        json!({ "expected_steps": kept, "default_model": choice }),
        // Bots that do not exist.
        json!({ "bot_id": 0, "expected_steps": [unbound()], "default_model": choice }),
        json!({ "bot_id": 999_999, "expected_steps": [unbound()], "default_model": choice }),
        // Expected steps that no bot can have.
        choosing(idle, &Value::Null, &choice),
        choosing(idle, &json!([]), &choice),
        choosing(idle, &json!([first, first]), &choice),
        choosing(idle, &json!([first, unbound()]), &choice),
        choosing(
            idle,
            &json!([{ "provider": "codex", "model": "" }]),
            &choice,
        ),
    ];
    // Choices without one existing account and a well-formed model.
    invalid.extend(
        [
            Value::Null,
            json!([ready, ""]),
            json!({ "account_id": ready }),
            json!({ "model": "" }),
            json!({ "account_id": null, "model": "" }),
            json!({ "account_id": 0, "model": "" }),
            json!({ "account_id": 999_999, "model": "" }),
            json!({ "account_id": ready, "model": null }),
            json!({ "account_id": ready, "model": "a b" }),
            json!({ "account_id": ready, "model": "-opus" }),
            json!({ "account_id": ready, "model": fake_key }),
            json!({ "account_id": ready, "model": "opus", "effort": "low" }),
            json!({ "account_id": ready, "model": "opus", "provider": "claude" }),
        ]
        .iter()
        .map(|choice| choosing(idle, &kept, choice)),
    );
    let mut invalid: Vec<String> = invalid.iter().map(Value::to_string).collect();
    // A field given twice, though with the same value.
    let valid = request(idle, &kept, ready, "");
    for field in [
        format!(r#""bot_id":{idle}"#),
        format!(r#""expected_steps":{kept}"#),
        format!(r#""default_model":{choice}"#),
        format!(r#""account_id":{ready}"#),
    ] {
        let twice = valid.replace(&field, &format!("{field},{field}"));
        assert_ne!(twice, valid, "{field}");
        invalid.push(twice);
    }
    for request in &invalid {
        let response = engine.post(SETTINGS, request).await;
        refused(&response, 400, "invalid", request);
    }

    let response =
        support::request_with_body(engine.addr(), "POST", SETTINGS, &[JSON], &valid).await;
    refused(&response, 401, "unauthorized", "no device key");
    assert_eq!(engine.get().await["bots"], bots);
    assert_eq!(engine.changes(None).await, changes);

    // The request all of these vary is itself accepted.
    let saved = json!([step("claude", Some(ready), ""), first, second]);
    saves(&engine, idle, &kept, (ready, ""), &saved).await;

    engine.finish().await;
}

#[tokio::test]
async fn only_one_of_two_devices_sets_the_default() {
    let engine = Engine::start().await;
    let pool = &engine.pool;
    let bot = engine.add_bot("Main").await;
    let old = engine.add_account("codex", "Old").await;
    let one = engine.add_account("claude", "One").await;
    let two = engine.add_account("claude", "Two").await;
    mark(&engine, one, true).await;
    mark(&engine, two, true).await;
    let kept = step("codex", Some(old), "gpt-5.1");
    let shown = json!([kept]);
    let response = engine.choose(bot, shown.clone()).await;
    assert_eq!(response.status, 200, "{response:?}");
    let changes = engine.changes(Some(bot)).await;

    // Both requests are under way before either may write.
    let other = engine.pair().await;
    let keys = [&engine.key, &other].map(|key| format!("Authorization: Bearer {key}"));
    let requests = [
        request(bot, &shown, one, "opus"),
        request(bot, &shown, two, ""),
    ];
    let send = |n: usize| {
        let headers = [JSON, keys[n].as_str()];
        let request = requests[n].as_str();
        let addr = engine.addr();
        async move { support::request_with_body(addr, "POST", SETTINGS, &headers, request).await }
    };
    let mut held = pool.begin().await.expect("begin");
    settings::lock_ai(&mut held).await.expect("lock");
    let (first, second, ()) = tokio::join!(send(0), send(1), async {
        blocked(pool, 2).await;
        held.commit().await.expect("release the lock");
    });

    let (won, lost, account, model) = if first.status == 200 {
        (first, second, one, "opus")
    } else {
        (second, first, two, "")
    };
    assert_eq!(won.status, 200, "{won:?}");
    let saved = json!([step("claude", Some(account), model), kept]);
    assert_eq!(body(&won), json!({ "ok": true, "steps": saved }));
    refused(&lost, 409, "conflict", "the later device");
    assert_eq!(listed(&engine, bot).await, saved);
    assert_eq!(engine.changes(Some(bot)).await, changes + 1);

    // Nor does the later device replace it once it shows the new order.
    let later = if account == one { two } else { one };
    let response = engine
        .post(SETTINGS, &request(bot, &saved, later, ""))
        .await;
    refused(&response, 409, "conflict", "a working default");
    assert_eq!(listed(&engine, bot).await, saved);

    engine.finish().await;
}

#[tokio::test]
async fn a_default_waits_for_a_sign_in_or_sign_out_under_way() {
    let engine = Engine::start().await;
    let pool = &engine.pool;
    let named = engine.add_bot("Named").await;
    let every = engine.add_bot("Every").await;
    let old = engine.add_account("codex", "Old").await;
    let chosen = engine.add_account("claude", "Chosen").await;
    mark(&engine, chosen, true).await;
    let kept = step("codex", Some(old), "");
    let orders = [
        (named, json!([kept])),
        (every, json!([step("codex", None, "")])),
    ];

    for (bot, shown) in &orders {
        let response = engine.choose(*bot, shown.clone()).await;
        assert_eq!(response.status, 200, "{response:?}");
        let request = request(*bot, shown, chosen, "");
        for (account, status) in [(old, "signed_in"), (chosen, "signed_out")] {
            let mut change = pool.begin().await.expect("begin");
            sqlx::query(
                "UPDATE croffle.ai_accounts SET status = $2, last_check = now() WHERE id = $1",
            )
            .bind(account)
            .bind(status)
            .execute(&mut *change)
            .await
            .expect("change the login status");
            let (response, ()) = tokio::join!(engine.post(SETTINGS, &request), async {
                blocked(pool, 1).await;
                change.commit().await.expect("commit the login status");
            });
            refused(&response, 409, "conflict", status);
            assert_eq!(listed(&engine, *bot).await, *shown);
            mark(&engine, old, false).await;
            mark(&engine, chosen, true).await;
        }
        let saved = json!([step("claude", Some(chosen), ""), kept]);
        saves(&engine, *bot, shown, (chosen, ""), &saved).await;
    }

    engine.finish().await;
}
