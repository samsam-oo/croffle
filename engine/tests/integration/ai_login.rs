//! AI account login through fake vendor CLIs over the real HTTP API: the
//! allowlisted prompt in the pinned CLIs' layouts shown only to the
//! starting device, the Claude Code code on stdin, independent private
//! profile directories per account, the status check, cancellation that
//! erases a fresh profile at once but never an existing login, failures,
//! revocation, and removal against a running login. No real CLI, login,
//! or credential is ever used.

use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use croffle_engine::ai::{Ai, data};
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::events::Events;
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::{db, http};
use croffle_proto::v1;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::fakes::{self, Fakes, TOKEN_A, TOKEN_B};
use crate::support::{self, RawResponse, TestDb, TestServer};

const JSON: &str = "Content-Type: application/json";
const CODEX_URL: &str = "https://auth.openai.com/codex/device";
const DEVICE_CODE: &str = "QZ7K-W3P9X";
const CLAUDE_URL: &str = "https://claude.com/cai/oauth/authorize?code=true&client_id=fake-client\
                          &response_type=code\
                          &redirect_uri=https%3A%2F%2Fplatform.claude.com%2Foauth%2Fcode%2Fcallback\
                          &state=fake-state-manual";
/// The sign-in link of the pinned Claude Code release, as printed alone on
/// the line after "visit:": one opaque base64url token of 45 to 65
/// characters as the whole query, without `redirect_uri`.
const PINNED_CLAUDE_URL: &str =
    "https://claude.ai/oauth/authorize?Qm9ndXNQaW5uZWRGYWtlVG9rZW5Gb3JUZXN0c18tX2EtYmV0YQ";
pub(crate) const PASTED: &str = "c0deFake5e8a1b9#st4teFake9d2b7c";
const EMAIL: &str = "owner@example.com";
const WAIT: Duration = Duration::from_secs(15);

/// `codex login --device-auth` refuses a missing `CODEX_HOME` as the
/// pinned CLI does, prints decoys, then the prompt in the pinned CLI's
/// layout (with terminal colors), and waits for the test to drop a token
/// (or `deny`) into `approve` in its own `CODEX_HOME`; it then echoes the
/// token, which the engine must never pass on.
const CODEX: &str = r#"case "$1 $2" in
"login --device-auth")
  if [ ! -d "$CODEX_HOME" ]; then
    echo "Error: $CODEX_HOME: path does not exist" >&2
    exit 1
  fi
  printf 'Decoys: https://evil.example/codex/device http://auth.openai.com/codex/device\n'
  printf 'ZZZZ-00000\n' >&2
  printf '\nFollow these steps to sign in with ChatGPT using device code authorization:\n\n'
  printf '1. Open this link in your browser and sign in to your account\n'
  printf '   \033[94mhttps://auth.openai.com/codex/device\033[0m\n\n'
  printf '2. Enter this one-time code \033[90m(expires in 15 minutes)\033[0m\n'
  printf '   \033[94mQZ7K-W3P9X\033[0m\n\n'
  while [ ! -f "$CODEX_HOME/approve" ]; do sleep 0.05; done
  token=$(cat "$CODEX_HOME/approve")
  rm "$CODEX_HOME/approve"
  if [ "$token" = deny ]; then echo 'Error logging in: access denied' >&2; exit 1; fi
  printf '{"token":"%s"}' "$token" > "$CODEX_HOME/auth.json"
  echo "Successfully logged in with $token" >&2
  exit 0;;
"login status")
  if [ -f "$CODEX_HOME/auth.json" ]; then echo 'Logged in using ChatGPT' >&2; exit 0; fi
  echo 'Not logged in' >&2; exit 1;;
esac
exit 2"#;

