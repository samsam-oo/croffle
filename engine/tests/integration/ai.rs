//! AI accounts end to end with fake vendor CLIs: Codex app-server and
//! Claude Code stream-json turns streamed into the event log, resumed per
//! account, falling back across accounts and providers on auth and limit
//! failures, bounded by idle and total limits, cancelled, gated tool calls,
//! account removal, and a real engine process whose tables and logs never
//! hold a fake token, sign-in link, or code. The fakes are in
//! [`crate::fakes`]; no test runs a real CLI or uses a real credential.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use croffle_engine::ai::Ai;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::chat::Chat;
use croffle_engine::config::ApprovalMode;
use croffle_engine::events::Events;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::nodes::Hub;
use croffle_engine::socket::PROTOCOL;
use croffle_engine::{Fault, db};
use croffle_proto::v1::envelope::Payload;
use croffle_proto::v1::{self, Envelope};
use croffle_proto::{decode_envelope, encode_envelope};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::SEC_WEBSOCKET_PROTOCOL;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::fakes::{
    self, CLAUDE_ALPHA, CLAUDE_BRAVO, CLAUDE_CODE, CLAUDE_STATE, CLAUDE_URL, CODEX_ALPHA,
    CODEX_BRAVO, CODEX_CODE, CODEX_URL, Fakes, TOKEN_A, TOKEN_B,
};
use crate::support::{RawResponse, TestDb, TestServer, request, request_with_body};

/// Longest wait for a turn, a login, or a fake to react.
const WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(50);
const JSON: &str = "Content-Type: application/json";
/// Generous limits for tests that do not exercise them.
const IDLE: Duration = Duration::from_secs(20);
const MAX: Duration = Duration::from_secs(60);
/// Prefix of the per-attempt helper credential; never stored or logged.
const RUN_TOKEN: &str = "croffle_run_";
/// Text of the streamed credential the `leak` plan tries to slip out.
const LEAKED: &str = "refresh_token";

/// A migrated database, fake CLIs, the AI runtime over them, a chat, the
/// API served in-process, and one paired device with the default bot.
struct Env {
    db: TestDb,
    pool: PgPool,
    fakes: Fakes,
    ai: Ai,
    events: Events,
    chat: Chat,
    auth: Auth,
    server: TestServer,
    device: i64,
    key: String,
    bot: i64,
    session: i64,
}

impl Env {
    async fn start() -> Self {
        Self::with_limits(IDLE, MAX).await
    }

    /// An env whose risky actions wait for a device's decision.
    async fn manual() -> Self {
        Self::with(IDLE, MAX, ApprovalMode::Manual).await
    }

    async fn with_limits(idle: Duration, max: Duration) -> Self {
        Self::with(idle, max, ApprovalMode::default()).await
    }

