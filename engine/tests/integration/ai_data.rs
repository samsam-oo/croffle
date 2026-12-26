//! AI accounts and per-bot AI choices over real TCP: metadata-only
//! accounts, strict validation, ordered account and model steps across
//! providers, the unbound Auto step of a bot without an account, Fast mode
//! saved only for models the account's CLI reports it for, login status,
//! per-account provider sessions, and removal that erases the profile
//! directory before the metadata and drops every step of the account,
//! leaving the unbound Auto step when nothing else remains. Also the
//! engine-wide helper: its stored choice, and its one-shot runs, which use
//! exactly the chosen account or, on Automatic, Luna first. And bots
//! created with an account and model, stored together or not at all.
//! Setting a default model from a chat is in `ai_data/default_model.rs`.

use std::net::SocketAddr;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use croffle_engine::Fault;
use croffle_engine::ai::Ai;
use croffle_engine::ai::data::{self, Provider};
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::db;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::fakes::{Fakes, Model, TOKEN_A, TOKEN_B};
use crate::support::{self, RawResponse, TestDb, TestServer};

mod default_model;

const JSON: &str = "Content-Type: application/json";

/// A migrated engine whose AI profiles live under the private root of
/// fake vendor CLIs, so a catalog probe never reaches a real one.
struct Engine {
    db: TestDb,
    pool: PgPool,
    server: TestServer,
    ai: Ai,
    root: PathBuf,
    fakes: Fakes,
    key: String,
}

impl Engine {
    async fn start() -> Self {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        db::migrate(&pool).await.expect("migrate test database");
        let fakes = Fakes::new();
        fakes.install();
        let root = fakes.home();
        let ai = Ai::new(root.clone()).with_bins(fakes.codex(), fakes.claude());
        let server = TestServer::serve(
            http::router(AppState::with_ai(pool.clone(), ai.clone())),
            IngressPolicy::default(),
        )
        .await;
        let mut engine = Self {
            db,
            pool,
            server,
            ai,
            root,
            fakes,
            key: String::new(),
        };
        engine.key = engine.pair().await;
        engine
    }

    fn addr(&self) -> SocketAddr {
        self.server.addr()
    }

    async fn pair(&self) -> String {
        let token = Auth::new(self.pool.clone())
            .issue(Kind::Device)
            .await
            .expect("issue a pairing token");
        let response = support::request_with_body(
            self.addr(),
            "POST",
            "/api/pair",
            &[JSON],
            &format!(r#"{{"token":"{token}","kind":"device"}}"#),
        )
        .await;
        assert_eq!(response.status, 200, "{response:?}");
        body(&response)["key"]
            .as_str()
            .expect("device key")
            .to_owned()
    }

    async fn get(&self) -> Value {
        let response = support::request(
            self.addr(),
            "GET",
            "/api/ai",
            &[&format!("Authorization: Bearer {}", self.key)],
        )
        .await;
        assert_eq!(response.status, 200, "{response:?}");
        body(&response)
    }

    async fn post(&self, target: &str, json: &str) -> RawResponse {
        support::request_with_body(
            self.addr(),
            "POST",
            target,
            &[JSON, &format!("Authorization: Bearer {}", self.key)],
            json,
        )
        .await
    }

    /// The default bot and its session, bootstrapped by `GET /api/bots`.
    async fn default_bot(&self) -> (i64, i64) {
        let response = support::request(
            self.addr(),
            "GET",
            "/api/bots",
            &[&format!("Authorization: Bearer {}", self.key)],
        )
        .await;
        assert_eq!(response.status, 200, "{response:?}");
        let bots = body(&response);
        (
            bots[0]["id"].as_i64().expect("bot id"),
            bots[0]["session_id"].as_i64().expect("session id"),
        )
    }

    async fn add_bot(&self, name: &str) -> i64 {
        let response = self
            .post("/api/bots", &json!({ "name": name }).to_string())
            .await;
        assert_eq!(response.status, 201, "{response:?}");
        let session = body(&response)["session_id"].as_i64().expect("session id");
        sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&self.pool)
            .await
            .expect("bot of the new session")
    }

    async fn add_account(&self, provider: &str, label: &str) -> i64 {
        let response = self
            .post(
                "/api/ai/accounts",
                &json!({ "provider": provider, "label": label }).to_string(),
            )
            .await;
        assert_eq!(response.status, 201, "{response:?}");
        let created = body(&response);
        assert_eq!(created.as_object().map(|fields| fields.len()), Some(1));
        created["id"].as_i64().expect("account id")
    }

    async fn choose(&self, bot: i64, steps: Value) -> RawResponse {
        self.post(
            "/api/ai/settings",
            &json!({ "bot_id": bot, "steps": steps }).to_string(),
        )
        .await
    }