/// `claude auth login --claudeai` shows the automatic (local callback) URL
/// first, then the manual one, and reads the pasted code from stdin.
const CLAUDE: &str = r#"case "$1 $2 $3" in
"auth login --claudeai")
  printf 'Opening https://claude.com/cai/oauth/authorize?code=true&client_id=fake-client&redirect_uri=http%%3A%%2F%%2Flocalhost%%3A54545%%2Fcallback&state=fake-state-auto\n'
  printf "Browser didn't open? Use the url below to sign in\n\n"
  printf '\033[2mhttps://claude.com/cai/oauth/authorize?code=true&client_id=fake-client&response_type=code&redirect_uri=https%%3A%%2F%%2Fplatform.claude.com%%2Foauth%%2Fcode%%2Fcallback&state=fake-state-manual\033[0m\n'
  printf 'Paste code here if prompted > '
  read -r code
  if [ "$code" != 'c0deFake5e8a1b9#st4teFake9d2b7c' ]; then echo 'Invalid code' >&2; exit 1; fi
  printf '%s' 'fake-alpha-cred-7c1e0d' > "$CLAUDE_CONFIG_DIR/.credentials.json"
  echo 'Login successful.'
  exit 0;;
"auth status --json")
  if [ -f "$CLAUDE_CONFIG_DIR/.credentials.json" ]; then
    printf '{\n  "loggedIn": true,\n  "authMethod": "claude.ai",\n  "email": "owner@example.com"\n}\n'
    exit 0
  fi
  printf '{\n  "loggedIn": false,\n  "authMethod": "none"\n}\n'
  exit 1;;
esac
exit 2"#;

/// `claude auth login --claudeai` of the pinned release with `BROWSER`
/// set to `true`: decoys, "visit:", the link alone on the next line, then
/// the paste prompt without a line break; the pasted code is taken as in
/// [`CLAUDE`].
const PINNED_CLAUDE: &str = r#"case "$1 $2 $3" in
"auth login --claudeai")
  printf 'Opening browser to sign in\342\200\246\n'
  printf 'Decoys: https://claude.ai/oauth/authorize?short https://claude.ai.evil.example/oauth/authorize?Qm9ndXNQaW5uZWRGYWtlVG9rZW5Gb3JUZXN0c18tX2EtYmV0YQ\n'
  printf 'https://claude.ai/oauth/authorize?client_id=Qm9ndXNQaW5uZWRGYWtl&state=x\n'
  printf 'https://claude.ai/oauth/authorize?Qm9ndXNQaW5uZWRGYWtlVG9rZW5Gb3JUZXN0c18tX2EtYmV0YQ#frag\n'
  printf "If the browser didn't open, visit:\n"
  printf '\033[2m%s\033[0m\n\n' '@URL@'
  printf 'Paste code here if prompted > '
  read -r code
  if [ "$code" != 'c0deFake5e8a1b9#st4teFake9d2b7c' ]; then echo 'Invalid code' >&2; exit 1; fi
  printf '%s' 'fake-alpha-cred-7c1e0d' > "$CLAUDE_CONFIG_DIR/.credentials.json"
  echo 'Login successful.'
  exit 0;;
"auth status --json")
  if [ -f "$CLAUDE_CONFIG_DIR/.credentials.json" ]; then
    printf '{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","email":"owner@example.com","subscriptionType":"pro"}\n'
    exit 0
  fi
  printf '{"loggedIn":false,"authMethod":"none","apiProvider":"firstParty"}\n'
  exit 1;;
esac
exit 2"#;

pub(crate) struct Harness {
    db: TestDb,
    pub(crate) pool: PgPool,
    pub(crate) auth: Auth,
    /// Shares the account locks of the served engine.
    ai: Ai,
    engine: TestServer,
    pub(crate) fakes: Fakes,
}

impl Harness {
    pub(crate) async fn start() -> Self {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        Self::serve(db, pool).await
    }

    /// Migrates `pool` of `db` the rest of the way and serves it.
    pub(crate) async fn serve(db: TestDb, pool: PgPool) -> Self {
        db::migrate(&pool).await.expect("migrate test database");
        let fakes = Fakes::new();
        fakes.write("codex", CODEX);
        fakes.write("claude", CLAUDE);
        let ai = Ai::new(fakes.home()).with_bins(fakes.codex(), fakes.claude());
        let state = http::AppState::with_ai(pool.clone(), ai.clone());
        let engine = TestServer::serve(http::router(state), IngressPolicy::default()).await;
        Self {
            auth: Auth::new(pool.clone()),
            ai,
            db,
            pool,
            engine,
            fakes,
        }
    }