    async fn with(idle: Duration, max: Duration, mode: ApprovalMode) -> Self {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        db::migrate(&pool).await.expect("migrate test database");
        let fakes = Fakes::new();
        fakes.install();
        let ai = Ai::new(fakes.home())
            .with_bins(fakes.codex(), fakes.claude())
            .with_limits(idle, max);
        let events = Events::new(pool.clone());
        let chat = Chat::new(pool.clone(), events.clone(), ai.clone(), Hub::default())
            .with_approval_mode(mode);
        let state = AppState::with_ai(pool.clone(), ai.clone()).with_approval_mode(mode);
        let server = TestServer::serve(http::router(state), IngressPolicy::default()).await;
        let auth = Auth::new(pool.clone());
        let token = auth.issue(Kind::Device).await.expect("issue pairing token");
        let credentials = auth
            .redeem(
                &token,
                Kind::Device,
                IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)),
            )
            .await
            .expect("redeem pairing token");
        chat.bootstrap(credentials.id).await.expect("bootstrap");
        let bot = chat
            .list(credentials.id)
            .await
            .expect("list bots")
            .into_iter()
            .next()
            .expect("default bot");
        Self {
            db,
            pool,
            fakes,
            ai,
            events,
            chat,
            auth,
            server,
            device: credentials.id,
            key: credentials.key,
            bot: bot.id,
            session: bot.session_id,
        }
    }

    fn addr(&self) -> SocketAddr {
        self.server.addr()
    }

    fn bearer(&self) -> String {
        format!("Authorization: Bearer {}", self.key)
    }

    async fn post(&self, path: &str, body: &Value) -> RawResponse {
        request_with_body(
            self.addr(),
            "POST",
            path,
            &[JSON, &self.bearer()],
            &body.to_string(),
        )
        .await
    }

    /// `GET /api/ai`.
    async fn overview(&self) -> Value {
        let response = request(self.addr(), "GET", "/api/ai", &[&self.bearer()]).await;
        assert_eq!(response.status, 200, "{response:?}");
        serde_json::from_str(&response.body).expect("JSON overview")
    }

    /// Adds a bot and returns its ID and session.
    async fn bot(&self, name: &str) -> (i64, i64) {
        let session = self.chat.create(self.device, name).await.expect("add bot");
        let bot = self
            .chat
            .list(self.device)
            .await
            .expect("list bots")
            .into_iter()
            .find(|bot| bot.session_id == session)
            .expect("new bot listed");
        (bot.id, session)
    }

    /// Adds an account without a login; returns its ID and directory name.
    async fn account(&self, provider: &str, label: &str) -> (i64, String) {
        let response = self
            .post(
                "/api/ai/accounts",
                &json!({"provider": provider, "label": label}),
            )
            .await;
        assert_eq!(response.status, 201, "{response:?}");
        let id = serde_json::from_str::<Value>(&response.body).expect("JSON")["id"]
            .as_i64()
            .expect("numeric account ID");
        let dir: String = sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .expect("read account directory");
        (id, dir)
    }

    /// Adds an account whose profile the fake CLI considers signed in
    /// with `token`.
    async fn signed_in(&self, provider: &str, label: &str, token: &str) -> (i64, String) {
        let (id, dir) = self.account(provider, label).await;
        self.fakes.sign_in(provider, &dir, token);
        (id, dir)
    }

    async fn choose(&self, bot: i64, provider: &str, model: &str, accounts: &[i64]) {
        self.post(
            "/api/ai/settings",
            &json!({"bot_id": bot, "provider": provider, "model": model, "accounts": accounts}),
        )
        .await
        .assert_json(200, r#"{"ok":true}"#);
    }

    async fn remove(&self, account: i64) -> RawResponse {
        self.post("/api/ai/remove", &json!({"account_id": account}))
            .await
    }

    async fn say(&self, text: &str) -> Turn {
        self.say_in(self.session, text).await
    }

    /// Sends `text` to `session` and returns the session's events it
    /// caused; the turn is finished when `send` returns.
    async fn say_in(&self, session: i64, text: &str) -> Turn {
        let before = self.events.latest().await.expect("latest cursor");
        let sent = self
            .chat
            .send(self.device, session, text, &Channels::default())
            .await;
        assert!(matches!(sent, Ok(None)), "chat answered: {sent:?}");
        Turn::after(&self.events, before, session).await
    }

    /// Starts `text` in the background; the task answers `send`.
    fn spawn(&self, text: &str) -> tokio::task::JoinHandle<Result<(), Fault>> {
        let (chat, device, session, text) = (
            self.chat.clone(),
            self.device,
            self.session,
            text.to_owned(),
        );
        tokio::spawn(async move {
            chat.send(device, session, &text, &Channels::default())
                .await
                .map(|_| ())
        })
    }

    /// Waits for an event of `kind` in the default session after `after`.
    async fn wait_for(&self, after: i64, kind: &str) -> v1::Event {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let events = Turn::after(&self.events, after, self.session).await.events;
            if let Some(event) = events.into_iter().find(|event| event.kind == kind) {
                return event;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "no {kind} event in time"
            );
            tokio::time::sleep(POLL).await;
        }
    }

    /// (session, account, remote) of every resumable provider session.
    async fn remotes(&self) -> Vec<(i64, i64, String)> {
        sqlx::query_as(
            "SELECT session_id, account_id, remote FROM croffle.ai_sessions \
             ORDER BY session_id, account_id",
        )
        .fetch_all(&self.pool)
        .await
        .expect("read provider sessions")
    }

    async fn ai_turn(&self) -> Option<i64> {
        sqlx::query_scalar("SELECT ai_turn FROM croffle.sessions WHERE id = $1")
            .bind(self.session)
            .fetch_one(&self.pool)
            .await
            .expect("read session")
    }

    /// The fake's run-time helper directory (`/tmp/croffle-…`), taken
    /// from the first `PATH` entry of the last run of `provider` as
    /// `account`.
    fn helper_dir(&self, provider: &str, account: &str) -> PathBuf {
        let path = var(&self.fakes.env(provider, account), "PATH");
        let first = path.split(':').next().expect("PATH has entries");
        Path::new(first)
            .parent()
            .expect("helper bin has a parent")
            .to_owned()
    }

    /// Checks that no table holds a fake token, sign-in value, or helper
    /// credential, then drops everything.
    async fn finish(self, extra: &[&str]) {
        let mut needles = vec![
            TOKEN_A,
            TOKEN_B,
            RUN_TOKEN,
            CODEX_CODE,
            CLAUDE_CODE,
            CLAUDE_STATE,
        ];
        needles.extend_from_slice(extra);
        fakes::assert_no_secret(&self.pool, &[], &needles).await;
        self.server.stop().await;
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

/// The events of one session after a cursor.
struct Turn {
    events: Vec<v1::Event>,
}

impl Turn {
    async fn after(events: &Events, after: i64, session: i64) -> Self {
        let mut all = Vec::new();
        let mut cursor = after;
        loop {
            let page = events.page(cursor).await.expect("read events");
            let Some(last) = page.last() else { break };
            cursor = last.cursor;
            all.extend(page.into_iter().filter(|event| event.session_id == session));
        }
        Self { events: all }
    }

    fn kinds(&self) -> Vec<&str> {
        self.events
            .iter()
            .map(|event| event.kind.as_str())
            .collect()
    }

    fn texts(&self, kind: &str) -> Vec<&str> {
        self.events
            .iter()
            .filter(|event| event.kind == kind)
            .map(|event| event.text.as_str())
            .collect()
    }

    fn fallbacks(&self) -> Vec<&str> {
        self.texts("ai_fallback")
    }

    /// The one terminal event: kind and text.
    fn terminal(&self) -> (&str, &str) {
        let ends: Vec<&v1::Event> = self
            .events
            .iter()
            .filter(|event| {
                ["assistant", "ai_cancelled", "ai_failed"].contains(&event.kind.as_str())
            })
            .collect();
        assert_eq!(ends.len(), 1, "one terminal event: {:?}", self.kinds());
        (ends[0].kind.as_str(), ends[0].text.as_str())
    }

    /// A completed turn: the user message, `ai_started` with empty text,
    /// deltas that are a prefix of the reply, and the reply itself.
    fn assert_reply(&self, expected: &str) {
        let kinds = self.kinds();
        assert_eq!(kinds.first(), Some(&"user"), "{kinds:?}");
        assert_eq!(self.texts("ai_started"), [""], "{kinds:?}");
        assert_eq!(self.terminal().0, "assistant", "{kinds:?}");
        let reply: String = self
            .events
            .iter()
            .filter(|event| event.kind == "assistant_part" || event.kind == "assistant")
            .map(|event| event.text.as_str())
            .collect();
        assert_eq!(reply, expected, "{kinds:?}");
        let streamed: String = self.texts("ai_delta").concat();
        assert!(
            expected.starts_with(&streamed),
            "{streamed:?} streams {expected:?}"
        );
        assert_eq!(kinds.last(), Some(&"assistant"), "{kinds:?}");
    }

    fn assert_failed(&self, code: &str) {
        assert_eq!(self.terminal(), ("ai_failed", code), "{:?}", self.kinds());
        assert!(self.texts("assistant_part").is_empty());
    }
}

/// Value of `name` in a recorded environment.
fn var(env: &[(String, String)], name: &str) -> String {
    env.iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| panic!("{name} set"))
}

fn same(left: &str, right: &Path) -> bool {
    Path::new(left).canonicalize().ok() == right.canonicalize().ok()
}

/// The last run of `provider` as `account` saw exactly the scrubbed
/// environment of its own profile `dir`, with the helper variables, and
/// nothing of profile `other`.
fn assert_isolated(env: &Env, provider: &str, account: &str, dir: &str, other: &str) {
    let vars = env.fakes.env(provider, account);
    let profile = env.fakes.home().join(dir);
    assert!(same(&var(&vars, "HOME"), &profile));
    assert!(same(&var(&vars, "TMPDIR"), &profile.join("tmp")));
    assert_eq!(var(&vars, "BROWSER"), "true");
    assert_eq!(var(&vars, "NO_COLOR"), "1");
    let mut allowed = vec![
        "PATH",
        "HOME",
        "TMPDIR",
        "BROWSER",
        "NO_COLOR",
        "CROFFLE_HELPER_SOCKET",
        "CROFFLE_HELPER_TOKEN",
        "CROFFLE_HELPER_BOT",
        "CROFFLE_HELPER_SESSION",
        // Set by the shell itself.
        "PWD",
        "OLDPWD",
        "SHLVL",
        "_",
    ];
    if provider == "codex" {
        assert!(same(&var(&vars, "CODEX_HOME"), &profile));
        allowed.push("CODEX_HOME");
    } else {
        assert!(same(&var(&vars, "CLAUDE_CONFIG_DIR"), &profile));
        assert_eq!(var(&vars, "DISABLE_AUTOUPDATER"), "1");
        assert_eq!(var(&vars, "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"), "1");
        allowed.extend([
            "CLAUDE_CONFIG_DIR",
            "DISABLE_AUTOUPDATER",
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
        ]);
    }
    for (key, value) in &vars {
        assert!(allowed.contains(&key.as_str()), "unexpected variable {key}");
        assert!(!value.contains(other), "{key} names another profile");
    }
    for helper in [
        "CROFFLE_HELPER_SOCKET",
        "CROFFLE_HELPER_TOKEN",
        "CROFFLE_HELPER_BOT",
        "CROFFLE_HELPER_SESSION",
    ] {
        assert_eq!(var(&vars, helper), "<redacted>", "{helper} set for the run");
    }
    let path = var(&vars, "PATH");
    let entries: Vec<&str> = path.split(':').collect();
    assert!(
        entries[0].starts_with("/tmp/croffle-") && entries[0].ends_with("/bin"),
        "{path}"
    );
    assert!(path.ends_with(":/usr/local/bin:/usr/bin:/bin"), "{path}");
    assert!(entries.iter().all(|entry| entry.starts_with('/')), "{path}");
    let cwd = env.fakes.record(&format!("cwd-{provider}-{account}"));
    assert!(same(cwd.trim(), &env.fakes.home().join("work")), "{cwd}");
    assert!(
        !env.helper_dir(provider, account).exists(),
        "helper directory removed after the run"
    );
}