    /// Counts the `settings_changed` events, of `bot` only if given.
    async fn changes(&self, bot: Option<i64>) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM croffle.events \
             WHERE kind = 'settings_changed' AND ($1::bigint IS NULL OR bot_id = $1)",
        )
        .bind(bot)
        .fetch_one(&self.pool)
        .await
        .expect("count settings events")
    }

    async fn remove(&self, account: i64) -> RawResponse {
        self.post(
            "/api/ai/remove",
            &json!({ "account_id": account }).to_string(),
        )
        .await
    }

    /// Signs `account` in on disk with `token` and records it signed in,
    /// as a finished login would, so its CLI reports its models.
    async fn sign_in(&self, account: i64, provider: &str, token: &str) {
        self.fakes
            .sign_in(provider, &self.dir(account).await, token);
        data::checked(&self.pool, account, true, None)
            .await
            .expect("signed in");
    }

    /// Erases the login of `account` behind the engine's back, as a revoked
    /// or signed-out CLI would.
    async fn sign_out(&self, account: i64, file: &str) {
        std::fs::remove_file(self.root.join(self.dir(account).await).join(file))
            .expect("remove the credential");
    }

    async fn helper(&self) -> Value {
        let response = support::request(
            self.addr(),
            "GET",
            "/api/ai/helper",
            &[&format!("Authorization: Bearer {}", self.key)],
        )
        .await;
        assert_eq!(response.status, 200, "{response:?}");
        body(&response)
    }

    async fn set_helper(&self, account: Option<i64>, model: &str) -> RawResponse {
        self.post(
            "/api/ai/helper",
            &json!({ "account_id": account, "model": model }).to_string(),
        )
        .await
    }

    async fn dir(&self, account: i64) -> String {
        sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1")
            .bind(account)
            .fetch_one(&self.pool)
            .await
            .expect("profile directory name")
    }

    /// Creates the private root and a profile directory holding a file, as
    /// a CLI login would.
    async fn fill_profile(&self, account: i64) -> PathBuf {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true).mode(0o700);
        let profile = self.root.join(self.dir(account).await);
        builder
            .create(profile.join("nested"))
            .expect("profile directory");
        std::fs::write(profile.join("nested").join("state.json"), b"{}").expect("profile file");
        profile
    }

    async fn finish(self) {
        self.server.stop().await;
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

fn body(response: &RawResponse) -> Value {
    assert_eq!(
        response.header("content-type"),
        Some("application/json"),
        "{response:?}"
    );
    serde_json::from_str(&response.body).expect("JSON body")
}

/// One step of a model order.
fn step(provider: &str, account: Option<i64>, model: &str) -> Value {
    json!({ "provider": provider, "account_id": account, "model": model })
}

/// The unbound Auto step: the one step of a bot that has no account yet.
fn unbound() -> Value {
    json!({ "provider": null, "account_id": null, "model": "" })
}

/// Synthetic models with and without Fast mode, as a fake CLI reports
/// them; their names and levels mean nothing to the engine.
const SWIFT: Model<'static> = Model {
    id: "fake-swift-2",
    label: "Fake Swift",
    efforts: &["low", "x2_deep-think"],
    fast: true,
    default: false,
};
const PLAIN: Model<'static> = Model {
    id: "fake-plain-1",
    label: "Fake Plain",
    efforts: &[],
    fast: false,
    default: true,
};

/// Every attempt `bot` makes, as (account, provider, model, step).
async fn attempts(pool: &PgPool, bot: i64) -> Vec<(i64, Provider, String, usize)> {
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

/// The effort and Fast mode of every attempt `bot` makes, in order.
async fn tunings(pool: &PgPool, bot: i64) -> Vec<(Option<String>, bool)> {
    data::choices(pool, bot)
        .await
        .expect("choices")
        .into_iter()
        .map(|attempt| (attempt.effort, attempt.fast))
        .collect()
}

fn bot_entry(listing: &Value, bot: i64) -> Value {
    listing["bots"]
        .as_array()
        .expect("bots")
        .iter()
        .find(|entry| entry["bot_id"] == bot)
        .cloned()
        .expect("every bot is listed")
}

fn is_empty_dir(path: &Path) -> bool {
    !std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_some())
}