    pub(crate) async fn stop(self) {
        self.engine.stop().await;
        self.pool.close().await;
        self.db.drop_database().await;
    }

    pub(crate) fn addr(&self) -> SocketAddr {
        self.engine.addr()
    }

    pub(crate) async fn pair(&self, kind: Kind) -> String {
        let token = self.auth.issue(kind).await.expect("issue a pairing token");
        self.auth
            .redeem(&token, kind, IpAddr::V4(Ipv4Addr::LOCALHOST))
            .await
            .expect("redeem the pairing token")
            .key
            .clone()
    }

    /// The ID of the device holding `key`.
    pub(crate) async fn device_id(&self, key: &str) -> i64 {
        self.auth.verify(key).await.expect("an active device").id
    }

    pub(crate) async fn post(&self, key: &str, target: &str, body: &str) -> RawResponse {
        let bearer = format!("Authorization: Bearer {key}");
        support::request_with_body(self.addr(), "POST", target, &[JSON, &bearer], body).await
    }

    /// The first bot, bootstrapped by `GET /api/bots`.
    pub(crate) async fn bot(&self, key: &str) -> i64 {
        let bearer = format!("Authorization: Bearer {key}");
        let response = support::request(self.addr(), "GET", "/api/bots", &[&bearer]).await;
        assert_eq!(response.status, 200, "{}", response.body);
        parse(&response)[0]["id"].as_i64().expect("bot id")
    }