/// A status probe or login of the fake saw no helper variable.
fn assert_no_helper(env: &Env, record: &str) {
    let text = env.fakes.record(record);
    assert!(!text.is_empty(), "{record} recorded");
    assert!(!text.contains("CROFFLE_"), "{record} sees helper variables");
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_streams_resumes_and_keeps_accounts_apart() {
    let env = Env::start().await;
    let (alpha, alpha_dir) = env.signed_in("codex", "Work", TOKEN_A).await;
    let (bravo, bravo_dir) = env.signed_in("codex", "Home", TOKEN_B).await;
    let (second, second_session) = env.bot("Second").await;
    env.choose(env.bot, "codex", "gpt-fake-1", &[alpha]).await;
    env.choose(second, "codex", "", &[bravo]).await;

    env.say("say hello")
        .await
        .assert_reply("Hello from alpha\n\nBye.");
    env.say("again")
        .await
        .assert_reply("Hello from alpha\n\nBye.");
    env.say_in(second_session, "hi")
        .await
        .assert_reply("Hello from bravo\n\nBye.");

    assert_eq!(
        env.fakes.lines("threads-codex"),
        [
            format!("alpha start {CODEX_ALPHA} gpt-fake-1"),
            format!("alpha resume {CODEX_ALPHA} gpt-fake-1"),
            format!("bravo start {CODEX_BRAVO} -"),
        ]
    );
    assert_eq!(
        env.remotes().await,
        [
            (env.session, alpha, CODEX_ALPHA.to_owned()),
            (second_session, bravo, CODEX_BRAVO.to_owned()),
        ]
    );
    assert!(
        env.fakes
            .record("turn-codex-alpha")
            .contains(r#""text":"again""#)
    );
    // The local command approval the CLI asked for was declined.
    let approval = env.fakes.record("approval-codex-alpha");
    assert!(
        approval.contains(r#""id":"a1""#) && approval.contains(r#""decline""#),
        "{approval}"
    );
    let argv = env.fakes.lines("argv-codex-alpha");
    assert_eq!(argv[..3], ["app-server", "--listen", "stdio://"]);
    for feature in ["shell_tool", "unified_exec"] {
        assert!(argv.iter().any(|arg| arg == feature), "{feature} disabled");
    }
    assert!(
        !argv.iter().any(|arg| arg == "code_mode_host"),
        "code mode carries the croffle tool"
    );

    // Each account ran in its own profile and saw only its own login.
    assert_isolated(&env, "codex", "alpha", &alpha_dir, &bravo_dir);
    assert_isolated(&env, "codex", "bravo", &bravo_dir, &alpha_dir);
    let (alpha_files, bravo_files) = (
        env.fakes.profile_files(&alpha_dir),
        env.fakes.profile_files(&bravo_dir),
    );
    assert!(alpha_files.contains(TOKEN_A) && !alpha_files.contains(TOKEN_B));
    assert!(bravo_files.contains(TOKEN_B) && !bravo_files.contains(TOKEN_A));
    assert_no_helper(&env, "env-codex-alpha-status");

    // Every run was preceded by a status probe of its account.
    let calls = env.fakes.lines("calls-codex");
    assert_eq!(
        calls,
        [
            "alpha login status",
            "alpha app-server --listen",
            "alpha login status",
            "alpha app-server --listen",
            "bravo login status",
            "bravo app-server --listen",
        ]
    );
    let overview = env.overview().await;
    for account in overview["accounts"].as_array().expect("accounts") {
        assert_eq!(account["status"], "signed_in", "{overview}");
        assert!(account["last_check"].is_i64(), "{overview}");
        assert_eq!(account["account_label"], Value::Null, "{overview}");
    }
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_streams_resumes_and_answers_its_control_requests() {
    let env = Env::start().await;
    let (alpha, alpha_dir) = env.signed_in("claude", "Work", TOKEN_A).await;
    let (bravo, bravo_dir) = env.signed_in("claude", "Home", TOKEN_B).await;
    let (second, second_session) = env.bot("Second").await;
    env.choose(env.bot, "claude", "claude-fake-1", &[alpha])
        .await;
    env.choose(second, "claude", "", &[bravo]).await;

    let first = env.say("say hello").await;
    first.assert_reply("Hello from alpha");
    env.say("again").await.assert_reply("Hello from alpha");
    env.say_in(second_session, "hi")
        .await
        .assert_reply("Hello from bravo");
    for event in &first.events {
        for hidden in ["subagent noise", "hidden thought"] {
            assert!(!event.text.contains(hidden), "{hidden} shown");
        }
    }

    assert_eq!(
        env.fakes.lines("threads-claude"),
        [
            format!("alpha start {CLAUDE_ALPHA} claude-fake-1"),
            format!("alpha resume {CLAUDE_ALPHA} claude-fake-1"),
            format!("bravo start {CLAUDE_BRAVO} -"),
        ]
    );
    assert_eq!(
        env.remotes().await,
        [
            (env.session, alpha, CLAUDE_ALPHA.to_owned()),
            (second_session, bravo, CLAUDE_BRAVO.to_owned()),
        ]
    );
    let mut expected: Vec<String> = [
        "-p",
        "--verbose",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--include-partial-messages",
        "--setting-sources=",
        "--disable-slash-commands",
        "--permission-mode=dontAsk",
        "--tools=",
        "--allowedTools=mcp__croffle__croffle",
        "--strict-mcp-config",
        r#"--mcp-config={"mcpServers":{"croffle":{"type":"sdk","name":"croffle"}}}"#,
        "--model=claude-fake-1",
    ]
    .map(str::to_owned)
    .to_vec();
    expected.push(format!("--resume={CLAUDE_ALPHA}"));
    assert_eq!(env.fakes.lines("argv-claude-alpha"), expected);
    let turn = env.fakes.record("turn-claude-alpha");
    assert!(
        turn.contains(r#""type":"user""#) && turn.contains("again"),
        "{turn}"
    );

    // The SDK MCP server answered initialize, the notification, and
    // tools/list with exactly the croffle tool; local tools were denied.
    let mcp = env.fakes.lines("mcp-claude-alpha");
    assert_eq!(mcp.len(), 6, "{mcp:?}");
    assert!(
        mcp[0].contains(r#""serverInfo""#) && mcp[0].contains(r#""name":"croffle""#),
        "{mcp:?}"
    );
    assert!(
        mcp[0].contains(r#""request_id":"0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d4b01""#),
        "{mcp:?}"
    );
    assert!(
        mcp[2].contains(r#""name":"croffle""#) && mcp[2].contains(r#""inputSchema""#),
        "{mcp:?}"
    );
    let permission = env.fakes.record("permission-claude-alpha");
    assert!(permission.contains(r#""behavior":"deny""#), "{permission}");

    assert_isolated(&env, "claude", "alpha", &alpha_dir, &bravo_dir);
    assert_isolated(&env, "claude", "bravo", &bravo_dir, &alpha_dir);
    let (alpha_files, bravo_files) = (
        env.fakes.profile_files(&alpha_dir),
        env.fakes.profile_files(&bravo_dir),
    );
    assert!(alpha_files.contains(TOKEN_A) && !alpha_files.contains(TOKEN_B));
    assert!(bravo_files.contains(TOKEN_B) && !bravo_files.contains(TOKEN_A));
    assert_no_helper(&env, "env-claude-alpha-status");

    let overview = env.overview().await;
    let labels: Vec<&Value> = overview["accounts"]
        .as_array()
        .expect("accounts")
        .iter()
        .map(|account| &account["account_label"])
        .collect();
    assert_eq!(
        labels,
        [&json!("alpha@example.com"), &json!("bravo@example.com")]
    );
    env.finish(&[]).await;
}

/// Auth, rate, and quota failures before any output move on to the next
/// account in the bot's order, across providers, with an `ai_fallback`
/// event naming it; signed-out accounts are skipped, and so is any other
/// failure before output; a failure after output ends the turn.
#[tokio::test(flavor = "multi_thread")]
async fn failures_before_output_fall_back_across_accounts_and_providers() {
    let env = Env::start().await;
    let (codex_a, _) = env.signed_in("codex", "Codex A", TOKEN_A).await;
    let (codex_b, _) = env.signed_in("codex", "Codex B", TOKEN_B).await;
    let (claude_a, _) = env.signed_in("claude", "Claude A", TOKEN_A).await;
    let (claude_b, _) = env.signed_in("claude", "Claude B", TOKEN_B).await;
    let (signed_out, _) = env.account("codex", "Codex E").await;
    let bot = env.bot;

    // A quota failure switches to the next account of the same provider,
    // which still gets the bot's model.
    env.fakes.plan("codex", TOKEN_A, "limit");
    env.choose(bot, "codex", "gpt-fake-1", &[codex_a, codex_b])
        .await;
    let turn = env.say("one").await;
    assert_eq!(turn.fallbacks(), [format!("codex:{codex_b}")]);
    turn.assert_reply("Hello from bravo\n\nBye.");
    assert_eq!(
        env.fakes.lines("threads-codex").last().map(String::as_str),
        Some(format!("bravo start {CODEX_BRAVO} gpt-fake-1").as_str())
    );
    // The fallback event comes after the turn started and before output.
    let kinds = turn.kinds();
    let fallback = kinds.iter().position(|kind| *kind == "ai_fallback");
    let started = kinds.iter().position(|kind| *kind == "ai_started");
    let delta = kinds.iter().position(|kind| *kind == "ai_delta");
    assert!(started < fallback && delta.is_none_or(|delta| fallback < Some(delta)));

    // An auth failure switches providers; the other provider runs with
    // its default model.
    for plan in ["unauth", "retrying"] {
        env.fakes.plan("codex", TOKEN_A, plan);
        env.choose(bot, "codex", "gpt-fake-1", &[codex_a, claude_a])
            .await;
        let turn = env.say(plan).await;
        assert_eq!(turn.fallbacks(), [format!("claude:{claude_a}")], "{plan}");
        turn.assert_reply("Hello from alpha");
        // The first Claude Code turn of the session starts, later ones
        // resume.
        let kind = if plan == "unauth" { "start" } else { "resume" };
        assert_eq!(
            env.fakes.lines("threads-claude").last(),
            Some(&format!("alpha {kind} {CLAUDE_ALPHA} -"))
        );
        env.fakes.assert_stopped("codex", "alpha").await;
    }

    // A signed-out account is skipped after a status probe; a rejected
    // HTTP stream (429) moves on too.
    env.fakes.plan("codex", TOKEN_A, "throttled");
    env.choose(bot, "codex", "", &[signed_out, codex_a, claude_b])
        .await;
    let turn = env.say("two").await;
    assert_eq!(
        turn.fallbacks(),
        [format!("codex:{codex_a}"), format!("claude:{claude_b}")]
    );
    turn.assert_reply("Hello from bravo");
    let calls = env.fakes.lines("calls-codex");
    assert!(calls.iter().any(|call| call == "none login status"));
    assert!(!calls.iter().any(|call| call.starts_with("none app-server")));

    // Claude Code limits fall back to Codex.
    for plan in ["limit", "throttled"] {
        env.fakes.plan("claude", TOKEN_A, plan);
        env.choose(bot, "claude", "claude-fake-1", &[claude_a, codex_b])
            .await;
        let turn = env.say(plan).await;
        assert_eq!(turn.fallbacks(), [format!("codex:{codex_b}")], "{plan}");
        turn.assert_reply("Hello from bravo\n\nBye.");
        assert_eq!(
            env.fakes.lines("threads-codex").last().map(String::as_str),
            Some(format!("bravo resume {CODEX_BRAVO} -").as_str())
        );
    }
    env.fakes.plan("claude", TOKEN_A, "unauth");
    let turn = env.say("auth").await;
    assert_eq!(turn.fallbacks(), [format!("codex:{codex_b}")]);

    // Exhausted: the last failure ends the turn.
    env.fakes.plan("codex", TOKEN_A, "limit");
    env.choose(bot, "codex", "", &[codex_a]).await;
    let turn = env.say("alone").await;
    assert!(turn.fallbacks().is_empty());
    turn.assert_failed("limited");
    env.choose(bot, "codex", "", &[signed_out]).await;
    env.say("nobody").await.assert_failed("unauthorized");

    // Any other failure before output falls back as well.
    env.choose(bot, "codex", "", &[codex_a, codex_b]).await;
    env.fakes.plan("codex", TOKEN_A, "broken");
    let turn = env.say("broken").await;
    assert_eq!(turn.fallbacks(), [format!("codex:{codex_b}")]);
    turn.assert_reply("Hello from bravo\n\nBye.");

    // A failure after output never falls back.
    let bravo_runs = |env: &Env| {
        env.fakes
            .lines("calls-codex")
            .iter()
            .filter(|call| call.starts_with("bravo app-server"))
            .count()
    };
    let before = bravo_runs(&env);
    env.fakes.plan("codex", TOKEN_A, "partial");
    let turn = env.say("partial").await;
    assert!(turn.fallbacks().is_empty());
    turn.assert_failed("limited");
    env.fakes.plan("claude", TOKEN_A, "partial");
    env.choose(bot, "claude", "", &[claude_a, codex_b]).await;
    env.say("claude partial").await.assert_failed("limited");
    assert_eq!(bravo_runs(&env), before, "no account ran after output");

    // The bot's order is what the overview reports.
    let overview = env.overview().await;
    let bots = overview["bots"].as_array().expect("bots");
    let entry = bots
        .iter()
        .find(|entry| entry["bot_id"] == json!(bot))
        .expect("bot listed");
    assert_eq!(entry["accounts"], json!([claude_a, codex_b]), "{overview}");
    assert_eq!(entry["provider"], "claude", "{overview}");
    let statuses: Vec<(i64, &str)> = overview["accounts"]
        .as_array()
        .expect("accounts")
        .iter()
        .map(|account| {
            (
                account["id"].as_i64().expect("ID"),
                account["status"].as_str().expect("status"),
            )
        })
        .collect();
    assert!(statuses.contains(&(signed_out, "signed_out")), "{overview}");
    assert!(statuses.contains(&(codex_a, "signed_in")), "{overview}");
    env.finish(&[]).await;
}

/// A remote session the CLI no longer knows is started afresh on the same
/// account, without a fallback.
#[tokio::test(flavor = "multi_thread")]
async fn forgotten_sessions_restart_on_the_same_account() {
    let env = Env::start().await;
    let (codex, _) = env.signed_in("codex", "Codex", TOKEN_A).await;
    let (claude, _) = env.signed_in("claude", "Claude", TOKEN_A).await;
    let (second, second_session) = env.bot("Second").await;
    env.choose(env.bot, "codex", "", &[codex]).await;
    env.choose(second, "claude", "", &[claude]).await;
    env.say("first")
        .await
        .assert_reply("Hello from alpha\n\nBye.");
    env.say_in(second_session, "first")
        .await
        .assert_reply("Hello from alpha");

    env.fakes.plan("codex", TOKEN_A, "lost");
    env.fakes.plan("claude", TOKEN_A, "lost");
    let turn = env.say("second").await;
    assert!(turn.fallbacks().is_empty());
    turn.assert_reply("Hello from alpha\n\nBye.");
    let turn = env.say_in(second_session, "second").await;
    assert!(turn.fallbacks().is_empty());
    turn.assert_reply("Hello from alpha");
    for (provider, remote) in [("codex", CODEX_ALPHA), ("claude", CLAUDE_ALPHA)] {
        assert_eq!(
            env.fakes.lines(&format!("threads-{provider}")),
            [
                format!("alpha start {remote} -"),
                format!("alpha lost {remote}"),
                format!("alpha start {remote} -"),
            ]
        );
    }
    assert_eq!(env.remotes().await.len(), 2);
    env.finish(&[]).await;
}

/// A CLI that stops answering, or runs past the total limit, is stopped
/// and the turn fails without a fallback.
#[tokio::test(flavor = "multi_thread")]
async fn idle_and_total_limits_stop_the_cli() {
    let env = Env::with_limits(Duration::from_secs(1), MAX).await;
    for provider in ["codex", "claude"] {
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        let (bravo, _) = env.signed_in(provider, "Bravo", TOKEN_B).await;
        env.fakes.plan(provider, TOKEN_A, "hang");
        env.choose(env.bot, provider, "", &[alpha, bravo]).await;
        let started = tokio::time::Instant::now();
        let turn = env.say("wait").await;
        assert!(started.elapsed() < WAIT);
        assert!(turn.fallbacks().is_empty(), "{provider}");
        turn.assert_failed("unavailable");
        env.fakes.assert_stopped(provider, "alpha").await;
        assert!(
            env.fakes
                .record(&format!("pid-{provider}-bravo"))
                .is_empty(),
            "{provider}: no fallback after a timeout"
        );
    }
    env.finish(&[]).await;

    let env = Env::with_limits(Duration::from_secs(10), Duration::from_secs(1)).await;
    for provider in ["codex", "claude"] {
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.fakes.plan(provider, TOKEN_A, "stream");
        env.choose(env.bot, provider, "", &[alpha]).await;
        let started = tokio::time::Instant::now();
        let turn = env.say("forever").await;
        assert!(started.elapsed() < WAIT);
        turn.assert_failed("unavailable");
        env.fakes.assert_stopped(provider, "alpha").await;
    }
    env.finish(&[]).await;
}

/// Cancelling a running turn stops the CLI and ends the turn; a stale or
/// repeated cancel and a concurrent message are conflicts.
#[tokio::test(flavor = "multi_thread")]
async fn cancel_stops_the_turn_and_the_cli() {
    let env = Env::start().await;
    for provider in ["codex", "claude"] {
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.fakes.plan(provider, TOKEN_A, "stream");
        env.choose(env.bot, provider, "", &[alpha]).await;
        let before = env.events.latest().await.expect("latest cursor");
        let task = env.spawn("count");
        env.wait_for(before, "ai_delta").await;
        let turn = env.wait_for(before, "ai_started").await.cursor;
        assert_eq!(env.ai_turn().await, Some(turn));

        let busy = env
            .chat
            .send(env.device, env.session, "meanwhile", &Channels::default())
            .await;
        assert_eq!(busy.err(), Some(Fault::Conflict), "one turn per session");
        assert_eq!(
            env.chat.cancel(env.device, env.session, turn + 1000).await,
            Err(Fault::Conflict)
        );
        if provider == "codex" {
            assert_eq!(env.chat.cancel(env.device, env.session, turn).await, Ok(()));
        } else {
            env.post(
                "/api/ai/cancel",
                &json!({"session_id": env.session, "turn": turn}),
            )
            .await
            .assert_json(200, r#"{"ok":true}"#);
        }
        let done = tokio::time::timeout(WAIT, task)
            .await
            .expect("turn ends after cancel")
            .expect("send task joined");
        assert_eq!(done, Ok(()), "{provider}");
        let events = Turn::after(&env.events, before, env.session).await;
        assert_eq!(events.terminal(), ("ai_cancelled", ""), "{provider}");
        assert!(!events.texts("user").contains(&"meanwhile"));
        assert_eq!(env.ai_turn().await, None);
        env.fakes.assert_stopped(provider, "alpha").await;
        assert_eq!(
            env.chat.cancel(env.device, env.session, turn).await,
            Err(Fault::Conflict)
        );
    }
    env.finish(&[]).await;
}

/// Revoking the device mid-turn stops the turn; a dropped turn frees the
/// session, and the next message first closes the stale turn.
#[tokio::test(flavor = "multi_thread")]
async fn revoked_devices_and_dropped_turns_stop_the_cli() {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in("codex", "Alpha", TOKEN_A).await;
    env.choose(env.bot, "codex", "", &[alpha]).await;

    env.fakes.plan("codex", TOKEN_A, "hang");
    let before = env.events.latest().await.expect("latest cursor");
    let task = env.spawn("dropped");
    env.wait_for(before, "ai_started").await;
    wait_until(|| !env.fakes.record("pid-codex-alpha").is_empty()).await;
    task.abort();
    assert!(task.await.expect_err("aborted").is_cancelled());
    env.fakes.assert_stopped("codex", "alpha").await;

    env.fakes.plan("codex", TOKEN_A, "reply");
    let deadline = tokio::time::Instant::now() + WAIT;
    let before = env.events.latest().await.expect("latest cursor");
    loop {
        let sent = env
            .chat
            .send(env.device, env.session, "next", &Channels::default())
            .await;
        match sent {
            Err(Fault::Conflict) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(POLL).await;
            }
            other => {
                assert!(matches!(other, Ok(None)), "{other:?}");
                break;
            }
        }
    }
    let turn = Turn::after(&env.events, before, env.session).await;
    let kinds = turn.kinds();
    assert_eq!(kinds.first(), Some(&"ai_failed"), "{kinds:?}");
    assert_eq!(turn.events[0].text, "unavailable");
    assert_eq!(turn.texts("assistant"), ["Hello from alpha\n\nBye."]);

    env.fakes.plan("codex", TOKEN_A, "hang");
    let before = env.events.latest().await.expect("latest cursor");
    std::fs::remove_file(env.fakes.rec().join("pid-codex-alpha")).expect("forget the old run");
    let task = env.spawn("revoked");
    env.wait_for(before, "ai_started").await;
    wait_until(|| !env.fakes.record("pid-codex-alpha").is_empty()).await;
    env.auth.revoke(env.device).await.expect("revoke device");
    let done = tokio::time::timeout(WAIT, task)
        .await
        .expect("turn ends after revocation")
        .expect("send task joined");
    assert_eq!(done, Err(Fault::Unauthorized));
    Turn::after(&env.events, before, env.session)
        .await
        .assert_failed("unauthorized");
    env.fakes.assert_stopped("codex", "alpha").await;
    env.finish(&[]).await;
}

async fn wait_until(ready: impl Fn() -> bool) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while !ready() {
        assert!(tokio::time::Instant::now() < deadline, "condition in time");
        tokio::time::sleep(POLL).await;
    }
}

/// The last tool reply the CLI received, as recorded by the fake.
fn tool_reply(env: &Env, provider: &str) -> String {
    env.fakes
        .lines(&format!("tool-{provider}-alpha"))
        .last()
        .cloned()
        .unwrap_or_default()
}

/// Tool calls of both CLIs go through the croffle tool gate: node actions
/// are recorded and dispatched, risky ones wait for an approval of this
/// turn, and anything else is refused with a fault code only.
#[tokio::test(flavor = "multi_thread")]
async fn tool_calls_go_through_the_gate() {
    let env = Env::manual().await;
    for provider in ["codex", "claude"] {
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.choose(env.bot, provider, "", &[alpha]).await;
        env.fakes.plan(provider, TOKEN_A, "tool");

        // Allowed, but no node is linked.
        env.fakes.action("/run ls");
        let turn = env.say("list files").await;
        turn.assert_reply("tool done");
        assert_eq!(turn.texts("ai_tool"), ["/run ls"], "{provider}");
        assert_eq!(turn.texts("error"), ["unavailable"], "{provider}");
        let reply = tool_reply(&env, provider);
        assert!(reply.contains("unavailable"), "{provider}: {reply}");
        if provider == "codex" {
            assert!(reply.contains(r#""success":false"#), "{reply}");
        } else {
            assert!(reply.contains(r#""isError":true"#), "{reply}");
        }

        // Risky: an approval of this turn, denied by the user.
        env.fakes.action("/run rm -rf /srv/data");
        let before = env.events.latest().await.expect("latest cursor");
        let task = env.spawn("clean up");
        let requested = env.wait_for(before, "approval_requested").await;
        assert_eq!(requested.text, "/run rm -rf /srv/data");
        let turn = env.wait_for(before, "ai_started").await.cursor;
        let (ai_turn, state): (Option<i64>, String) =
            sqlx::query_as("SELECT ai_turn, state FROM croffle.approvals WHERE id = $1")
                .bind(requested.approval_id)
                .fetch_one(&env.pool)
                .await
                .expect("read approval");
        assert_eq!((ai_turn, state.as_str()), (Some(turn), "pending"));
        let decided = env
            .chat
            .decide(env.device, requested.approval_id, false)
            .await;
        assert!(matches!(decided, Ok(None)), "{decided:?}");
        let done = tokio::time::timeout(WAIT, task)
            .await
            .expect("turn ends after the decision")
            .expect("send task joined");
        assert_eq!(done, Ok(()));
        Turn::after(&env.events, before, env.session)
            .await
            .assert_reply("tool done");
        let reply = tool_reply(&env, provider);
        assert!(reply.contains("forbidden"), "{provider}: {reply}");

        // Plain text is no action.
        env.fakes.action("please tidy up");
        let turn = env.say("tidy").await;
        turn.assert_reply("tool done");
        assert!(turn.texts("ai_tool").is_empty());
        let reply = tool_reply(&env, provider);
        assert!(reply.contains("invalid"), "{provider}: {reply}");
    }
    env.finish(&[]).await;
}

/// Credential-shaped text a CLI streams, even split across deltas, is
/// never stored; the turn fails instead.
#[tokio::test(flavor = "multi_thread")]
async fn streamed_credentials_fail_the_turn_unstored() {
    let env = Env::start().await;
    for provider in ["codex", "claude"] {
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.fakes.plan(provider, TOKEN_A, "leak");
        env.choose(env.bot, provider, "", &[alpha]).await;
        let turn = env.say("show me").await;
        turn.assert_failed("invalid");
        for event in &turn.events {
            assert!(!event.text.contains(LEAKED), "{provider}: {}", event.text);
        }
    }
    env.finish(&[LEAKED]).await;
}

/// The e-mail Codex reports for its account becomes the account label and
/// survives a status check without one; a credential-shaped value is never
/// recorded.
#[tokio::test(flavor = "multi_thread")]
async fn codex_account_labels_are_kept_unless_credential_shaped() {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in("codex", "Alpha", TOKEN_A).await;
    let (bravo, _) = env.signed_in("codex", "Bravo", TOKEN_B).await;
    env.fakes.codex_email(TOKEN_A, "someone@example.com");
    env.fakes.codex_email(TOKEN_B, "bearer");
    let label = |overview: &Value, id: i64| {
        overview["accounts"]
            .as_array()
            .expect("accounts")
            .iter()
            .find(|account| account["id"] == json!(id))
            .map(|account| account["account_label"].clone())
            .expect("account listed")
    };

    env.choose(env.bot, "codex", "", &[alpha]).await;
    env.say("hi").await.assert_reply("Hello from alpha\n\nBye.");
    assert_eq!(label(&env.overview().await, alpha), "someone@example.com");
    let checked = env
        .post(
            "/api/ai/login",
            &json!({"account_id": alpha, "action": "check"}),
        )
        .await;
    checked.assert_json(200, r#"{"phase":"done","url":null,"code":null}"#);
    assert_eq!(label(&env.overview().await, alpha), "someone@example.com");

    env.choose(env.bot, "codex", "", &[bravo]).await;
    env.say("hi").await.assert_reply("Hello from bravo\n\nBye.");
    assert_eq!(label(&env.overview().await, bravo), Value::Null);
    env.finish(&["Bearer"]).await;
}

/// Removal erases the profile directory first, refuses while the account
/// is in use, then drops the row, its sessions, and its place in every
/// bot's order; an emptied explicit order falls back to echo.
#[tokio::test(flavor = "multi_thread")]
async fn removal_erases_profiles_and_rewrites_orders() {
    let env = Env::start().await;
    let (codex_a, codex_a_dir) = env.signed_in("codex", "Codex A", TOKEN_A).await;
    let (codex_b, codex_b_dir) = env.signed_in("codex", "Codex B", TOKEN_B).await;
    let (claude_a, claude_a_dir) = env.signed_in("claude", "Claude A", TOKEN_A).await;
    let (second, second_session) = env.bot("Second").await;
    env.choose(env.bot, "codex", "gpt-fake-1", &[codex_a, claude_a])
        .await;
    env.choose(second, "codex", "", &[codex_b, codex_a]).await;
    env.say("hello")
        .await
        .assert_reply("Hello from alpha\n\nBye.");
    env.say_in(second_session, "hello")
        .await
        .assert_reply("Hello from bravo\n\nBye.");
    assert_eq!(env.remotes().await.len(), 2);

    // In use: refused, nothing erased.
    let hold = env.ai.hold(codex_a).await;
    env.remove(codex_a)
        .await
        .assert_json(409, r#"{"error":"conflict"}"#);
    assert!(env.fakes.home().join(&codex_a_dir).exists());
    drop(hold);

    env.remove(codex_a).await.assert_json(200, r#"{"ok":true}"#);
    assert!(!env.fakes.home().join(&codex_a_dir).exists());
    assert!(env.fakes.home().join(&codex_b_dir).exists());
    assert!(!env.fakes.profiles().contains(&codex_a_dir));
    assert_eq!(
        env.remotes().await,
        [(second_session, codex_b, CODEX_BRAVO.to_owned())]
    );
    env.remove(codex_a)
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);

    let overview = env.overview().await;
    let ids: Vec<i64> = overview["accounts"]
        .as_array()
        .expect("accounts")
        .iter()
        .map(|account| account["id"].as_i64().expect("ID"))
        .collect();
    assert_eq!(ids, [codex_b, claude_a]);
    let bot = |overview: &Value, id: i64| {
        overview["bots"]
            .as_array()
            .expect("bots")
            .iter()
            .find(|entry| entry["bot_id"] == json!(id))
            .cloned()
            .expect("bot listed")
    };
    // The first remaining account is Claude Code: the bot switches to it
    // with the default model.
    assert_eq!(
        bot(&overview, env.bot),
        json!({"bot_id": env.bot, "provider": "claude", "model": "", "accounts": [claude_a]})
    );
    assert_eq!(
        bot(&overview, second),
        json!({"bot_id": second, "provider": "codex", "model": "", "accounts": [codex_b]})
    );
    env.say("still there")
        .await
        .assert_reply("Hello from alpha");

    // The emptied order does not widen to every account: echo instead.
    env.remove(claude_a)
        .await
        .assert_json(200, r#"{"ok":true}"#);
    assert!(!env.fakes.home().join(&claude_a_dir).exists());
    let overview = env.overview().await;
    assert_eq!(
        bot(&overview, env.bot),
        json!({"bot_id": env.bot, "provider": "echo", "model": "", "accounts": []})
    );
    env.say("plain words").await.assert_reply("plain words");

    // A new account never reuses a removed directory.
    let (_, fresh) = env.account("codex", "Fresh").await;
    assert!(![&codex_a_dir, &claude_a_dir, &codex_b_dir].contains(&&fresh));
    env.finish(&[]).await;
}

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

fn encode(payload: Payload) -> Message {
    Message::Binary(
        encode_envelope(&Envelope {
            payload: Some(payload),
        })
        .expect("valid envelope")
        .into(),
    )
}

/// Opens `/ws` as the device with `key`, skipping the replay.
async fn connect(addr: SocketAddr, key: &str, cursor: i64) -> Ws {
    let mut request = format!("ws://{addr}/ws")
        .into_client_request()
        .expect("valid client request");
    request
        .headers_mut()
        .insert(SEC_WEBSOCKET_PROTOCOL, HeaderValue::from_static(PROTOCOL));
    let (mut ws, _) = connect_async(request).await.expect("upgrade accepted");
    ws.send(encode(Payload::Authenticate(v1::Authenticate {
        key: key.to_owned(),
        cursor,
    })))
    .await
    .expect("send authenticate");
    loop {
        if let Payload::Ready(_) = next(&mut ws).await {
            return ws;
        }
    }
}

async fn next(ws: &mut Ws) -> Payload {
    loop {
        let frame = tokio::time::timeout(WAIT, ws.next())
            .await
            .expect("frame in time")
            .expect("socket open")
            .expect("valid frame");
        if let Message::Binary(bytes) = frame {
            return decode_envelope(&bytes)
                .expect("valid envelope")
                .payload
                .expect("payload set");
        }
    }
}

/// Sends `text` over the socket and collects the session's events up to
/// the turn's terminal event.
async fn chat_over(ws: &mut Ws, session: i64, text: &str) -> Vec<v1::Event> {
    ws.send(encode(Payload::SendChat(v1::SendChat {
        session_id: session,
        text: text.to_owned(),
    })))
    .await
    .expect("send chat");
    let mut events = Vec::new();
    loop {
        if let Payload::Event(event) = next(ws).await
            && event.session_id == session
        {
            let end = ["assistant", "ai_cancelled", "ai_failed"].contains(&event.kind.as_str());
            events.push(event);
            if end {
                return events;
            }
        }
    }
}

/// The real engine process: in-app logins of two Codex accounts with
/// different tokens and one Claude Code account, chats with a rate-limit
/// fallback across providers, a guarded leak, and removal. No table, event,
/// log line, or stderr output ever holds a fake token, sign-in link, code,
/// or helper credential.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn login_chat_fallback_and_removal_never_leak() {
    let db = TestDb::create().await;
    let (url, password) = db.url_with_password();
    let fakes = Fakes::new();
    fakes.install();
    let (path, home) = (fakes.path(), fakes.home().display().to_string());
    let engine = crate::binary::EngineProcess::start(
        &url,
        &[
            ("PATH", path.as_str()),
            ("CROFFLE_AI_HOME", home.as_str()),
            ("CROFFLE_AI", "echo"),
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
            IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7)),
        )
        .await
        .expect("redeem pairing token");
    let bearer = format!("Authorization: Bearer {}", device.key);
    let post = |path: &'static str, body: Value| {
        let bearer = bearer.clone();
        async move {
            let response =
                request_with_body(addr, "POST", path, &[JSON, &bearer], &body.to_string()).await;
            let value = serde_json::from_str::<Value>(&response.body).unwrap_or(Value::Null);
            (response.status, value)
        }
    };

    let mut accounts = Vec::new();
    for (provider, label) in [
        ("codex", "Codex A"),
        ("codex", "Codex B"),
        ("claude", "Claude"),
    ] {
        let (status, body) = post(
            "/api/ai/accounts",
            json!({"provider": provider, "label": label}),
        )
        .await;
        assert_eq!(status, 201, "{body}");
        accounts.push(body["id"].as_i64().expect("account ID"));
    }
    let [codex_a, codex_b, claude] = accounts[..] else {
        panic!("three accounts");
    };

    // Logins through the fake CLIs, each in its own profile.
    for (account, token) in [(codex_a, TOKEN_A), (codex_b, TOKEN_B)] {
        let (status, prompt) = post(
            "/api/ai/login",
            json!({"account_id": account, "action": "start"}),
        )
        .await;
        assert_eq!(status, 200, "{prompt}");
        let prompt = poll_login(&post, account, |prompt| prompt["code"].is_string(), prompt).await;
        assert_eq!(prompt["phase"], "waiting");
        assert_eq!(prompt["url"], CODEX_URL);
        assert_eq!(prompt["code"], CODEX_CODE);
        fakes.grant(token);
        let done = poll_login(
            &post,
            account,
            |prompt| prompt["phase"] != "waiting",
            prompt,
        )
        .await;
        assert_eq!(done, json!({"phase": "done", "url": null, "code": null}));
    }
    let (status, prompt) = post(
        "/api/ai/login",
        json!({"account_id": claude, "action": "start"}),
    )
    .await;
    assert_eq!(status, 200, "{prompt}");
    let prompt = poll_login(&post, claude, |prompt| prompt["url"].is_string(), prompt).await;
    assert_eq!(prompt["url"], CLAUDE_URL);
    assert_eq!(prompt["code"], Value::Null);
    fakes.grant(TOKEN_A);
    let (status, _) = post(
        "/api/ai/login",
        json!({"account_id": claude, "action": "submit", "code": CLAUDE_CODE}),
    )
    .await;
    assert_eq!(status, 200);
    let done = poll_login(&post, claude, |prompt| prompt["phase"] != "waiting", prompt).await;
    assert_eq!(done["phase"], "done");
    assert!(fakes.granted());
    let (status, checked) = post(
        "/api/ai/login",
        json!({"account_id": codex_b, "action": "check"}),
    )
    .await;
    assert_eq!((status, &checked["phase"]), (200, &json!("done")));

    // Two Codex logins, two directories, two tokens that never mix.
    let profiles = fakes.profiles();
    let dirs: Vec<&String> = profiles.iter().filter(|name| name.len() == 32).collect();
    assert_eq!(dirs.len(), 3, "{profiles:?}");
    let with = |token: &str| {
        dirs.iter()
            .filter(|dir| fakes.profile_files(dir).contains(token))
            .count()
    };
    assert_eq!((with(TOKEN_A), with(TOKEN_B)), (2, 1));
    for login in ["env-codex-none-login", "env-claude-none-login"] {
        let text = fakes.record(login);
        assert!(!text.is_empty() && !text.contains("CROFFLE_"), "{login}");
    }

    // Chat over the socket with a rate-limited first account.
    let bots = request(addr, "GET", "/api/bots", &[&bearer]).await;
    let bots: Value = serde_json::from_str(&bots.body).expect("bot list");
    let (bot, session) = (
        bots[0]["id"].as_i64().expect("bot ID"),
        bots[0]["session_id"].as_i64().expect("session ID"),
    );
    fakes.plan("codex", TOKEN_A, "limit");
    let (status, _) = post(
        "/api/ai/settings",
        json!({"bot_id": bot, "provider": "codex", "model": "", "accounts": [codex_a, claude, codex_b]}),
    )
    .await;
    assert_eq!(status, 200);
    let latest = Events::new(pool.clone())
        .latest()
        .await
        .expect("latest cursor");
    let mut ws = connect(addr, &device.key, latest).await;
    let events = chat_over(&mut ws, session, "hello there").await;
    let fallback: Vec<&str> = events
        .iter()
        .filter(|event| event.kind == "ai_fallback")
        .map(|event| event.text.as_str())
        .collect();
    assert_eq!(fallback, [format!("claude:{claude}")]);
    assert_eq!(
        events
            .last()
            .map(|event| (event.kind.as_str(), event.text.as_str())),
        Some(("assistant", "Hello from alpha"))
    );
    fakes.plan("claude", TOKEN_A, "limit");
    let events = chat_over(&mut ws, session, "and again").await;
    assert_eq!(
        events
            .last()
            .map(|event| (event.kind.as_str(), event.text.as_str())),
        Some(("assistant", "Hello from bravo\n\nBye."))
    );
    fakes.plan("codex", TOKEN_B, "leak");
    let events = chat_over(&mut ws, session, "leak it").await;
    assert_eq!(
        events
            .last()
            .map(|event| (event.kind.as_str(), event.text.as_str())),
        Some(("ai_failed", "invalid"))
    );
    drop(ws);

    for account in [codex_a, codex_b, claude] {
        let (status, body) = post("/api/ai/remove", json!({"account_id": account})).await;
        assert_eq!((status, body), (200, json!({"ok": true})));
    }
    assert!(
        fakes.profiles().iter().all(|name| name.len() != 32),
        "no profile left: {:?}",
        fakes.profiles()
    );

    let (output, mut log) = engine.stop().await;
    log.extend(
        String::from_utf8_lossy(&output.stderr)
            .lines()
            .map(str::to_owned),
    );
    assert!(output.status.success(), "{output:?}");
    assert!(
        log.iter()
            .any(|line| line.contains(r#""message":"stopped""#))
    );
    for line in &log {
        assert!(!line.contains(&password), "password logged");
        for chat in ["hello there", "Hello from"] {
            assert!(!line.contains(chat), "chat text logged: {line}");
        }
    }
    fakes::assert_no_secret(
        &pool,
        &log,
        &[
            TOKEN_A,
            TOKEN_B,
            RUN_TOKEN,
            LEAKED,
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

/// Polls the login of `account` until `ready`, starting from `prompt`.
async fn poll_login<F, Fut>(
    post: &F,
    account: i64,
    ready: impl Fn(&Value) -> bool,
    mut prompt: Value,
) -> Value
where
    F: Fn(&'static str, Value) -> Fut,
    Fut: Future<Output = (u16, Value)>,
{
    let deadline = tokio::time::Instant::now() + WAIT;
    while !ready(&prompt) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "login not ready: {prompt}"
        );
        tokio::time::sleep(POLL).await;
        let (status, next) = post(
            "/api/ai/login",
            json!({"account_id": account, "action": "poll"}),
        )
        .await;
        assert_eq!(status, 200, "{next}");
        prompt = next;
    }
    prompt
}