#[tokio::test]
async fn accounts_and_choices_are_validated_metadata() {
    let engine = Engine::start().await;
    let addr = engine.addr();

    let response = support::request(addr, "GET", "/api/ai", &[]).await;
    assert_eq!(response.status, 401, "{response:?}");
    for target in ["/api/ai/accounts", "/api/ai/settings", "/api/ai/remove"] {
        let response = support::request_with_body(addr, "POST", target, &[JSON], "{}").await;
        assert_eq!(response.status, 401, "{target}: {response:?}");
    }

    let (bot, _) = engine.default_bot().await;
    assert_eq!(
        engine.get().await,
        json!({ "accounts": [], "bots": [{ "bot_id": bot, "steps": [unbound()] }] }),
        "a bot without a provider still has its one unbound step"
    );
    assert!(attempts(&engine.pool, bot).await.is_empty());

    // The removed provider is no seed; only the first valid seed counts,
    // and every bot without a choice inherits it as one automatic step.
    assert_eq!(data::seed(&engine.pool, "echo").await, Err(Fault::Invalid));
    data::seed(&engine.pool, "codex").await.expect("seed");
    data::seed(&engine.pool, "claude")
        .await
        .expect("second seed");
    let other = engine.add_bot("Other").await;
    let listing = engine.get().await;
    for id in [bot, other] {
        assert_eq!(
            bot_entry(&listing, id),
            json!({ "bot_id": id, "steps": [step("codex", None, "")] })
        );
    }

    let work = engine.add_account("codex", "  Work 1 ").await;
    let home = engine.add_account("codex", "home_2.b-c").await;
    let claude = engine.add_account("claude", "Claude").await;
    let listing = engine.get().await;
    assert_eq!(
        listing["accounts"],
        json!([
            { "id": work, "provider": "codex", "label": "Work 1", "status": "unknown",
              "last_check": null, "account_label": null },
            { "id": home, "provider": "codex", "label": "home_2.b-c", "status": "unknown",
              "last_check": null, "account_label": null },
            { "id": claude, "provider": "claude", "label": "Claude", "status": "unknown",
              "last_check": null, "account_label": null },
        ])
    );
    let dirs: Vec<String> = sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts ORDER BY id")
        .fetch_all(&engine.pool)
        .await
        .expect("directory names");
    assert_eq!(dirs.len(), 3);
    for dir in &dirs {
        assert!(
            dir.len() == 32 && dir.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "{dir}"
        );
    }
    assert!(dirs[0] != dirs[1] && dirs[1] != dirs[2] && dirs[0] != dirs[2]);
    assert!(
        is_empty_dir(&engine.root),
        "adding an account creates nothing"
    );

    // An automatic step is every account of its provider, oldest first,
    // all in that one step.
    assert_eq!(
        attempts(&engine.pool, bot).await,
        [
            (work, Provider::Codex, String::new(), 0),
            (home, Provider::Codex, String::new(), 0),
        ]
    );
    let profile = data::profile(&engine.pool, home).await.expect("profile");
    assert_eq!(
        (profile.id, profile.provider, profile.dir.as_str()),
        (home, Provider::Codex, dirs[1].as_str())
    );

    // Explicit steps are tried in the saved order, each with its own
    // model, across providers; the same account may come back with
    // another model.
    let steps = json!([
        step("codex", Some(home), "gpt-5.1:mini"),
        step("claude", Some(claude), "opus"),
        step("codex", Some(work), ""),
        step("codex", Some(home), "gpt-5.1"),
    ]);
    let response = engine.choose(bot, steps.clone()).await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(body(&response), json!({ "ok": true }));
    let chosen = [
        (home, Provider::Codex, "gpt-5.1:mini".to_owned(), 0),
        (claude, Provider::Claude, "opus".to_owned(), 1),
        (work, Provider::Codex, String::new(), 2),
        (home, Provider::Codex, "gpt-5.1".to_owned(), 3),
    ];
    assert_eq!(attempts(&engine.pool, bot).await, chosen);
    let listing = engine.get().await;
    assert_eq!(
        bot_entry(&listing, bot),
        json!({ "bot_id": bot, "steps": steps })
    );
    assert_eq!(
        bot_entry(&listing, other)["steps"],
        json!([step("codex", None, "")]),
        "bots differ"
    );
    assert_eq!(
        engine.changes(Some(bot)).await,
        1,
        "every device sees the change"
    );

    // The model of an automatic step applies to every account it expands to.
    let response = engine
        .choose(other, json!([step("codex", None, "gpt-5.1")]))
        .await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(
        attempts(&engine.pool, other).await,
        [
            (work, Provider::Codex, "gpt-5.1".to_owned(), 0),
            (home, Provider::Codex, "gpt-5.1".to_owned(), 0),
        ]
    );

    // Each step keeps its own effort and Fast mode, for every account of
    // an automatic step too; Auto and off are listed as they were saved
    // before either existed: omitted. Any well-formed effort is kept;
    // Fast mode is newly turned on only for a model the signed-in
    // account's CLI reports it for.
    engine.sign_in(home, "codex", TOKEN_A).await;
    engine.sign_in(work, "codex", TOKEN_B).await;
    engine.sign_in(claude, "claude", TOKEN_A).await;
    for (provider, token) in [("codex", TOKEN_A), ("codex", TOKEN_B), ("claude", TOKEN_A)] {
        engine.fakes.models(provider, token, &[&[PLAIN, SWIFT]]);
    }
    let tuned = json!([
        { "provider": "codex", "account_id": home, "model": SWIFT.id,
          "effort": "x2_deep-think", "fast": true },
        { "provider": "claude", "account_id": claude, "model": "fake-unlisted", "effort": "ultra" },
        { "provider": "claude", "account_id": claude, "model": SWIFT.id, "fast": true },
        { "provider": "codex", "account_id": work, "model": "", "effort": "none" },
        { "provider": "codex", "account_id": home, "model": PLAIN.id },
    ]);
    let response = engine.choose(other, tuned.clone()).await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(
        bot_entry(&engine.get().await, other),
        json!({ "bot_id": other, "steps": tuned })
    );
    assert_eq!(
        tunings(&engine.pool, other).await,
        [
            (Some("x2_deep-think".to_owned()), true),
            (Some("ultra".to_owned()), false),
            (None, true),
            (Some("none".to_owned()), false),
            (None, false),
        ]
    );
    let response = engine
        .choose(
            other,
            json!([{ "provider": "codex", "account_id": work, "model": PLAIN.id, "fast": false }]),
        )
        .await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(
        bot_entry(&engine.get().await, other)["steps"],
        json!([step("codex", Some(work), PLAIN.id)]),
        "Fast mode off is omitted"
    );
    let response = engine
        .choose(
            other,
            json!([{ "provider": "codex", "account_id": null, "model": SWIFT.id,
                     "effort": "low", "fast": true }]),
        )
        .await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(
        tunings(&engine.pool, other).await,
        [
            (Some("low".to_owned()), true),
            (Some("low".to_owned()), true)
        ]
    );

    // The unbound Auto step is a saved choice of no account, not the
    // default and never every account; an empty order is no choice.
    let response = engine.choose(other, json!([unbound()])).await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(
        bot_entry(&engine.get().await, other),
        json!({ "bot_id": other, "steps": [unbound()] })
    );
    assert!(attempts(&engine.pool, other).await.is_empty());
    let response = engine.choose(other, json!([])).await;
    assert_eq!(response.status, 400, "{response:?}");
    assert_eq!(
        bot_entry(&engine.get().await, other),
        json!({ "bot_id": other, "steps": [unbound()] }),
        "a bot always keeps a step"
    );
    let response = engine
        .choose(other, json!([step("claude", None, "")]))
        .await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(
        attempts(&engine.pool, other).await,
        [(claude, Provider::Claude, String::new(), 0)]
    );

    // The longest order, with the longest models and efforts, fits its
    // body bound.
    let model_digits = croffle_proto::MAX_MODEL_BYTES - 1;
    let effort_digits = croffle_proto::MAX_EFFORT_BYTES - 1;
    let longest = (0..512)
        .map(|n| {
            let mut step = step("claude", Some(claude), &format!("m{n:0>model_digits$}"));
            step["effort"] = json!(format!("e{n:0>effort_digits$}"));
            step
        })
        .collect::<Vec<_>>();
    let response = engine.choose(other, json!(longest)).await;
    assert_eq!(response.status, 200, "{response:?}");
    let tried = attempts(&engine.pool, other).await;
    assert_eq!(
        (tried.len(), tried[511].0, tried[511].3),
        (512, claude, 511)
    );
    assert_eq!(
        bot_entry(&engine.get().await, other)["steps"],
        json!(longest)
    );
    let response = engine
        .choose(other, json!([step("claude", None, "")]))
        .await;
    assert_eq!(response.status, 200, "{response:?}");

    // Refused choices keep every choice and the event log as they were.
    let events_before = engine.changes(None).await;
    let fake_key = format!("sk-{}-{}", "proj", "Ab1".repeat(14));
    // Well-formed as an effort, yet shaped like a provider key.
    let secret_effort = format!("sk-{}", "ab1".repeat(9));
    let long_effort = "e".repeat(croffle_proto::MAX_EFFORT_BYTES + 1);
    // One step of `work` (or `claude`) with an effort of `provider`.
    let effort = |provider: &str, effort: Value| {
        let account = if provider == "codex" { work } else { claude };
        json!({ "provider": provider, "account_id": account, "model": "m", "effort": effort })
    };
    let fast = |provider: &str, account: Option<i64>, model: &str, fast: Value| json!({ "provider": provider, "account_id": account, "model": model, "fast": fast });
    let mut invalid_choices = vec![
        // Accounts of another provider than the step names, in any step.
        json!({ "bot_id": bot, "steps": [step("codex", Some(claude), "")] }),
        json!({ "bot_id": bot, "steps": [step("claude", Some(work), "")] }),
        json!({ "bot_id": bot, "steps": [
            step("codex", Some(work), ""), step("codex", Some(claude), ""),
        ] }),
        // Accounts that do not exist.
        json!({ "bot_id": bot, "steps": [step("codex", Some(999_999), "")] }),
        json!({ "bot_id": bot, "steps": [
            step("codex", Some(work), ""), step("codex", Some(999_999), ""),
        ] }),
        json!({ "bot_id": bot, "steps": [step("codex", Some(0), "")] }),
        json!({ "bot_id": bot, "steps": [step("codex", Some(-1), "")] }),
        json!({ "bot_id": bot, "steps": [{ "provider": "codex", "account_id": 1.5, "model": "" }] }),
        json!({ "bot_id": bot, "steps": [{ "provider": "codex", "account_id": "1", "model": "" }] }),
        // The same account with the same model twice.
        json!({ "bot_id": bot, "steps": [
            step("codex", Some(work), "m"), step("claude", Some(claude), ""),
            step("codex", Some(work), "m"),
        ] }),
        json!({ "bot_id": bot, "steps": [
            step("codex", Some(work), ""), step("codex", Some(work), ""),
        ] }),
        // Every account of a provider only as the sole step.
        json!({ "bot_id": bot, "steps": [step("codex", None, ""), step("codex", Some(work), "")] }),
        json!({ "bot_id": bot, "steps": [step("claude", Some(claude), ""), step("codex", None, "")] }),
        json!({ "bot_id": bot, "steps": [step("codex", None, ""), step("claude", None, "")] }),
        json!({ "bot_id": bot, "steps": [step("codex", None, ""), step("codex", None, "m")] }),
        // Bad models, in the first or a later step.
        json!({ "bot_id": bot, "steps": [step("codex", Some(work), "-m")] }),
        json!({ "bot_id": bot, "steps": [step("codex", None, "a b")] }),
        json!({ "bot_id": bot, "steps": [
            step("codex", Some(work), ""), step("claude", Some(claude), "../m"),
        ] }),
        json!({ "bot_id": bot, "steps": [
            step("codex", Some(work), ""), step("codex", Some(home), &"m".repeat(97)),
        ] }),
        json!({ "bot_id": bot, "steps": [
            step("codex", Some(work), ""), step("claude", Some(claude), &fake_key),
        ] }),
        // Efforts not shaped like a level, credential-shaped, or not
        // spelled out.
        json!({ "bot_id": bot, "steps": [effort("codex", json!("High"))] }),
        json!({ "bot_id": bot, "steps": [effort("codex", json!(" low"))] }),
        json!({ "bot_id": bot, "steps": [effort("claude", json!("2x"))] }),
        json!({ "bot_id": bot, "steps": [effort("claude", json!("deep think"))] }),
        json!({ "bot_id": bot, "steps": [effort("codex", json!(long_effort))] }),
        json!({ "bot_id": bot, "steps": [effort("claude", json!(secret_effort))] }),
        json!({ "bot_id": bot, "steps": [effort("codex", json!(""))] }),
        json!({ "bot_id": bot, "steps": [effort("codex", Value::Null)] }),
        json!({ "bot_id": bot, "steps": [effort("codex", json!(1))] }),
        json!({ "bot_id": bot, "steps": [effort("codex", json!(["low"]))] }),
        json!({ "bot_id": bot, "steps": [
            step("codex", Some(work), ""), effort("claude", json!("Persistent")),
        ] }),
        // The same account with the same model twice, whatever the
        // efforts and Fast modes.
        json!({ "bot_id": bot, "steps": [
            { "provider": "codex", "account_id": work, "model": "gpt-5.5", "effort": "low" },
            { "provider": "codex", "account_id": work, "model": "gpt-5.5", "effort": "high", "fast": true },
        ] }),
        json!({ "bot_id": bot, "steps": [
            step("codex", Some(work), "m"), effort("codex", json!("low")),
        ] }),
        // Fast mode newly on only for a model the account's CLI reports
        // it for (every account of an automatic step asks the first
        // signed-in one), only with a model, and only ever a boolean.
        json!({ "bot_id": bot, "steps": [fast("codex", Some(work), PLAIN.id, json!(true))] }),
        json!({ "bot_id": bot, "steps": [fast("codex", None, PLAIN.id, json!(true))] }),
        json!({ "bot_id": bot, "steps": [fast("codex", None, "", json!(true))] }),
        json!({ "bot_id": bot, "steps": [fast("codex", Some(work), "", json!(true))] }),
        json!({ "bot_id": bot, "steps": [fast("claude", Some(claude), "fake-unlisted", json!(true))] }),
        json!({ "bot_id": bot, "steps": [
            step("codex", Some(work), ""), fast("claude", Some(claude), PLAIN.id, json!(true)),
        ] }),
        json!({ "bot_id": bot, "steps": [fast("codex", Some(work), SWIFT.id, Value::Null)] }),
        json!({ "bot_id": bot, "steps": [fast("codex", Some(work), SWIFT.id, json!("true"))] }),
        json!({ "bot_id": bot, "steps": [fast("codex", Some(work), SWIFT.id, json!(1))] }),
        // Providers that do not exist (any more).
        json!({ "bot_id": bot, "steps": [step("echo", None, "")] }),
        json!({ "bot_id": bot, "steps": [step("Codex", None, "")] }),
        json!({ "bot_id": bot, "steps": [step("gemini", None, "")] }),
        json!({ "bot_id": bot, "steps": [step("", None, "")] }),
        // No step at all, or the unbound Auto step other than alone and
        // as it is.
        json!({ "bot_id": bot, "steps": [] }),
        json!({ "bot_id": bot, "steps": [unbound(), unbound()] }),
        json!({ "bot_id": bot, "steps": [unbound(), step("codex", Some(work), "")] }),
        json!({ "bot_id": bot, "steps": [step("claude", None, ""), unbound()] }),
        json!({ "bot_id": bot, "steps": [{ "provider": null, "account_id": null, "model": "m" }] }),
        json!({ "bot_id": bot, "steps": [{ "provider": null, "account_id": work, "model": "" }] }),
        json!({ "bot_id": bot, "steps": [{
            "provider": null, "account_id": null, "model": "", "effort": "low",
        }] }),
        json!({ "bot_id": bot, "steps": [{
            "provider": null, "account_id": null, "model": "", "fast": true,
        }] }),
        // Missing or extra fields.
        json!({ "bot_id": bot, "steps": [{ "provider": "codex", "account_id": work }] }),
        json!({ "bot_id": bot, "steps": [{ "provider": "codex", "model": "" }] }),
        json!({ "bot_id": bot, "steps": [{ "account_id": work, "model": "" }] }),
        json!({ "bot_id": bot, "steps": [{
            "provider": "codex", "account_id": work, "model": "", "extra": 1,
        }] }),
        json!({ "bot_id": bot }),
        json!({ "bot_id": bot, "steps": null }),
        json!({ "bot_id": bot, "steps": [], "extra": 1 }),
        json!({ "steps": [] }),
        json!({ "bot_id": 999_999, "steps": [] }),
        json!({ "bot_id": 0, "steps": [] }),
        // The single provider, model, and account order of before.
        json!({ "bot_id": bot, "provider": "codex", "model": "", "accounts": [] }),
        json!({ "bot_id": bot, "provider": "codex", "model": "", "accounts": [], "steps": [] }),
    ];
    // More steps than an order may have, though the body fits its bound.
    invalid_choices.push(json!({ "bot_id": bot, "steps": (0..513)
        .map(|n| step("codex", Some(work), &format!("m{n}")))
        .collect::<Vec<_>>() }));
    for choice in invalid_choices {
        let response = engine.post("/api/ai/settings", &choice.to_string()).await;
        assert_eq!(response.status, 400, "{choice}: {response:?}");
        assert_eq!(body(&response), json!({ "error": "invalid" }), "{choice}");
    }
    let listing = engine.get().await;
    assert_eq!(
        bot_entry(&listing, bot),
        json!({ "bot_id": bot, "steps": steps })
    );
    assert_eq!(
        bot_entry(&listing, other),
        json!({ "bot_id": other, "steps": [step("claude", None, "")] })
    );
    assert_eq!(
        engine.changes(None).await,
        events_before,
        "a refused save announces nothing"
    );

    let invalid_accounts = [
        json!({ "provider": "echo", "label": "Echo" }),
        json!({ "provider": "gemini", "label": "Gemini" }),
        json!({ "provider": "codex", "label": "   " }),
        json!({ "provider": "codex", "label": "x".repeat(49) }),
        json!({ "provider": "codex", "label": "../escape" }),
        json!({ "provider": "codex", "label": "tab\there" }),
        json!({ "provider": "codex", "label": "Café" }),
        json!({ "provider": "codex", "label": "ghp_0123456789abcdefghijABCDEFGHIJ012345" }),
        json!({ "provider": "codex", "label": "Work", "dir": "0123" }),
        json!({ "provider": "codex" }),
    ];
    for account in invalid_accounts {
        let response = engine.post("/api/ai/accounts", &account.to_string()).await;
        assert_eq!(response.status, 400, "{account}: {response:?}");
    }
    for removal in [
        json!({ "account_id": 0 }),
        json!({ "account_id": 999_999 }),
        json!({}),
    ] {
        let response = engine.post("/api/ai/remove", &removal.to_string()).await;
        assert_eq!(response.status, 400, "{removal}: {response:?}");
    }
    assert_eq!(
        engine.get().await["accounts"].as_array().map(Vec::len),
        Some(3)
    );
    assert_eq!(attempts(&engine.pool, bot).await, chosen);

    engine.finish().await;
}

