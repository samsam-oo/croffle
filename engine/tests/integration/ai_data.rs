//! AI accounts and per-bot AI choices over real TCP: metadata-only
//! accounts, strict validation, ordered cross-provider choices, login
//! status, per-account provider sessions, and removal that erases the
//! profile directory before the metadata.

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

use crate::support::{self, RawResponse, TestDb, TestServer};

const JSON: &str = "Content-Type: application/json";

/// A migrated engine whose AI profiles live under a temporary root.
struct Engine {
    db: TestDb,
    pool: PgPool,
    server: TestServer,
    ai: Ai,
    root: PathBuf,
    _temp: tempfile::TempDir,
    key: String,
}

impl Engine {
    async fn start() -> Self {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        db::migrate(&pool).await.expect("migrate test database");
        let temp = tempfile::tempdir().expect("temporary directory");
        let root = temp.path().join("ai");
        let ai = Ai::new(root.clone());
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
            _temp: temp,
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

    async fn choose(&self, bot: i64, provider: &str, model: &str, accounts: &[i64]) -> RawResponse {
        self.post(
            "/api/ai/settings",
            &json!({ "bot_id": bot, "provider": provider, "model": model, "accounts": accounts })
                .to_string(),
        )
        .await
    }

    async fn remove(&self, account: i64) -> RawResponse {
        self.post(
            "/api/ai/remove",
            &json!({ "account_id": account }).to_string(),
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

fn ids(profiles: &[data::Profile]) -> Vec<i64> {
    profiles.iter().map(|profile| profile.id).collect()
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
        json!({
            "accounts": [],
            "bots": [{ "bot_id": bot, "provider": "echo", "model": "", "accounts": [] }],
        })
    );
    let (provider, model, profiles) = data::choices(&engine.pool, bot).await.expect("choices");
    assert_eq!(
        (provider, model.as_str(), profiles.len()),
        (Provider::Echo, "", 0)
    );

    // Only the first seed counts; every bot without a choice inherits it.
    data::seed(&engine.pool, "codex").await.expect("seed");
    data::seed(&engine.pool, "claude")
        .await
        .expect("second seed");
    let other = engine.add_bot("Other").await;
    let listing = engine.get().await;
    for id in [bot, other] {
        assert_eq!(
            bot_entry(&listing, id),
            json!({ "bot_id": id, "provider": "codex", "model": "", "accounts": [] })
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

    // An empty order means every account of the provider, by ID.
    let (provider, _, profiles) = data::choices(&engine.pool, bot).await.expect("choices");
    assert_eq!(
        (provider, ids(&profiles)),
        (Provider::Codex, vec![work, home])
    );
    let profile = data::profile(&engine.pool, home).await.expect("profile");
    assert_eq!(
        (profile.id, profile.provider, profile.dir.as_str()),
        (home, Provider::Codex, dirs[1].as_str())
    );

    // An explicit order may continue with the other provider.
    let response = engine
        .choose(bot, "codex", "gpt-5.1:mini", &[home, claude, work])
        .await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(body(&response), json!({ "ok": true }));
    let (provider, model, profiles) = data::choices(&engine.pool, bot).await.expect("choices");
    assert_eq!(
        (provider, model.as_str(), ids(&profiles)),
        (Provider::Codex, "gpt-5.1:mini", vec![home, claude, work])
    );
    assert_eq!(
        profiles.iter().map(|p| p.provider).collect::<Vec<_>>(),
        [Provider::Codex, Provider::Claude, Provider::Codex]
    );
    let listing = engine.get().await;
    assert_eq!(
        bot_entry(&listing, bot),
        json!({ "bot_id": bot, "provider": "codex", "model": "gpt-5.1:mini",
                "accounts": [home, claude, work] })
    );
    assert_eq!(
        bot_entry(&listing, other)["provider"],
        "codex",
        "bots differ"
    );
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE kind = 'settings_changed' AND bot_id = $1",
    )
    .bind(bot)
    .fetch_one(&engine.pool)
    .await
    .expect("count settings events");
    assert_eq!(events, 1, "every device sees the change");

    let response = engine.choose(other, "echo", "", &[]).await;
    assert_eq!(response.status, 200, "{response:?}");
    let (provider, _, profiles) = data::choices(&engine.pool, other).await.expect("choices");
    assert_eq!((provider, profiles.len()), (Provider::Echo, 0));

    let invalid_choices = [
        json!({ "bot_id": bot, "provider": "codex", "model": "", "accounts": [claude, work] }),
        json!({ "bot_id": bot, "provider": "claude", "model": "", "accounts": [work] }),
        json!({ "bot_id": bot, "provider": "codex", "model": "", "accounts": [work, work] }),
        json!({ "bot_id": bot, "provider": "codex", "model": "", "accounts": [work, 0] }),
        json!({ "bot_id": bot, "provider": "codex", "model": "", "accounts": [-1] }),
        json!({ "bot_id": bot, "provider": "codex", "model": "", "accounts": [work, 999_999] }),
        json!({ "bot_id": bot, "provider": "codex", "model": "", "accounts": [1.5] }),
        json!({ "bot_id": bot, "provider": "echo", "model": "m", "accounts": [] }),
        json!({ "bot_id": bot, "provider": "echo", "model": "", "accounts": [claude] }),
        json!({ "bot_id": bot, "provider": "codex", "model": "-m", "accounts": [] }),
        json!({ "bot_id": bot, "provider": "codex", "model": "a b", "accounts": [] }),
        json!({ "bot_id": bot, "provider": "codex", "model": "../m", "accounts": [] }),
        json!({ "bot_id": bot, "provider": "codex", "model": "m".repeat(97), "accounts": [] }),
        json!({ "bot_id": bot, "provider": "gemini", "model": "", "accounts": [] }),
        json!({ "bot_id": 999_999, "provider": "codex", "model": "", "accounts": [] }),
        json!({ "bot_id": 0, "provider": "codex", "model": "", "accounts": [] }),
        json!({ "bot_id": bot, "provider": "codex", "model": "" }),
        json!({ "bot_id": bot, "provider": "codex", "model": "", "accounts": [], "extra": 1 }),
    ];
    for choice in invalid_choices {
        let response = engine.post("/api/ai/settings", &choice.to_string()).await;
        assert_eq!(response.status, 400, "{choice}: {response:?}");
        assert_eq!(body(&response), json!({ "error": "invalid" }), "{choice}");
    }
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
    let (_, model, profiles) = data::choices(&engine.pool, bot).await.expect("choices");
    assert_eq!(
        (model.as_str(), ids(&profiles)),
        ("gpt-5.1:mini", vec![home, claude, work])
    );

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
            data::remember(&engine.pool, session, first, bad).await,
            Err(Fault::Invalid),
            "{bad:?}"
        );
    }
    data::remember(&engine.pool, session, first, one)
        .await
        .expect("remember");
    data::remember(&engine.pool, session, second, two)
        .await
        .expect("remember");
    assert_eq!(
        data::resume(&engine.pool, session, first).await,
        Ok(Some(one.to_owned()))
    );
    assert_eq!(
        data::resume(&engine.pool, session, second).await,
        Ok(Some(two.to_owned()))
    );
    data::remember(&engine.pool, session, first, two)
        .await
        .expect("replace");
    assert_eq!(
        data::resume(&engine.pool, session, first).await,
        Ok(Some(two.to_owned()))
    );

    engine.finish().await;
}

#[tokio::test]
async fn removal_erases_the_profile_before_its_metadata() {
    let engine = Engine::start().await;
    let (bot, session) = engine.default_bot().await;
    data::seed(&engine.pool, "codex").await.expect("seed");
    let auto = engine.add_bot("Auto").await;
    let only = engine.add_bot("Only").await;
    let first = engine.add_account("codex", "First").await;
    let spare = engine.add_account("codex", "Spare").await;
    let claude = engine.add_account("claude", "Claude").await;
    let response = engine
        .choose(bot, "codex", "gpt-5.1", &[first, claude])
        .await;
    assert_eq!(response.status, 200, "{response:?}");
    let response = engine.choose(only, "claude", "", &[claude]).await;
    assert_eq!(response.status, 200, "{response:?}");
    let first_dir = engine.fill_profile(first).await;
    let spare_dir = engine.fill_profile(spare).await;
    let claude_dir = engine.fill_profile(claude).await;
    data::remember(
        &engine.pool,
        session,
        first,
        "01a28f30-ce1f-78d3-acd1-04c36eeec3c9",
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
    // The next account leads; the model belonged to the old provider.
    let listing = engine.get().await;
    assert_eq!(
        bot_entry(&listing, bot),
        json!({ "bot_id": bot, "provider": "claude", "model": "", "accounts": [claude] })
    );
    let (_, _, profiles) = data::choices(&engine.pool, auto).await.expect("choices");
    assert_eq!(ids(&profiles), vec![spare], "the automatic order drops it");
    assert_eq!(engine.remove(first).await.status, 400, "already removed");

    // An emptied explicit order falls back to echo, never to every account.
    let response = engine.remove(claude).await;
    assert_eq!(response.status, 200, "{response:?}");
    assert!(!claude_dir.exists());
    let listing = engine.get().await;
    for id in [bot, only] {
        assert_eq!(
            bot_entry(&listing, id),
            json!({ "bot_id": id, "provider": "echo", "model": "", "accounts": [] })
        );
    }
    assert_eq!(
        bot_entry(&listing, auto),
        json!({ "bot_id": auto, "provider": "codex", "model": "", "accounts": [] })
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