    /// Adds a bot named `name` and returns its ID.
    pub(crate) async fn add_bot(&self, key: &str, name: &str) -> i64 {
        let response = self
            .post(key, "/api/bots", &json!({ "name": name }).to_string())
            .await;
        assert_eq!(response.status, 201, "{}", response.body);
        let session = parse(&response)["session_id"].as_i64().expect("session id");
        sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&self.pool)
            .await
            .expect("bot of the new session")
    }

    pub(crate) async fn account(&self, key: &str, provider: &str, label: &str) -> i64 {
        let response = self
            .post(
                key,
                "/api/ai/accounts",
                &json!({ "provider": provider, "label": label }).to_string(),
            )
            .await;
        assert_eq!(response.status, 201, "{}", response.body);
        parse(&response)["id"].as_i64().expect("numeric account id")
    }

    pub(crate) async fn login(&self, key: &str, account: i64, action: &str) -> RawResponse {
        self.post(
            key,
            "/api/ai/login",
            &json!({ "account_id": account, "action": action }).to_string(),
        )
        .await
    }

    /// The prompt of a successful login request.
    pub(crate) async fn prompt(&self, key: &str, account: i64, action: &str) -> Value {
        let response = self.login(key, account, action).await;
        assert_eq!(response.status, 200, "{action}: {}", response.body);
        parse(&response)
    }

    /// The prompt of a successful `start` on behalf of bot `bot`.
    pub(crate) async fn start_for(&self, key: &str, account: i64, bot: i64) -> Value {
        let response = self
            .post(
                key,
                "/api/ai/login",
                &json!({ "account_id": account, "action": "start", "bot_id": bot }).to_string(),
            )
            .await;
        assert_eq!(response.status, 200, "start: {}", response.body);
        parse(&response)
    }

    /// Lets the waiting Codex login of `account` finish with `token`, or
    /// fail with `deny`.
    pub(crate) async fn approve(&self, account: i64, token: &str) {
        fs::write(self.profile_dir(account).await.join("approve"), token)
            .expect("approve the fake login");
    }

    /// Every event so far.
    pub(crate) async fn events(&self) -> Vec<v1::Event> {
        Events::new(self.pool.clone())
            .page(0)
            .await
            .expect("read events")
    }

    /// The stored `ai.default` and the device that wrote it, if any.
    pub(crate) async fn default_ai(&self) -> Option<(Value, Option<i64>)> {
        sqlx::query_as("SELECT value, updated_by FROM croffle.settings WHERE key = 'ai.default'")
            .fetch_optional(&self.pool)
            .await
            .expect("read ai.default")
    }

    /// Replaces the fake `claude` with the pinned release's prompt layout.
    fn pin_claude(&self) {
        self.fakes
            .write("claude", &PINNED_CLAUDE.replace("@URL@", PINNED_CLAUDE_URL));
    }

    pub(crate) async fn submit(&self, key: &str, account: i64, code: &str) -> RawResponse {
        self.post(
            key,
            "/api/ai/login",
            &json!({ "account_id": account, "action": "submit", "code": code }).to_string(),
        )
        .await
    }

    /// Polls until the flow leaves `waiting`.
    pub(crate) async fn finished(&self, key: &str, account: i64) -> Value {
        let deadline = Instant::now() + WAIT;
        loop {
            let prompt = self.prompt(key, account, "poll").await;
            if prompt["phase"] != "waiting" {
                return prompt;
            }
            assert!(Instant::now() < deadline, "the login ends in time");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    pub(crate) async fn remove(&self, key: &str, account: i64) -> RawResponse {
        self.post(
            key,
            "/api/ai/remove",
            &json!({ "account_id": account }).to_string(),
        )
        .await
    }

    /// The listed account `id`.
    pub(crate) async fn listed(&self, key: &str, id: i64) -> Value {
        let bearer = format!("Authorization: Bearer {key}");
        let response = support::request(self.addr(), "GET", "/api/ai", &[&bearer]).await;
        assert_eq!(response.status, 200, "{}", response.body);
        parse(&response)["accounts"]
            .as_array()
            .expect("account list")
            .iter()
            .find(|account| account["id"] == id)
            .cloned()
            .expect("the account is listed")
    }

    pub(crate) async fn profile_dir(&self, account: i64) -> PathBuf {
        let profile = data::profile(&self.pool, account)
            .await
            .expect("the account exists");
        self.fakes.home().join(profile.dir)
    }

    /// Fails if any login secret or prompt reached a table, the event log
    /// included.
    pub(crate) async fn assert_nothing_stored(&self) {
        fakes::assert_no_secret(
            &self.pool,
            &[],
            &[
                TOKEN_A,
                TOKEN_B,
                PASTED,
                DEVICE_CODE,
                "codex/device",
                "oauth/authorize",
                "fake-state",
                "Qm9ndXNQaW5uZWRGYWtl",
            ],
        )
        .await;
    }
}

pub(crate) fn parse(response: &RawResponse) -> Value {
    serde_json::from_str(&response.body).expect("JSON body")
}

pub(crate) fn ended(phase: &str) -> Value {
    json!({ "phase": phase, "url": null, "code": null })
}

#[tokio::test]
async fn codex_device_login_shows_the_vendor_prompt_to_its_device_only() {
    let harness = Harness::start().await;
    let owner = harness.pair(Kind::Device).await;
    let other = harness.pair(Kind::Device).await;
    let account = harness.account(&owner, "codex", "Work").await;

    let dir = harness.profile_dir(account).await;
    assert!(!dir.exists(), "a new account has no profile directory yet");

    let started = harness.prompt(&owner, account, "start").await;
    assert_eq!(
        started,
        json!({ "phase": "waiting", "url": CODEX_URL, "code": DEVICE_CODE }),
        "only the allowlisted page and the device code leave the CLI"
    );
    let mode = fs::metadata(&dir)
        .expect("the CLI runs in an existing profile directory")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700, "the profile directory is private");
    assert_eq!(harness.prompt(&owner, account, "poll").await, started);
    assert_eq!(harness.prompt(&owner, account, "start").await, started);

    assert_eq!(harness.login(&other, account, "poll").await.status, 403);
    assert_eq!(harness.login(&other, account, "cancel").await.status, 403);
    assert_eq!(harness.login(&other, account, "start").await.status, 409);
    assert!(dir.exists(), "another device cannot erase the profile");
    assert_eq!(harness.prompt(&owner, account, "poll").await, started);
    let removal = harness.remove(&other, account).await;
    assert_eq!(removal.status, 409, "a running login keeps the account");
    let submitted = harness.submit(&owner, account, PASTED).await;
    assert_eq!(submitted.status, 400, "Codex takes no pasted code");

    fs::write(dir.join("approve"), TOKEN_A).expect("approve the fake login");
    assert_eq!(harness.finished(&owner, account).await, ended("done"));

    let listed = harness.listed(&owner, account).await;
    assert_eq!(listed["status"], "signed_in");
    assert_eq!(listed["account_label"], Value::Null);
    assert!(listed["last_check"].is_i64());
    assert_eq!(
        fs::read_to_string(dir.join("auth.json")).expect("the CLI stored its login"),
        format!(r#"{{"token":"{TOKEN_A}"}}"#)
    );
    harness.assert_nothing_stored().await;
    harness.stop().await;
}

#[tokio::test]
async fn claude_login_takes_the_pasted_code_on_stdin() {
    let harness = Harness::start().await;
    let owner = harness.pair(Kind::Device).await;
    let other = harness.pair(Kind::Device).await;
    let account = harness.account(&owner, "claude", "Personal").await;

    let started = harness.prompt(&owner, account, "start").await;
    assert_eq!(
        started,
        json!({ "phase": "waiting", "url": CLAUDE_URL, "code": null }),
        "the manual sign-in, never the local callback"
    );
    assert_eq!(
        harness.login(&owner, account, "check").await.status,
        409,
        "only the running login records the status"
    );
    assert_eq!(
        harness.listed(&owner, account).await["status"],
        "signed_out"
    );

    assert_eq!(harness.submit(&other, account, PASTED).await.status, 403);
    assert_eq!(
        harness.submit(&owner, account, "two words").await.status,
        400
    );
    let submitted = harness.submit(&owner, account, PASTED).await;
    assert_eq!(submitted.status, 200, "{}", submitted.body);
    assert_eq!(harness.finished(&owner, account).await, ended("done"));

    let listed = harness.listed(&owner, account).await;
    assert_eq!(listed["status"], "signed_in");
    assert_eq!(listed["account_label"], EMAIL);
    assert_eq!(
        harness.prompt(&other, account, "check").await,
        ended("done")
    );
    harness.assert_nothing_stored().await;
    harness.stop().await;
}

#[tokio::test]
async fn the_pinned_claude_prompt_is_passed_on() {
    let harness = Harness::start().await;
    harness.pin_claude();
    let owner = harness.pair(Kind::Device).await;
    let account = harness.account(&owner, "claude", "Personal").await;

    assert_eq!(
        harness.prompt(&owner, account, "start").await,
        json!({ "phase": "waiting", "url": PINNED_CLAUDE_URL, "code": null }),
        "the vendor link after \"visit:\", before the paste prompt ends a line"
    );
    let submitted = harness.submit(&owner, account, PASTED).await;
    assert_eq!(submitted.status, 200, "{}", submitted.body);
    assert_eq!(harness.finished(&owner, account).await, ended("done"));
    let listed = harness.listed(&owner, account).await;
    assert_eq!(
        (&listed["status"], &listed["account_label"]),
        (&json!("signed_in"), &json!(EMAIL))
    );
    harness.assert_nothing_stored().await;
    harness.stop().await;
}

#[tokio::test]
async fn cancel_erases_a_fresh_profile_and_a_retry_signs_in() {
    let harness = Harness::start().await;
    let owner = harness.pair(Kind::Device).await;
    let account = harness.account(&owner, "codex", "Work").await;
    let dir = harness.profile_dir(account).await;

    harness.prompt(&owner, account, "start").await;
    fs::write(dir.join("partial.json"), "{}").expect("leave CLI state behind");
    assert_eq!(
        harness.prompt(&owner, account, "cancel").await,
        ended("failed")
    );
    // Checked right after the answer: the erasure is not left to the
    // background task.
    assert!(
        !dir.exists(),
        "the fresh profile is gone when cancel answers"
    );
    assert_eq!(harness.login(&owner, account, "poll").await.status, 409);
    let listed = harness.listed(&owner, account).await;
    assert_ne!(
        listed["status"], "signed_in",
        "the account stays, signed out"
    );
    assert_eq!(listed["label"], "Work");

    let restarted = harness.prompt(&owner, account, "start").await;
    assert_eq!(
        restarted,
        json!({ "phase": "waiting", "url": CODEX_URL, "code": DEVICE_CODE })
    );
    assert!(!dir.join("partial.json").exists());
    harness.approve(account, TOKEN_A).await;
    assert_eq!(harness.finished(&owner, account).await, ended("done"));
    assert_eq!(harness.listed(&owner, account).await["status"], "signed_in");
    harness.assert_nothing_stored().await;
    harness.stop().await;
}

#[tokio::test]
async fn a_new_login_never_erases_an_existing_one() {
    let harness = Harness::start().await;
    let owner = harness.pair(Kind::Device).await;
    let account = harness.account(&owner, "codex", "Work").await;
    let dir = harness.profile_dir(account).await;
    harness.prompt(&owner, account, "start").await;
    harness.approve(account, TOKEN_A).await;
    assert_eq!(harness.finished(&owner, account).await, ended("done"));
    let stored = || fs::read_to_string(dir.join("auth.json")).expect("the old login stays");

    // Signing in again, then cancelling.
    assert_eq!(
        harness.prompt(&owner, account, "start").await["phase"],
        "waiting"
    );
    assert_eq!(
        harness.prompt(&owner, account, "cancel").await,
        ended("failed")
    );
    assert!(stored().contains(TOKEN_A));
    assert_eq!(
        harness.prompt(&owner, account, "check").await,
        ended("done")
    );
    assert_eq!(harness.listed(&owner, account).await["status"], "signed_in");

    // Signing in again, then failing at the vendor.
    harness.prompt(&owner, account, "start").await;
    harness.approve(account, "deny").await;
    assert_eq!(harness.finished(&owner, account).await, ended("failed"));
    assert!(stored().contains(TOKEN_A));
    assert_eq!(
        harness.prompt(&owner, account, "check").await,
        ended("done")
    );

    // Cancelling after the CLI is gone keeps the login too.
    assert_eq!(
        harness.prompt(&owner, account, "cancel").await,
        ended("failed")
    );
    assert!(stored().contains(TOKEN_A));
    harness.assert_nothing_stored().await;
    harness.stop().await;
}

#[tokio::test]
async fn a_finished_login_wins_over_cancel() {
    let harness = Harness::start().await;
    let owner = harness.pair(Kind::Device).await;
    let account = harness.account(&owner, "codex", "Work").await;
    let dir = harness.profile_dir(account).await;
    harness.prompt(&owner, account, "start").await;
    harness.approve(account, TOKEN_A).await;
    assert_eq!(harness.finished(&owner, account).await, ended("done"));

    assert_eq!(
        harness.prompt(&owner, account, "cancel").await,
        ended("done"),
        "a late cancel reports the finished sign-in"
    );
    assert!(dir.join("auth.json").exists(), "the new login is kept");
    assert_eq!(harness.listed(&owner, account).await["status"], "signed_in");
    assert_eq!(harness.login(&owner, account, "poll").await.status, 409);
    harness.stop().await;
}

#[tokio::test]
async fn a_failed_status_check_reports_signed_out() {
    let harness = Harness::start().await;
    let owner = harness.pair(Kind::Device).await;
    let account = harness.account(&owner, "codex", "Work").await;
    let dir = harness.profile_dir(account).await;
    harness.prompt(&owner, account, "start").await;
    harness.approve(account, TOKEN_A).await;
    assert_eq!(harness.finished(&owner, account).await, ended("done"));

    // The vendor login is gone, as after a sign-out elsewhere.
    fs::remove_file(dir.join("auth.json")).expect("drop the fake login");
    assert_eq!(
        harness.prompt(&owner, account, "check").await,
        ended("failed")
    );
    let listed = harness.listed(&owner, account).await;
    assert_eq!(listed["status"], "signed_out");
    assert!(listed["last_check"].is_i64());
    assert!(dir.exists(), "a check never erases the profile");
    harness.stop().await;
}

#[tokio::test]
async fn a_wrong_code_fails_the_login() {
    let harness = Harness::start().await;
    let owner = harness.pair(Kind::Device).await;
    let account = harness.account(&owner, "claude", "Personal").await;
    harness.prompt(&owner, account, "start").await;
    let submitted = harness.submit(&owner, account, "wrong-code").await;
    assert_eq!(submitted.status, 200, "{}", submitted.body);
    assert_eq!(harness.finished(&owner, account).await, ended("failed"));
    assert!(
        !harness.profile_dir(account).await.exists(),
        "a failed first login leaves no profile behind"
    );
    assert_eq!(harness.submit(&owner, account, PASTED).await.status, 409);
    assert_ne!(harness.listed(&owner, account).await["status"], "signed_in");
    harness.stop().await;
}

#[tokio::test]
async fn accounts_of_one_provider_keep_separate_logins() {
    let harness = Harness::start().await;
    let device = harness.pair(Kind::Device).await;
    let first = harness.account(&device, "codex", "First").await;
    let second = harness.account(&device, "codex", "Second").await;

    harness.prompt(&device, first, "start").await;
    harness.prompt(&device, second, "start").await;
    let (first_dir, second_dir) = (
        harness.profile_dir(first).await,
        harness.profile_dir(second).await,
    );
    assert_ne!(first_dir, second_dir);
    fs::write(second_dir.join("approve"), TOKEN_B).expect("approve the second login");
    assert_eq!(harness.finished(&device, second).await, ended("done"));
    assert_eq!(harness.listed(&device, first).await["status"], "signed_out");
    fs::write(first_dir.join("approve"), TOKEN_A).expect("approve the first login");
    assert_eq!(harness.finished(&device, first).await, ended("done"));

    let stored = |dir: &PathBuf| fs::read_to_string(dir.join("auth.json")).expect("auth.json");
    assert!(stored(&first_dir).contains(TOKEN_A) && !stored(&first_dir).contains(TOKEN_B));
    assert!(stored(&second_dir).contains(TOKEN_B) && !stored(&second_dir).contains(TOKEN_A));

    let removed = harness.remove(&device, first).await;
    assert_eq!(removed.status, 200, "{}", removed.body);
    assert!(!first_dir.exists(), "removal deletes the login files");
    assert_eq!(harness.login(&device, first, "check").await.status, 400);
    assert_eq!(
        harness.prompt(&device, second, "check").await,
        ended("done")
    );
    assert!(stored(&second_dir).contains(TOKEN_B));
    harness.assert_nothing_stored().await;
    harness.stop().await;
}

#[tokio::test]
async fn a_new_login_drops_the_old_account_label() {
    const OLD: &str = "old-owner@example.com";
    let harness = Harness::start().await;
    let device = harness.pair(Kind::Device).await;
    let account = harness.account(&device, "codex", "Work").await;
    let dir = harness.profile_dir(account).await;
    harness.prompt(&device, account, "start").await;
    fs::write(dir.join("approve"), TOKEN_A).expect("approve the first login");
    assert_eq!(harness.finished(&device, account).await, ended("done"));
    // What a run's `account/read` records for the first sign-in.
    data::checked(&harness.pool, account, true, Some(OLD))
        .await
        .expect("record the label");

    // A run or check using the account refuses a new login and keeps the
    // metadata as it is.
    let hold = harness.ai.hold(account).await;
    assert_eq!(harness.login(&device, account, "start").await.status, 409);
    let listed = harness.listed(&device, account).await;
    assert_eq!(
        (&listed["status"], &listed["account_label"]),
        (&json!("signed_in"), &json!(OLD))
    );
    drop(hold);

    let restarted = harness.prompt(&device, account, "start").await;
    assert_eq!(restarted["phase"], "waiting");
    let listed = harness.listed(&device, account).await;
    assert_eq!(
        (&listed["status"], &listed["account_label"]),
        (&json!("signed_out"), &Value::Null),
        "the old identity is gone as soon as the new login starts"
    );
    fs::write(dir.join("approve"), TOKEN_B).expect("approve the second login");
    assert_eq!(harness.finished(&device, account).await, ended("done"));
    let listed = harness.listed(&device, account).await;
    assert_eq!(
        (&listed["status"], &listed["account_label"]),
        (&json!("signed_in"), &Value::Null),
        "Codex status names no account, so none is shown until a run reads it"
    );
    fakes::assert_no_secret(&harness.pool, &[], &[OLD]).await;
    harness.assert_nothing_stored().await;
    harness.stop().await;
}

#[tokio::test]
async fn cancel_and_revocation_stop_the_login() {
    let harness = Harness::start().await;
    let owner = harness.pair(Kind::Device).await;
    let other = harness.pair(Kind::Device).await;
    let account = harness.account(&owner, "claude", "Personal").await;

    harness.prompt(&owner, account, "start").await;
    assert_eq!(
        harness.prompt(&owner, account, "cancel").await,
        ended("failed")
    );
    assert!(
        !harness.profile_dir(account).await.exists(),
        "cancel erases a profile that never signed in before answering"
    );
    assert_eq!(harness.login(&owner, account, "poll").await.status, 409);
    assert_eq!(harness.login(&owner, account, "cancel").await.status, 409);
    let restarted = harness.prompt(&owner, account, "start").await;
    assert_eq!(restarted["phase"], "waiting");

    let owner_id = harness
        .auth
        .verify(&owner)
        .await
        .expect("the owner is active")
        .id;
    harness
        .auth
        .revoke(owner_id)
        .await
        .expect("revoke the owner");
    // The flow notices the revocation within about a second, stops the CLI,
    // erases the profile that never signed in, and releases the account.
    let deadline = Instant::now() + WAIT;
    let dir = harness.profile_dir(account).await;
    while dir.exists() {
        assert!(Instant::now() < deadline, "the revoked login cleans up");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    loop {
        let removal = harness.remove(&other, account).await;
        if removal.status == 200 {
            break;
        }
        assert_eq!(removal.status, 409, "{}", removal.body);
        assert!(Instant::now() < deadline, "the revoked login ends in time");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!dir.exists(), "removal deletes the profile directory");
    harness.stop().await;
}

#[tokio::test]
async fn login_requests_are_strict() {
    let harness = Harness::start().await;
    let device = harness.pair(Kind::Device).await;
    let node = harness.pair(Kind::Node).await;
    let account = harness.account(&device, "codex", "Work").await;
    let bot = harness.bot(&device).await;

    for body in [
        json!({ "account_id": 0, "action": "check" }),
        json!({ "account_id": -1, "action": "check" }),
        json!({ "account_id": account + 1000, "action": "check" }),
        json!({ "account_id": account + 1000, "action": "start" }),
        json!({ "account_id": account, "action": "open" }),
        json!({ "account_id": account, "action": "start", "code": PASTED }),
        json!({ "account_id": account, "action": "submit" }),
        json!({ "account_id": account, "action": "poll", "extra": true }),
        json!({ "account_id": "1", "action": "poll" }),
        json!({ "action": "poll" }),
        json!({ "account_id": account, "action": "start", "bot_id": 0 }),
        json!({ "account_id": account, "action": "start", "bot_id": -1 }),
        json!({ "account_id": account, "action": "start", "bot_id": "1" }),
        json!({ "account_id": account, "action": "start", "bot_id": bot + 1000 }),
        json!({ "account_id": account, "action": "poll", "bot_id": bot }),
        json!({ "account_id": account, "action": "cancel", "bot_id": bot }),
        json!({ "account_id": account, "action": "check", "bot_id": bot }),
        json!({ "account_id": account, "action": "submit", "code": PASTED, "bot_id": bot }),
    ] {
        let response = harness
            .post(&device, "/api/ai/login", &body.to_string())
            .await;
        assert_eq!(response.status, 400, "{body}: {}", response.body);
    }
    assert_eq!(harness.login(&device, account, "poll").await.status, 409);
    assert_eq!(harness.login(&node, account, "start").await.status, 403);
    let anonymous = support::request_with_body(
        harness.addr(),
        "POST",
        "/api/ai/login",
        &[JSON],
        &json!({ "account_id": account, "action": "start" }).to_string(),
    )
    .await;
    assert_eq!(anonymous.status, 401);
    assert!(
        harness.fakes.profiles().is_empty(),
        "refused requests never create a profile"
    );
    harness.stop().await;
}