/// Rows a bot creation adds to: bots, sessions, settings, and events.
async fn roster_rows(pool: &PgPool) -> (i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM croffle.bots), \
                (SELECT count(*) FROM croffle.sessions), \
                (SELECT count(*) FROM croffle.settings), \
                (SELECT count(*) FROM croffle.events)",
    )
    .fetch_one(pool)
    .await
    .expect("count roster rows")
}

#[tokio::test]
async fn a_new_bot_keeps_the_model_it_was_created_with() {
    let engine = Engine::start().await;
    engine.default_bot().await;
    data::seed(&engine.pool, "codex").await.expect("seed");
    let codex = engine.add_account("codex", "Codex").await;
    let claude = engine.add_account("claude", "Claude").await;
    engine.sign_in(codex, "codex", TOKEN_A).await;
    engine.sign_in(claude, "claude", TOKEN_B).await;

    for (name, account, provider, kind, model) in [
        ("Named", claude, "claude", Provider::Claude, "opus"),
        ("Auto", codex, "codex", Provider::Codex, ""),
    ] {
        let response = engine
            .post(
                "/api/bots",
                &json!({ "name": name, "ai": { "account_id": account, "model": model } })
                    .to_string(),
            )
            .await;
        assert_eq!(response.status, 201, "{response:?}");
        let created = body(&response);
        assert_eq!(created.as_object().map(|fields| fields.len()), Some(1));
        let session = created["session_id"].as_i64().expect("session id");
        let bot: i64 = sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&engine.pool)
            .await
            .expect("bot of the new session");
        assert_eq!(
            bot_entry(&engine.get().await, bot)["steps"],
            json!([step(provider, Some(account), model)])
        );
        assert_eq!(
            attempts(&engine.pool, bot).await,
            [(account, kind, model.to_owned(), 0)]
        );
        // The bot is announced before the choice that names it.
        let events: Vec<(String, String)> = sqlx::query_as(
            "SELECT kind, text FROM croffle.events WHERE bot_id = $1 ORDER BY cursor",
        )
        .bind(bot)
        .fetch_all(&engine.pool)
        .await
        .expect("events of the new bot");
        assert_eq!(
            events,
            [
                ("bot".to_owned(), name.to_owned()),
                ("session".to_owned(), String::new()),
                ("settings_changed".to_owned(), format!("bot.{bot}.ai")),
            ]
        );
    }

    // A bot created by name alone stores no choice and follows the default.
    let plain = engine.add_bot("Plain").await;
    assert_eq!(engine.changes(Some(plain)).await, 0);
    let stored: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.settings WHERE key = $1)")
            .bind(format!("bot.{plain}.ai"))
            .fetch_one(&engine.pool)
            .await
            .expect("stored choice");
    assert!(!stored);
    assert_eq!(
        bot_entry(&engine.get().await, plain)["steps"],
        json!([step("codex", None, "")])
    );

    engine.finish().await;
}

#[tokio::test]
async fn a_refused_model_creates_no_bot() {
    let engine = Engine::start().await;
    engine.default_bot().await;
    let account = engine.add_account("claude", "Claude").await;
    let unchecked = engine.add_account("claude", "Unchecked").await;
    let signed_out = engine.add_account("codex", "Signed out").await;
    engine.sign_in(account, "claude", TOKEN_A).await;
    data::checked(&engine.pool, signed_out, false, None)
        .await
        .expect("signed out");
    let before = roster_rows(&engine.pool).await;

    let fake_key = format!("sk-{}-{}", "proj", "Ab1".repeat(14));
    for ai in [
        Value::Null,
        json!({}),
        json!([]),
        json!([account, "opus"]),
        json!({ "account_id": account }),
        json!({ "model": "opus" }),
        json!({ "account_id": null, "model": "" }),
        json!({ "account_id": account.to_string(), "model": "" }),
        json!({ "account_id": account, "model": null }),
        json!({ "account_id": account, "model": "a b" }),
        json!({ "account_id": account, "model": "-opus" }),
        json!({ "account_id": account, "model": "a".repeat(97) }),
        json!({ "account_id": account, "model": fake_key }),
        json!({ "account_id": account, "model": "", "provider": "claude" }),
        json!({ "account_id": 0, "model": "" }),
        json!({ "account_id": -account, "model": "" }),
        json!({ "account_id": signed_out + 1, "model": "" }),
    ] {
        let response = engine
            .post(
                "/api/bots",
                &json!({ "name": "Refused", "ai": ai }).to_string(),
            )
            .await;
        assert_eq!(response.status, 400, "{ai}: {response:?}");
        assert_eq!(body(&response), json!({ "error": "invalid" }), "{ai}");
    }
    for id in [unchecked, signed_out] {
        let response = engine
            .post(
                "/api/bots",
                &json!({ "name": "Refused", "ai": { "account_id": id, "model": "" } }).to_string(),
            )
            .await;
        assert_eq!(response.status, 409, "{response:?}");
        assert_eq!(body(&response), json!({ "error": "conflict" }));
    }
    assert_eq!(roster_rows(&engine.pool).await, before);

    // An account removed while the bot is being created takes the bot's
    // creation with it, never leaving a bot that names no account.
    let mut removal = engine.pool.begin().await.expect("begin");
    sqlx::query("DELETE FROM croffle.ai_accounts WHERE id = $1")
        .bind(account)
        .execute(&mut *removal)
        .await
        .expect("remove the account");
    let request = json!({ "name": "Late", "ai": { "account_id": account, "model": "" } });
    let request = request.to_string();
    let (response, ()) = tokio::join!(engine.post("/api/bots", &request), async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        removal.commit().await.expect("commit the removal");
    });
    assert_eq!(response.status, 400, "{response:?}");
    assert_eq!(roster_rows(&engine.pool).await, before);

    engine.finish().await;
}

#[tokio::test]
async fn login_status_and_provider_sessions_stay_per_account() {
    let engine = Engine::start().await;
    let (_, session) = engine.default_bot().await;
    let first = engine.add_account("claude", "First").await;
    let second = engine.add_account("claude", "Second").await;

    data::checked(&engine.pool, first, true, Some("someone@example.com"))
        .await
        .expect("signed in");
    data::checked(&engine.pool, second, false, Some("other@example.com"))
        .await
        .expect("signed out");
    let accounts = engine.get().await["accounts"].clone();
    assert_eq!(accounts[0]["status"], "signed_in");
    assert_eq!(accounts[0]["account_label"], "someone@example.com");
    assert!(accounts[0]["last_check"].as_i64().is_some_and(|at| at > 0));
    assert_eq!(accounts[1]["status"], "signed_out");
    assert_eq!(
        accounts[1]["account_label"],
        Value::Null,
        "only while signed in"
    );
    assert!(accounts[1]["last_check"].as_i64().is_some());

    // A check that reports no label keeps the stored one.
    data::checked(&engine.pool, first, true, None)
        .await
        .expect("signed in");
    assert_eq!(
        engine.get().await["accounts"][0]["account_label"],
        "someone@example.com"
    );

    // Labels that are not plain text clear the stored one, never store.
    for label in ["two\nlines", " padded", ""] {
        data::checked(&engine.pool, first, true, Some("someone@example.com"))
            .await
            .expect("signed in");
        data::checked(&engine.pool, first, true, Some(label))
            .await
            .expect("signed in");
        assert_eq!(
            engine.get().await["accounts"][0]["account_label"],
            Value::Null,
            "{label:?}"
        );
    }

    // Signing out (also the start of a new login) clears it for good.
    data::checked(&engine.pool, first, true, Some("someone@example.com"))
        .await
        .expect("signed in");
    data::checked(&engine.pool, first, false, None)
        .await
        .expect("signed out");
    data::checked(&engine.pool, first, true, None)
        .await
        .expect("signed in");
    let accounts = engine.get().await["accounts"].clone();
    assert_eq!(accounts[0]["status"], "signed_in");
    assert_eq!(accounts[0]["account_label"], Value::Null, "no stale label");
    assert_eq!(
        data::checked(&engine.pool, 999_999, true, None).await,
        Err(Fault::Invalid)
    );
    assert!(matches!(
        data::profile(&engine.pool, 999_999).await,
        Err(Fault::Invalid)
    ));

    assert_eq!(data::resume(&engine.pool, session, first).await, Ok(None));
    let one = "01a28f30-ce1f-78d3-acd1-04c36eeec3c9";
    let two = "6f1c2a4e-9b3d-4c5e-8f7a-0b1c2d3e4f5a";
    for bad in ["", "not-a-uuid", "6F1C2A4E-9B3D-4C5E-8F7A-0B1C2D3E4F5A"] {
        assert_eq!(
            data::remember(&engine.pool, session, first, bad, None).await,
            Err(Fault::Invalid),
            "{bad:?}"
        );
    }
    data::remember(&engine.pool, session, first, one, None)
        .await
        .expect("remember");
    data::remember(&engine.pool, session, second, two, Some(&[1, 2, 3, 4]))
        .await
        .expect("remember");
    assert_eq!(
        data::resume(&engine.pool, session, first).await,
        Ok(Some((one.to_owned(), None)))
    );
    assert_eq!(
        data::resume(&engine.pool, session, second).await,
        Ok(Some((two.to_owned(), Some(vec![1, 2, 3, 4]))))
    );
    // Replacing the provider session replaces its stamp too.
    data::remember(&engine.pool, session, first, two, Some(&[5, 6, 7, 8]))
        .await
        .expect("replace");
    assert_eq!(
        data::resume(&engine.pool, session, first).await,
        Ok(Some((two.to_owned(), Some(vec![5, 6, 7, 8]))))
    );

    engine.finish().await;
}

#[tokio::test]
async fn the_helper_choice_is_validated_and_survives_its_account() {
    let engine = Engine::start().await;
    let automatic = json!({ "account_id": null, "model": "" });
    let response = support::request(engine.addr(), "GET", "/api/ai/helper", &[]).await;
    assert_eq!(response.status, 401, "{response:?}");
    let response = support::request_with_body(
        engine.addr(),
        "POST",
        "/api/ai/helper",
        &[JSON],
        &automatic.to_string(),
    )
    .await;
    assert_eq!(response.status, 401, "{response:?}");
    assert_eq!(engine.helper().await, automatic);

    let account = engine.add_account("claude", "Claude").await;
    let response = engine.set_helper(Some(account), "").await;
    assert_eq!(response.status, 409, "not signed in: {response:?}");
    engine.sign_in(account, "claude", TOKEN_A).await;
    let before = engine.changes(None).await;
    for bad in [
        json!({ "account_id": account + 1, "model": "" }),
        json!({ "account_id": null, "model": "model-a" }),
        json!({ "account_id": account, "model": "a b" }),
        json!({ "account_id": account }),
        json!({ "model": "" }),
        json!({ "account_id": account, "model": "", "effort": "low" }),
    ] {
        let response = engine.post("/api/ai/helper", &bad.to_string()).await;
        assert_eq!(response.status, 400, "{bad}: {response:?}");
    }
    assert_eq!(engine.helper().await, automatic);
    assert_eq!(engine.changes(None).await, before);

    let chosen = json!({ "account_id": account, "model": "model-a" });
    let response = engine.set_helper(Some(account), "model-a").await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(body(&response), chosen);
    assert_eq!(engine.helper().await, chosen);
    let announced: String = sqlx::query_scalar(
        "SELECT text FROM croffle.events WHERE kind = 'settings_changed' \
         ORDER BY cursor DESC LIMIT 1",
    )
    .fetch_one(&engine.pool)
    .await
    .expect("settings event");
    assert_eq!(announced, "ai.helper");

    // Removal keeps the choice, which then names no account; it cannot be
    // saved again, and only a new choice replaces it.
    assert_eq!(engine.remove(account).await.status, 200);
    assert_eq!(engine.helper().await, chosen);
    let response = engine.set_helper(Some(account), "model-a").await;
    assert_eq!(response.status, 400, "{response:?}");
    let response = engine.set_helper(None, "").await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(engine.helper().await, automatic);

    engine.finish().await;
}

#[tokio::test]
async fn a_chosen_helper_account_is_never_replaced() {
    let engine = Engine::start().await;
    let (pool, fakes) = (&engine.pool, &engine.fakes);
    let codex = engine.add_account("codex", "Codex").await;
    let claude = engine.add_account("claude", "Claude").await;
    engine.sign_in(codex, "codex", TOKEN_A).await;
    engine.sign_in(claude, "claude", TOKEN_B).await;
    fakes.review("Quarterly plan");

    let response = engine.set_helper(Some(claude), "model-a").await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(
        engine.ai.assist(pool, "Name this chat").await,
        Ok("Quarterly plan".to_owned())
    );
    // The fake refuses a run that offers a tool or keeps a session.
    let sent = fakes.lines("review-claude-bravo");
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("Name this chat"), "{sent:?}");
    assert_eq!(fakes.tuning("claude"), ["bravo model-a - -"]);

    // A usage limit, a sign-out, and a removal fail; none falls back.
    fakes.plan_model("claude", TOKEN_B, "model-a", "limit");
    assert_eq!(engine.ai.assist(pool, "x").await, Err(Fault::Limited));
    engine.sign_out(claude, ".credentials.json").await;
    assert_eq!(engine.ai.assist(pool, "x").await, Err(Fault::Unauthorized));
    assert_eq!(engine.remove(claude).await.status, 200);
    assert_eq!(engine.ai.assist(pool, "x").await, Err(Fault::Unauthorized));
    assert!(fakes.tuning("codex").is_empty(), "no other account ran");

    engine.finish().await;
}

#[tokio::test]
async fn the_automatic_helper_prefers_luna_then_the_first_account() {
    const LUNA: Model<'static> = Model {
        id: "fake-6-luna",
        label: "Fake Luna",
        efforts: &[],
        fast: false,
        default: false,
    };
    let engine = Engine::start().await;
    let (pool, fakes) = (&engine.pool, &engine.fakes);
    assert_eq!(engine.ai.assist(pool, "x").await, Err(Fault::Unauthorized));

    let claude = engine.add_account("claude", "Claude").await;
    let codex = engine.add_account("codex", "Codex").await;
    engine.sign_in(claude, "claude", TOKEN_A).await;
    engine.sign_in(codex, "codex", TOKEN_B).await;
    fakes.models("codex", TOKEN_B, &[&[PLAIN, LUNA]]);
    fakes.review("Trip ideas");
    assert_eq!(
        engine.ai.assist(pool, "x").await,
        Ok("Trip ideas".to_owned())
    );
    assert_eq!(fakes.tuning("codex"), ["bravo fake-6-luna - -"]);
    assert!(fakes.tuning("claude").is_empty());

    // Luna's account signed out: the first signed-in account with its
    // CLI's default model.
    engine.sign_out(codex, "auth.json").await;
    assert_eq!(
        engine.ai.assist(pool, "x").await,
        Ok("Trip ideas".to_owned())
    );
    assert_eq!(fakes.tuning("claude"), ["alpha - - -"]);
    assert_eq!(fakes.tuning("codex").len(), 1);

    // Credential-shaped replies never leave the engine.
    fakes.plan_model("claude", TOKEN_A, "", "leak");
    assert_eq!(engine.ai.assist(pool, "x").await, Err(Fault::Invalid));

    engine.finish().await;
}

#[tokio::test]
async fn removal_erases_the_profile_before_its_metadata() {
    let engine = Engine::start().await;
    let (bot, session) = engine.default_bot().await;
    data::seed(&engine.pool, "codex").await.expect("seed");
    let auto = engine.add_bot("Auto").await;
    let only = engine.add_bot("Only").await;
    let pinned = engine.add_bot("Pinned").await;
    let first = engine.add_account("codex", "First").await;
    let spare = engine.add_account("codex", "Spare").await;
    let claude = engine.add_account("claude", "Claude").await;
    engine.sign_in(claude, "claude", TOKEN_A).await;
    engine.fakes.models("claude", TOKEN_A, &[&[SWIFT]]);
    let response = engine
        .choose(
            bot,
            json!([
                step("codex", Some(first), "gpt-5.1"),
                { "provider": "claude", "account_id": claude, "model": SWIFT.id,
                  "effort": "max", "fast": true },
                step("codex", Some(first), "gpt-5.2"),
                { "provider": "codex", "account_id": spare, "model": "gpt-5.1-mini",
                  "effort": "low" },
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "{response:?}");
    let response = engine
        .choose(only, json!([step("claude", Some(claude), "")]))
        .await;
    assert_eq!(response.status, 200, "{response:?}");
    let pinned_steps = json!([step("codex", None, "gpt-5.1")]);
    let response = engine.choose(pinned, pinned_steps.clone()).await;
    assert_eq!(response.status, 200, "{response:?}");
    let first_dir = engine.fill_profile(first).await;
    let spare_dir = engine.fill_profile(spare).await;
    let claude_dir = engine.fill_profile(claude).await;
    data::remember(
        &engine.pool,
        session,
        first,
        "01a28f30-ce1f-78d3-acd1-04c36eeec3c9",
        None,
    )
    .await
    .expect("remember");

    // A run, login, or status check holding the account blocks removal.
    let hold = engine.ai.hold(first).await;
    let response = engine.remove(first).await;
    assert_eq!(response.status, 409, "{response:?}");
    assert_eq!(body(&response), json!({ "error": "conflict" }));
    assert!(first_dir.join("nested").join("state.json").exists());
    drop(hold);

    let changes = [
        engine.changes(Some(bot)).await,
        engine.changes(Some(only)).await,
        engine.changes(Some(pinned)).await,
    ];
    let response = engine.remove(first).await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(body(&response), json!({ "ok": true }));
    assert!(!first_dir.exists(), "no credential file is left behind");
    assert!(
        spare_dir.exists() && claude_dir.exists(),
        "other accounts keep theirs"
    );
    let left: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM croffle.ai_accounts WHERE id = $1) \
              + (SELECT count(*) FROM croffle.ai_sessions WHERE account_id = $1)",
    )
    .bind(first)
    .fetch_one(&engine.pool)
    .await
    .expect("count leftovers");
    assert_eq!(left, 0);
    // Every step of the account goes, whatever its model; the others keep
    // their own models, efforts, Fast modes, and order.
    let listing = engine.get().await;
    assert_eq!(
        bot_entry(&listing, bot),
        json!({ "bot_id": bot, "steps": [
            { "provider": "claude", "account_id": claude, "model": SWIFT.id,
              "effort": "max", "fast": true },
            { "provider": "codex", "account_id": spare, "model": "gpt-5.1-mini",
              "effort": "low" },
        ] })
    );
    assert_eq!(
        tunings(&engine.pool, bot).await,
        [
            (Some("max".to_owned()), true),
            (Some("low".to_owned()), false)
        ]
    );
    assert_eq!(
        attempts(&engine.pool, bot).await,
        [
            (claude, Provider::Claude, SWIFT.id.to_owned(), 0),
            (spare, Provider::Codex, "gpt-5.1-mini".to_owned(), 1),
        ]
    );
    // Automatic steps stay as they were and no longer reach it.
    assert_eq!(
        bot_entry(&listing, pinned),
        json!({ "bot_id": pinned, "steps": pinned_steps })
    );
    assert_eq!(
        attempts(&engine.pool, pinned).await,
        [(spare, Provider::Codex, "gpt-5.1".to_owned(), 0)]
    );
    assert_eq!(
        attempts(&engine.pool, auto).await,
        [(spare, Provider::Codex, String::new(), 0)],
        "the inherited order drops it"
    );
    // Only the bot whose order changed announces a change.
    assert_eq!(
        [
            engine.changes(Some(bot)).await,
            engine.changes(Some(only)).await,
            engine.changes(Some(pinned)).await,
        ],
        [changes[0] + 1, changes[1], changes[2]]
    );
    assert_eq!(engine.remove(first).await.status, 400, "already removed");

    // An emptied explicit order keeps the one unbound Auto step, stored
    // and announced like any change, never every account, even though a
    // Codex account remains.
    let changes = [
        engine.changes(Some(bot)).await,
        engine.changes(Some(only)).await,
        engine.changes(Some(auto)).await,
    ];
    let response = engine.remove(claude).await;
    assert_eq!(response.status, 200, "{response:?}");
    assert!(!claude_dir.exists());
    let listing = engine.get().await;
    assert_eq!(
        bot_entry(&listing, only),
        json!({ "bot_id": only, "steps": [unbound()] })
    );
    assert!(attempts(&engine.pool, only).await.is_empty());
    let stored: Value = sqlx::query_scalar("SELECT value FROM croffle.settings WHERE key = $1")
        .bind(croffle_engine::settings::bot_key(only))
        .fetch_one(&engine.pool)
        .await
        .expect("the emptied order is stored");
    assert_eq!(stored, json!({ "steps": [unbound()] }));
    assert_eq!(
        [
            engine.changes(Some(bot)).await,
            engine.changes(Some(only)).await,
            engine.changes(Some(auto)).await,
        ],
        [changes[0] + 1, changes[1] + 1, changes[2]]
    );
    assert_eq!(
        bot_entry(&listing, bot),
        json!({ "bot_id": bot, "steps": [
            { "provider": "codex", "account_id": spare, "model": "gpt-5.1-mini",
              "effort": "low" },
        ] })
    );
    assert_eq!(
        attempts(&engine.pool, bot).await,
        [(spare, Provider::Codex, "gpt-5.1-mini".to_owned(), 0)]
    );
    assert_eq!(
        bot_entry(&listing, auto),
        json!({ "bot_id": auto, "steps": [step("codex", None, "")] })
    );
    assert_eq!(
        listing["accounts"]
            .as_array()
            .map(|accounts| accounts.iter().map(|a| a["id"].clone()).collect::<Vec<_>>()),
        Some(vec![json!(spare)])
    );

    // An account whose CLI never wrote a profile is removed as well.
    let fresh = engine.add_account("claude", "Fresh").await;
    let response = engine.remove(fresh).await;
    assert_eq!(response.status, 200, "{response:?}");

    engine.finish().await;
}
