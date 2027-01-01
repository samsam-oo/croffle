//! AI accounts end to end with fake vendor CLIs: Codex app-server and
//! Claude Code stream-json turns streamed into the event log, resumed per
//! account, falling back through a bot's ordered steps (an account, a
//! model, an effort, and a Fast mode each) across accounts, providers, and
//! models on auth and limit failures, bounded by idle and total limits,
//! cancelled, gated tool calls, per-conversation model, effort, Fast
//! mode, and account choices over the socket, follow-ups sent over the
//! socket during a reply and answered in order afterwards or steering it
//! ([`steering`]), account
//! removal, the models, efforts, and Fast modes each account's CLI reports
//! (and Fast mode saved and run only for those), the unbound Auto step,
//! and a real engine process whose tables and logs never hold a fake
//! token, sign-in link, or code. The fakes are in [`crate::fakes`]; no
//! test runs a real CLI or uses a real credential.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::support::log::Client as Ws;
use croffle_engine::Fault;
use croffle_engine::ai::{Ai, ModelOverride};
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::chat::{CANCEL_POLL, Chat};
use croffle_engine::config::ApprovalMode;
use croffle_engine::db::PgPool;
use croffle_engine::events::Events;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::nodes::Hub;
use croffle_proto::v1;
use croffle_proto::v1::envelope::Payload;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use crate::fakes::{
    self, CLAUDE_ALPHA, CLAUDE_BRAVO, CLAUDE_CODE, CLAUDE_STATE, CLAUDE_URL, CODEX_ALPHA,
    CODEX_BRAVO, CODEX_CODE, CODEX_URL, Fakes, Model, TOKEN_A, TOKEN_B,
};
use crate::support::{RawResponse, TestDb, TestServer, create_bot, request, request_with_body};

mod asking;
mod compact;
mod isolation;
mod mentions;
mod parallel;
mod reactions;
mod runaway;
mod silence;
mod steering;
mod usage;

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
/// The one argument that turns Claude Code's Fast mode on.
const FAST_SETTINGS: &str = r#"--settings={"fastMode":true}"#;
/// The memory skill the engine hands every chat turn, as built in.
const MEMORY_SKILL: &str = include_str!("../../crates/ai/src/ai/memory.md");
/// What every Claude Code run without Fast mode switches off.
const CLAUDE_DISABLED: [&str; 2] = [
    "DISABLE_AUTOUPDATER",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
];
/// What a Fast run of Claude Code switches off: the nonessential traffic
/// one by one, except the check that makes Fast mode available.
const CLAUDE_FAST_DISABLED: [&str; 6] = [
    "DISABLE_AUTOUPDATER",
    "DISABLE_TELEMETRY",
    "DISABLE_ERROR_REPORTING",
    "DISABLE_FEEDBACK_COMMAND",
    "CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY",
    "CLAUDE_CODE_DISABLE_FEATURE_FLAGS",
];

/// A migrated database, fake CLIs, the AI runtime over them, a chat, the
/// API served in-process, and one paired device with a bot.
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

    async fn runtime() -> Self {
        Self::with_database(IDLE, MAX, ApprovalMode::default(), true).await
    }

    async fn with(idle: Duration, max: Duration, mode: ApprovalMode) -> Self {
        Self::with_database(idle, max, mode, false).await
    }

    async fn with_database(
        idle: Duration,
        max: Duration,
        mode: ApprovalMode,
        runtime: bool,
    ) -> Self {
        let db = TestDb::migrated().await;
        let admin = db.pool().await;
        let pool = if runtime {
            let pool = croffle_engine::db::runtime(&admin)
                .await
                .expect("runtime role");
            admin.close().await;
            pool
        } else {
            admin
        };
        let fakes = Fakes::new();
        fakes.install();
        // One engine per process: tests that run at the same time must not
        // use up each other's prepared CLIs.
        let spares = std::sync::Arc::new(tokio::sync::Semaphore::new(2));
        let ai = Ai::new(fakes.home())
            .with_bins(fakes.codex(), fakes.claude())
            .with_limits(idle, max)
            .with_spares(spares);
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
        let session = chat
            .create(credentials.id, "croffle")
            .await
            .expect("add bot");
        let bot = chat
            .session_bot(credentials.id, session)
            .await
            .expect("bot of the new session");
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
            bot,
            session,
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

    /// Makes the CLI of `account` (signed in with `token`) report Fast
    /// mode for `models` alone, and records the account signed in as a
    /// finished check would, so Fast mode can be saved and run for them.
    async fn fast_for(&self, provider: &str, account: i64, token: &str, models: &[&str]) {
        let listed: Vec<Model<'_>> = models.iter().map(|&id| swift(id)).collect();
        self.fakes.models(provider, token, &[listed.as_slice()]);
        croffle_engine::ai::data::checked(&self.pool, account, true, None)
            .await
            .expect("signed in");
    }

    /// Saves the ordered steps of `bot`: (provider, account, model) each.
    async fn choose(&self, bot: i64, steps: &[(&str, i64, &str)]) {
        self.post(
            "/api/ai/settings",
            &json!({"bot_id": bot, "steps": steps_json(steps)}),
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
        self.send(session, text, None).await
    }

    /// Like [`Env::say`], with `model` of `provider` for this message.
    async fn say_with(&self, text: &str, provider: &str, model: &str) -> Turn {
        let chosen =
            ModelOverride::new(provider, model, None, false, None, None).expect("valid override");
        self.send(self.session, text, Some(&chosen)).await
    }

    /// Like [`Env::say_with`], with every part of the conversation's
    /// choice: the model (or the saved one), its effort, and Fast mode.
    async fn say_tuned(
        &self,
        text: &str,
        (provider, model): (&str, &str),
        effort: Option<&str>,
        use_saved_model: bool,
        fast: Option<bool>,
    ) -> Turn {
        let chosen = ModelOverride::new(provider, model, effort, use_saved_model, fast, None)
            .expect("valid override");
        self.send(self.session, text, Some(&chosen)).await
    }

    /// Like [`Env::say`], with the conversation's pick of `account` of
    /// `provider` and exactly `model` (empty for Auto), `effort` (absent
    /// for Auto), and `fast` (absent for off).
    async fn say_pinned(
        &self,
        text: &str,
        (provider, account): (&str, i64),
        model: &str,
        effort: Option<&str>,
        fast: Option<bool>,
    ) -> Turn {
        let chosen = ModelOverride::new(provider, model, effort, false, fast, Some(account))
            .expect("valid override");
        self.send(self.session, text, Some(&chosen)).await
    }

    /// How many turns each CLI started or resumed and ran, as
    /// (Codex, Claude Code) lines of the fakes' records.
    fn turns_run(&self) -> (usize, usize) {
        let count = |provider: &str| {
            self.fakes.tuning(provider).len()
                + self.fakes.lines(&format!("threads-{provider}")).len()
        };
        (count("codex"), count("claude"))
    }

    /// Saves `steps`, as the API takes them, as the order of `bot`.
    async fn save(&self, bot: i64, steps: &Value) {
        self.post("/api/ai/settings", &json!({"bot_id": bot, "steps": steps}))
            .await
            .assert_json(200, r#"{"ok":true}"#);
    }

    /// The steps `GET /api/ai` lists for `bot`.
    async fn saved(&self, bot: i64) -> Value {
        let overview = self.overview().await;
        overview["bots"]
            .as_array()
            .expect("bots")
            .iter()
            .find(|entry| entry["bot_id"] == json!(bot))
            .expect("bot listed")["steps"]
            .clone()
    }

    async fn send(&self, session: i64, text: &str, model: Option<&ModelOverride>) -> Turn {
        let before = self.events.latest().await.expect("latest cursor");
        let sent = self
            .chat
            .send(self.device, session, text, model, &Channels::default())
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
            chat.send(device, session, &text, None, &Channels::default())
                .await
                .map(|_| ())
        })
    }

    /// Waits for an event of `kind` in the first bot's chat after `after`.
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

    /// The outcome of each call without an approval, as they came: the call's
    /// text by the event it names, and its own.
    fn outcomes(&self) -> Vec<(&str, &str)> {
        self.events
            .iter()
            .filter(|event| matches!(event.kind.as_str(), "result" | "error"))
            .filter(|event| event.approval_id == 0)
            .map(|outcome| {
                let call = self
                    .events
                    .iter()
                    .find(|event| event.cursor == outcome.call_id)
                    .unwrap_or_else(|| panic!("a call for {outcome:?}"));
                assert_eq!(call.kind, "ai_tool");
                (call.text.as_str(), outcome.text.as_str())
            })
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

/// A synthetic model a fake CLI reports with Fast mode.
fn swift(id: &str) -> Model<'_> {
    Model {
        id,
        label: id,
        efforts: &[],
        fast: true,
        default: false,
    }
}

/// Explicit steps as the API takes and lists them.
fn steps_json(steps: &[(&str, i64, &str)]) -> Value {
    steps
        .iter()
        .map(|(provider, account, model)| {
            json!({"provider": provider, "account_id": account, "model": model})
        })
        .collect()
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
        allowed.push("CLAUDE_CONFIG_DIR");
        assert_eq!(var(&vars, "CLAUDE_CODE_AUTO_COMPACT_WINDOW"), "200000");
        allowed.push("CLAUDE_CODE_AUTO_COMPACT_WINDOW");
        // Fast mode needs Claude Code's availability check, so a Fast run
        // switches off each kind of nonessential traffic on its own instead
        // of all of it at once.
        let fast = env
            .fakes
            .lines(&format!("argv-{provider}-{account}"))
            .iter()
            .any(|arg| arg == FAST_SETTINGS);
        let disabled: &[&str] = if fast {
            &CLAUDE_FAST_DISABLED
        } else {
            &CLAUDE_DISABLED
        };
        for name in disabled {
            assert_eq!(var(&vars, name), "1", "{name} for a Fast run: {fast}");
        }
        allowed.extend(disabled);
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
    env.choose(env.bot, &[("codex", alpha, "gpt-fake-1")]).await;
    env.choose(second, &[("codex", bravo, "")]).await;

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
    // A new and a resumed thread each get this build's memory skill with
    // their turn.
    for account in ["alpha", "bravo"] {
        let turn: Value = serde_json::from_str(
            env.fakes
                .record(&format!("turn-codex-{account}"))
                .trim_end(),
        )
        .expect("JSON turn record");
        let context = &turn["params"]["additionalContext"];
        assert_eq!(
            context["croffle-memory-skill"],
            json!({"kind": "application", "value": MEMORY_SKILL}),
            "{account}"
        );
        // Beside it, the code-mode guidance on reading screen images.
        assert_eq!(context["croffle-code-mode"]["kind"], "application");
        assert!(
            context["croffle-code-mode"]["value"]
                .as_str()
                .is_some_and(|guide| guide.contains("image(")),
            "{account}"
        );
    }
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
    env.choose(env.bot, &[("claude", alpha, "claude-fake-1")])
        .await;
    env.choose(second, &[("claude", bravo, "")]).await;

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
        "--tools=WebSearch,WebFetch",
        "--allowedTools=mcp__croffle__croffle,WebSearch,WebFetch",
        "--strict-mcp-config",
        r#"--mcp-config={"mcpServers":{"croffle":{"type":"sdk","name":"croffle"}}}"#,
        "--replay-user-messages",
        "--append-system-prompt",
        "<skill>",
        "--system-prompt-snapshot=off",
        "--model=claude-fake-1",
    ]
    .map(str::to_owned)
    .to_vec();
    expected.push(format!("--resume={CLAUDE_ALPHA}"));
    assert_eq!(env.fakes.lines("argv-claude-alpha"), expected);
    // A new and a resumed session each get this build's memory skill.
    for account in ["alpha", "bravo"] {
        assert_eq!(
            env.fakes.record(&format!("skill-claude-{account}")),
            MEMORY_SKILL,
            "{account}"
        );
    }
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

    // A quota failure switches to the next step, another account of the
    // same provider with its own model.
    env.fakes.plan("codex", TOKEN_A, "limit");
    env.choose(
        bot,
        &[
            ("codex", codex_a, "gpt-fake-2"),
            ("codex", codex_b, "gpt-fake-1"),
        ],
    )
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

    // An auth failure switches providers; that step runs its own model,
    // here the CLI's default.
    for plan in ["unauth", "retrying"] {
        env.fakes.plan("codex", TOKEN_A, plan);
        env.choose(
            bot,
            &[("codex", codex_a, "gpt-fake-1"), ("claude", claude_a, "")],
        )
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
    env.choose(
        bot,
        &[
            ("codex", signed_out, ""),
            ("codex", codex_a, ""),
            ("claude", claude_b, ""),
        ],
    )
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
        env.choose(
            bot,
            &[
                ("claude", claude_a, "claude-fake-1"),
                ("codex", codex_b, ""),
            ],
        )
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
    env.choose(bot, &[("codex", codex_a, "")]).await;
    let turn = env.say("alone").await;
    assert!(turn.fallbacks().is_empty());
    turn.assert_failed("limited");
    env.choose(bot, &[("codex", signed_out, "")]).await;
    env.say("nobody").await.assert_failed("unauthorized");

    // Any other failure before output falls back as well.
    env.choose(bot, &[("codex", codex_a, ""), ("codex", codex_b, "")])
        .await;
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
    let steps = [("claude", claude_a, ""), ("codex", codex_b, "")];
    env.choose(bot, &steps).await;
    env.say("claude partial").await.assert_failed("limited");
    assert_eq!(bravo_runs(&env), before, "no account ran after output");

    // The bot's order is what the overview reports.
    let overview = env.overview().await;
    let bots = overview["bots"].as_array().expect("bots");
    let entry = bots
        .iter()
        .find(|entry| entry["bot_id"] == json!(bot))
        .expect("bot listed");
    assert_eq!(
        *entry,
        json!({"bot_id": bot, "steps": steps_json(&steps)}),
        "{overview}"
    );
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

/// Each step runs its own model in order, across providers and back to
/// the same account with another model. A message's model replaces the
/// first step's only and never runs a model of an account twice. After
/// output or a tool request no later step runs, and a signed-out account
/// is probed once however many steps it has.
#[tokio::test(flavor = "multi_thread")]
async fn ordered_steps_run_their_own_models() {
    let env = Env::start().await;
    let (codex, _) = env.signed_in("codex", "Codex", TOKEN_A).await;
    let (claude, _) = env.signed_in("claude", "Claude", TOKEN_A).await;
    env.choose(
        env.bot,
        &[
            ("codex", codex, "gpt-fake-1"),
            ("claude", claude, "claude-fake-1"),
            ("codex", codex, "gpt-fake-2"),
        ],
    )
    .await;
    env.fakes
        .plan_model("codex", TOKEN_A, "gpt-fake-1", "limit");
    env.fakes
        .plan_model("claude", TOKEN_A, "claude-fake-1", "limit");
    let runs = |env: &Env| {
        (
            env.fakes.lines("threads-codex"),
            env.fakes.lines("threads-claude"),
        )
    };

    let turn = env.say("one").await;
    assert_eq!(
        turn.fallbacks(),
        [format!("claude:{claude}"), format!("codex:{codex}")]
    );
    turn.assert_reply("Hello from alpha\n\nBye.");
    assert_eq!(
        runs(&env),
        (
            vec![
                format!("alpha start {CODEX_ALPHA} gpt-fake-1"),
                format!("alpha start {CODEX_ALPHA} gpt-fake-2"),
            ],
            vec![format!("alpha start {CLAUDE_ALPHA} claude-fake-1")],
        )
    );
    assert!(
        env.fakes
            .lines("argv-claude-alpha")
            .iter()
            .any(|arg| arg == "--model=claude-fake-1")
    );
    assert_eq!(
        env.remotes().await,
        [(env.session, codex, CODEX_ALPHA.to_owned())]
    );

    // The override is the first step's alone: the later step of the same
    // account keeps its model.
    env.fakes
        .plan_model("codex", TOKEN_A, "gpt-fake-3", "limit");
    let turn = env.say_with("two", "codex", "gpt-fake-3").await;
    assert_eq!(
        turn.fallbacks(),
        [format!("claude:{claude}"), format!("codex:{codex}")]
    );
    turn.assert_reply("Hello from alpha\n\nBye.");
    let (codex_runs, claude_runs) = runs(&env);
    assert_eq!(
        codex_runs[2..],
        [
            format!("alpha resume {CODEX_ALPHA} gpt-fake-3"),
            format!("alpha resume {CODEX_ALPHA} gpt-fake-2"),
        ]
    );
    assert_eq!(
        claude_runs.last(),
        Some(&format!("alpha start {CLAUDE_ALPHA} claude-fake-1"))
    );

    // An override naming the model of a later step of the same account
    // runs it first and not again.
    env.fakes
        .plan_model("codex", TOKEN_A, "gpt-fake-2", "limit");
    let (codex_before, claude_before) = runs(&env);
    let turn = env.say_with("three", "codex", "gpt-fake-2").await;
    assert_eq!(turn.fallbacks(), [format!("claude:{claude}")]);
    turn.assert_failed("limited");
    let (codex_runs, claude_runs) = runs(&env);
    assert_eq!(
        codex_runs[codex_before.len()..],
        [format!("alpha resume {CODEX_ALPHA} gpt-fake-2")]
    );
    assert_eq!(claude_runs.len(), claude_before.len() + 1);
    env.fakes
        .plan_model("codex", TOKEN_A, "gpt-fake-2", "reply");

    // Output or a tool request makes the attempt's failure final.
    env.fakes.action("please tidy up");
    for plan in ["partial", "toolfail"] {
        env.fakes.plan_model("codex", TOKEN_A, "gpt-fake-1", plan);
        let (codex_before, claude_before) = runs(&env);
        let turn = env.say(plan).await;
        assert!(turn.fallbacks().is_empty(), "{plan}");
        assert_eq!(turn.terminal(), ("ai_failed", "limited"), "{plan}");
        let (codex_runs, claude_runs) = runs(&env);
        assert_eq!(
            codex_runs[codex_before.len()..],
            [format!("alpha resume {CODEX_ALPHA} gpt-fake-1")],
            "{plan}"
        );
        assert_eq!(claude_runs, claude_before, "{plan}: no later step ran");
    }
    assert_eq!(env.fakes.lines("tool-codex-alpha").len(), 1);

    // A signed-out account is probed once for all its steps.
    let (signed_out, _) = env.account("codex", "Signed out").await;
    env.choose(
        env.bot,
        &[
            ("codex", signed_out, "gpt-fake-1"),
            ("codex", signed_out, "gpt-fake-2"),
            ("claude", claude, ""),
        ],
    )
    .await;
    let turn = env.say("four").await;
    assert_eq!(turn.fallbacks(), [format!("claude:{claude}")]);
    turn.assert_reply("Hello from alpha");
    let probes = env
        .fakes
        .lines("calls-codex")
        .iter()
        .filter(|call| call.starts_with("none "))
        .count();
    assert_eq!(probes, 1);
    env.finish(&[]).await;
}

/// Every step runs with its own saved effort and Fast mode: Codex takes
/// them on `turn/start` (`effort`, `serviceTierForTurn`), Claude Code as
/// `--effort=` and the single `--settings={"fastMode":true}`; Auto and off
/// pass nothing, a fallback never inherits the step before it, and a Fast
/// run of Claude Code keeps its isolated environment. Fast mode runs only
/// for a model the account's CLI reports it for.
#[tokio::test(flavor = "multi_thread")]
async fn steps_run_with_their_own_efforts_and_fast_modes() {
    let env = Env::start().await;
    let (codex, codex_dir) = env.signed_in("codex", "Codex", TOKEN_A).await;
    let (claude, claude_dir) = env.signed_in("claude", "Claude", TOKEN_A).await;
    env.fast_for("codex", codex, TOKEN_A, &["gpt-5.5"]).await;
    env.fast_for("claude", claude, TOKEN_A, &["opus"]).await;
    let steps = json!([
        {"provider": "codex", "account_id": codex, "model": "gpt-5.5", "effort": "xhigh", "fast": true},
        {"provider": "claude", "account_id": claude, "model": "opus", "effort": "max", "fast": true},
        {"provider": "claude", "account_id": claude, "model": "claude-fake-1", "effort": "low"},
        {"provider": "codex", "account_id": codex, "model": "gpt-fake-2"},
    ]);
    env.save(env.bot, &steps).await;
    assert_eq!(env.saved(env.bot).await, steps, "Auto and off are omitted");
    env.fakes.plan_model("codex", TOKEN_A, "gpt-5.5", "limit");
    env.fakes.plan_model("claude", TOKEN_A, "opus", "limit");
    env.fakes
        .plan_model("claude", TOKEN_A, "claude-fake-1", "limit");

    let turn = env.say("one").await;
    assert_eq!(
        turn.fallbacks(),
        [
            format!("claude:{claude}"),
            format!("claude:{claude}"),
            format!("codex:{codex}"),
        ]
    );
    turn.assert_reply("Hello from alpha\n\nBye.");
    assert_eq!(
        env.fakes.tuning("codex"),
        ["alpha gpt-5.5 xhigh fast", "alpha gpt-fake-2 - -"]
    );
    assert_eq!(
        env.fakes.tuning("claude"),
        ["alpha opus max fast", "alpha claude-fake-1 low -"]
    );
    let argv = env.fakes.lines("argv-claude-alpha");
    assert!(argv.iter().any(|arg| arg == "--effort=low"), "{argv:?}");
    assert!(
        !argv.iter().any(|arg| arg.starts_with("--settings")),
        "{argv:?}"
    );
    assert_isolated(&env, "claude", "alpha", &claude_dir, &codex_dir);

    // A Fast run of Claude Code: one settings argument, and the traffic
    // its availability check needs.
    env.fakes.plan_model("claude", TOKEN_A, "opus", "reply");
    let turn = env.say("two").await;
    assert_eq!(turn.fallbacks(), [format!("claude:{claude}")]);
    turn.assert_reply("Hello from alpha");
    assert_eq!(
        env.fakes.tuning("claude").last().map(String::as_str),
        Some("alpha opus max fast")
    );
    let argv = env.fakes.lines("argv-claude-alpha");
    assert_eq!(
        argv.iter().filter(|arg| *arg == FAST_SETTINGS).count(),
        1,
        "{argv:?}"
    );
    assert!(argv.iter().any(|arg| arg == "--effort=max"), "{argv:?}");
    assert_isolated(&env, "claude", "alpha", &claude_dir, &codex_dir);

    // The first step again, Fast on resume too.
    env.fakes.plan_model("codex", TOKEN_A, "gpt-5.5", "reply");
    let turn = env.say("three").await;
    assert!(turn.fallbacks().is_empty());
    turn.assert_reply("Hello from alpha\n\nBye.");
    assert_eq!(
        env.fakes.tuning("codex").last().map(String::as_str),
        Some("alpha gpt-5.5 xhigh fast")
    );
    assert_isolated(&env, "codex", "alpha", &codex_dir, &claude_dir);
    env.finish(&[]).await;
}

/// A conversation's effort and Fast mode tune the first step alone (every
/// account of an automatic one) while its provider matches: an effort
/// alone keeps the saved model; absent parts follow the saved step, Fast
/// mode only while the saved model runs and the account's CLI reports it
/// for the model that runs; another model never inherits the saved Fast
/// mode; explicit Auto and off pass nothing; a Fast mode nobody chose
/// never turns on; and nothing spills into a later step or into the saved
/// order.
#[tokio::test(flavor = "multi_thread")]
async fn chat_choices_tune_the_first_step_alone() {
    let env = Env::start().await;
    let (codex, _) = env.signed_in("codex", "Codex A", TOKEN_A).await;
    let (claude, _) = env.signed_in("claude", "Claude", TOKEN_A).await;
    let codex_fast = ["gpt-5.5", "gpt-6.3-astra", "gpt-6.2-sol"];
    env.fast_for("codex", codex, TOKEN_A, &codex_fast).await;
    env.fast_for("claude", claude, TOKEN_A, &["opus", "claude-fable-5-2"])
        .await;
    let steps = json!([
        {"provider": "codex", "account_id": codex, "model": "gpt-5.5", "effort": "high", "fast": true},
        {"provider": "claude", "account_id": claude, "model": "opus", "effort": "max", "fast": true},
    ]);
    env.save(env.bot, &steps).await;
    let last = |env: &Env, provider: &str| {
        env.fakes
            .tuning(provider)
            .last()
            .cloned()
            .unwrap_or_default()
    };
    let codex_reply = "Hello from alpha\n\nBye.";
    for (name, model, effort, saved_model, fast, ran) in [
        (
            "effort alone",
            ("codex", ""),
            Some("low"),
            true,
            None,
            "alpha gpt-5.5 low fast",
        ),
        (
            "Fast off",
            ("codex", ""),
            None,
            true,
            Some(false),
            "alpha gpt-5.5 high -",
        ),
        (
            "Auto effort",
            ("codex", ""),
            Some(""),
            true,
            None,
            "alpha gpt-5.5 - fast",
        ),
        (
            "both",
            ("codex", ""),
            Some("persistent"),
            true,
            Some(false),
            "alpha gpt-5.5 persistent -",
        ),
        (
            "a Fast model",
            ("codex", "gpt-6.3-astra"),
            None,
            false,
            None,
            "alpha gpt-6.3-astra high -",
        ),
        (
            "a Fast model chosen",
            ("codex", "gpt-6.3-astra"),
            None,
            false,
            Some(true),
            "alpha gpt-6.3-astra high fast",
        ),
        (
            "a model without Fast chosen",
            ("codex", "gpt-fake-1"),
            Some("x2_deep-think"),
            false,
            Some(true),
            "alpha gpt-fake-1 x2_deep-think -",
        ),
        (
            "a model without Fast",
            ("codex", "gpt-fake-1"),
            None,
            false,
            None,
            "alpha gpt-fake-1 high -",
        ),
        (
            "Auto model",
            ("codex", ""),
            None,
            false,
            None,
            "alpha - high -",
        ),
        (
            "everything",
            ("codex", "gpt-6.2-sol"),
            Some("ultra"),
            false,
            Some(true),
            "alpha gpt-6.2-sol ultra fast",
        ),
        (
            "everything off",
            ("codex", "gpt-6-luna"),
            Some("none"),
            false,
            Some(false),
            "alpha gpt-6-luna none -",
        ),
        (
            "another provider",
            ("claude", ""),
            Some("low"),
            true,
            Some(false),
            "alpha gpt-5.5 high fast",
        ),
    ] {
        let turn = env.say_tuned(name, model, effort, saved_model, fast).await;
        assert!(turn.fallbacks().is_empty(), "{name}");
        turn.assert_reply(codex_reply);
        assert_eq!(last(&env, "codex"), ran, "{name}");
    }
    assert!(env.fakes.tuning("claude").is_empty(), "no later step ran");

    // A failed first step falls back to the later step's own choice.
    env.fakes.plan_model("codex", TOKEN_A, "gpt-5.5", "limit");
    let turn = env
        .say_tuned("spill", ("codex", ""), Some("minimal"), true, Some(false))
        .await;
    assert_eq!(turn.fallbacks(), [format!("claude:{claude}")]);
    turn.assert_reply("Hello from alpha");
    assert_eq!(last(&env, "codex"), "alpha gpt-5.5 minimal -");
    assert_eq!(env.fakes.tuning("claude"), ["alpha opus max fast"]);
    env.fakes.plan_model("codex", TOKEN_A, "gpt-5.5", "reply");
    assert_eq!(env.saved(env.bot).await, steps, "nothing saved");

    // Fast mode off in the saved step stays off unless chosen; a saved
    // model without Fast mode never runs it, whatever the conversation
    // asks.
    env.save(
        env.bot,
        &json!([{"provider": "codex", "account_id": codex, "model": "gpt-5.5"}]),
    )
    .await;
    for (name, model, effort, saved_model, fast, ran) in [
        (
            "saved off",
            ("codex", "gpt-6.3-astra"),
            None,
            false,
            None,
            "alpha gpt-6.3-astra - -",
        ),
        (
            "effort keeps off",
            ("codex", ""),
            Some("medium"),
            true,
            None,
            "alpha gpt-5.5 medium -",
        ),
        (
            "chosen on",
            ("codex", ""),
            None,
            true,
            Some(true),
            "alpha gpt-5.5 - fast",
        ),
    ] {
        env.say_tuned(name, model, effort, saved_model, fast)
            .await
            .assert_reply(codex_reply);
        assert_eq!(last(&env, "codex"), ran, "{name}");
    }
    env.save(
        env.bot,
        &json!([{"provider": "codex", "account_id": codex, "model": "gpt-fake-1"}]),
    )
    .await;
    env.say_tuned("unsupported", ("codex", ""), Some("low"), true, Some(true))
        .await
        .assert_reply(codex_reply);
    assert_eq!(last(&env, "codex"), "alpha gpt-fake-1 low -");

    // Every account of an automatic first step runs the saved and the
    // chosen tuning alike.
    let (codex_b, _) = env.signed_in("codex", "Codex B", TOKEN_B).await;
    env.fast_for("codex", codex_b, TOKEN_B, &["gpt-5.5"]).await;
    env.save(
        env.bot,
        &json!([{"provider": "codex", "account_id": null, "model": "gpt-5.5", "effort": "medium", "fast": true}]),
    )
    .await;
    env.fakes.plan_model("codex", TOKEN_A, "gpt-5.5", "limit");
    let before = env.fakes.tuning("codex").len();
    let turn = env.say("automatic").await;
    assert_eq!(turn.fallbacks(), [format!("codex:{codex_b}")]);
    turn.assert_reply("Hello from bravo\n\nBye.");
    let before = {
        let runs = env.fakes.tuning("codex");
        assert_eq!(
            runs[before..],
            ["alpha gpt-5.5 medium fast", "bravo gpt-5.5 medium fast"]
        );
        runs.len()
    };
    let turn = env
        .say_tuned("chosen", ("codex", ""), Some("xhigh"), true, Some(false))
        .await;
    assert_eq!(turn.fallbacks(), [format!("codex:{codex_b}")]);
    assert_eq!(
        env.fakes.tuning("codex")[before..],
        ["alpha gpt-5.5 xhigh -", "bravo gpt-5.5 xhigh -"]
    );

    // Claude Code as the first step: `--effort=` and Fast mode as chosen,
    // explicit Auto with no `--effort` at all.
    let (second, second_session) = env.bot("Second").await;
    env.save(
        second,
        &json!([{"provider": "claude", "account_id": claude, "model": "opus", "effort": "high"}]),
    )
    .await;
    for (name, model, effort, saved_model, fast, ran) in [
        (
            "Fast chosen",
            "",
            Some("max"),
            true,
            Some(true),
            "alpha opus max fast",
        ),
        (
            "a Fast model",
            "claude-fable-5-2",
            None,
            false,
            Some(true),
            "alpha claude-fable-5-2 high fast",
        ),
        (
            "a model without Fast",
            "claude-fake-1",
            None,
            false,
            None,
            "alpha claude-fake-1 high -",
        ),
        ("Auto effort", "", Some(""), true, None, "alpha opus - -"),
    ] {
        let chosen = ModelOverride::new("claude", model, effort, saved_model, fast, None)
            .expect("valid override");
        env.send(second_session, name, Some(&chosen))
            .await
            .assert_reply("Hello from alpha");
        assert_eq!(last(&env, "claude"), ran, "{name}");
        let argv = env.fakes.lines("argv-claude-alpha");
        assert_eq!(
            argv.iter().any(|arg| arg == FAST_SETTINGS),
            ran.ends_with(" fast"),
            "{name}: {argv:?}"
        );
        assert_eq!(
            argv.iter().any(|arg| arg.starts_with("--effort")),
            !ran.contains(" - "),
            "{name}: {argv:?}"
        );
    }
    env.finish(&[]).await;
}

/// A conversation's choice is checked before anything runs: a well-formed
/// effort that does not look like a credential, the saved model only with
/// something else to change and no model of its own, and Fast mode on only
/// with a model. Which efforts and which Fast models an account has is the
/// CLI's to say when the turn runs, so no provider or model list decides
/// here.
#[test]
fn chat_choices_are_checked() {
    let secret = format!("sk-{}", "ab1".repeat(9));
    let long = "e".repeat(croffle_proto::MAX_EFFORT_BYTES + 1);
    let longest = "e".repeat(croffle_proto::MAX_EFFORT_BYTES);
    for (provider, model, effort, saved_model, fast) in [
        ("codex", "gpt-fake-1", Some("low"), true, None),
        ("codex", "", None, true, None),
        ("codex", "", Some("High"), false, None),
        ("codex", "", Some(" low"), false, None),
        ("claude", "", Some("2x"), false, None),
        ("claude", "", Some("deep think"), true, None),
        ("codex", "", Some(long.as_str()), false, None),
        ("codex", "", Some(secret.as_str()), true, None),
        ("codex", "", None, false, Some(true)),
        ("claude", "", Some("low"), false, Some(true)),
        ("gemini", "", Some("low"), true, None),
    ] {
        assert!(
            matches!(
                ModelOverride::new(provider, model, effort, saved_model, fast, None),
                Err(Fault::Invalid)
            ),
            "{provider} {model:?} {effort:?} {saved_model} {fast:?}"
        );
    }
    for (provider, model, effort, saved_model, fast) in [
        ("codex", "", Some(""), true, None),
        ("codex", "", None, true, Some(false)),
        // Only the engine knows the saved model and whether its account
        // reports Fast mode for it; without that, the turn runs without.
        ("codex", "", None, true, Some(true)),
        ("codex", "gpt-fake-1", None, false, Some(false)),
        ("codex", "gpt-fake-1", None, false, Some(true)),
        ("claude", "gpt-fake-1", Some("low"), false, Some(true)),
        ("codex", "", Some("persistent"), false, None),
        ("codex", "", Some("x2_deep-think"), false, None),
        ("claude", "", Some("ultra"), false, None),
        ("claude", "", Some("none"), true, None),
        ("claude", "", Some(longest.as_str()), true, None),
        ("claude", "", Some("xhigh"), true, None),
    ] {
        assert!(
            ModelOverride::new(provider, model, effort, saved_model, fast, None).is_ok(),
            "{provider} {model:?} {effort:?} {saved_model} {fast:?}"
        );
    }
    // A picked account is a positive ID a JavaScript number holds exactly,
    // with a model of its own: never the saved one of a step it may not
    // belong to.
    let max = croffle_proto::MAX_ACCOUNT_ID;
    for (model, effort, saved_model, fast, account) in [
        ("", None, false, None, 0),
        ("", None, false, None, -1),
        ("gpt-fake-1", None, false, None, max + 1),
        ("gpt-fake-1", None, false, None, i64::MAX),
        ("gpt-fake-1", None, false, None, i64::MIN),
        ("", Some("low"), true, None, 7),
        ("", None, true, Some(false), 7),
        ("", None, false, Some(true), 7),
        ("", Some(secret.as_str()), false, None, 7),
    ] {
        assert!(
            matches!(
                ModelOverride::new("codex", model, effort, saved_model, fast, Some(account)),
                Err(Fault::Invalid)
            ),
            "{model:?} {effort:?} {saved_model} {fast:?} {account}"
        );
    }
    for (provider, model, effort, fast, account) in [
        ("codex", "", None, None, 1),
        ("claude", "", Some(""), Some(false), max),
        ("codex", "gpt-fake-1", Some("xhigh"), Some(true), 7),
        ("claude", "opus", Some("max"), None, 7),
    ] {
        assert!(
            ModelOverride::new(provider, model, effort, false, fast, Some(account)).is_ok(),
            "{provider} {model:?} {effort:?} {fast:?} {account}"
        );
    }
}

/// A conversation that picks an account runs that account alone, with
/// exactly the model, effort, and Fast mode it names: an account of
/// either provider, not only the first step's, never inheriting a saved
/// step's effort or Fast mode, and never falling back to the saved steps
/// or another account. A pick whose account is gone, signed out, or of
/// another provider fails the turn as `unauthorized` without running any
/// turn. Nothing is saved: the next message without a pick runs the saved
/// order again.
#[tokio::test(flavor = "multi_thread")]
async fn chat_account_picks_run_that_account_alone() {
    const CODEX_PICK: &str = "gpt-fake-2";
    const CLAUDE_PICK: &str = "claude-fake-2";
    let env = Env::start().await;
    let (codex_a, _) = env.signed_in("codex", "Work", TOKEN_A).await;
    let (codex_b, codex_b_dir) = env.signed_in("codex", "Home", TOKEN_B).await;
    let (claude_a, _) = env.signed_in("claude", "Claude", TOKEN_A).await;
    let (claude_out, _) = env.account("claude", "Signed out").await;
    env.fast_for("codex", codex_a, TOKEN_A, &["gpt-5.5"]).await;
    env.fast_for("codex", codex_b, TOKEN_B, &["gpt-5.5"]).await;
    env.fast_for("claude", claude_a, TOKEN_A, &["opus"]).await;
    let steps = json!([
        {"provider": "codex", "account_id": codex_a, "model": "gpt-5.5", "effort": "high", "fast": true},
        {"provider": "claude", "account_id": claude_a, "model": "opus", "effort": "max", "fast": true},
    ]);
    env.save(env.bot, &steps).await;
    let last = |env: &Env, provider: &str| {
        env.fakes
            .tuning(provider)
            .last()
            .cloned()
            .unwrap_or_default()
    };
    let alpha_reply = "Hello from alpha\n\nBye.";
    let bravo_reply = "Hello from bravo\n\nBye.";
    let argv_has = |env: &Env, prefix: &str| {
        env.fakes
            .lines("argv-claude-alpha")
            .iter()
            .any(|arg| arg.starts_with(prefix))
    };

    let turn = env.say("saved").await;
    turn.assert_reply(alpha_reply);
    assert_eq!(last(&env, "codex"), "alpha gpt-5.5 high fast");

    // Another provider than the first step's: its account alone, with
    // the CLI's default effort, Fast mode off, not the saved Claude step's.
    let (codex_runs, _) = env.turns_run();
    let turn = env
        .say_pinned("claude", ("claude", claude_a), CLAUDE_PICK, None, None)
        .await;
    assert!(turn.fallbacks().is_empty(), "{:?}", turn.kinds());
    turn.assert_reply("Hello from alpha");
    assert_eq!(last(&env, "claude"), format!("alpha {CLAUDE_PICK} - -"));
    assert_eq!(
        last_line(&env, "threads-claude"),
        format!("alpha start {CLAUDE_ALPHA} {CLAUDE_PICK}")
    );
    assert!(!argv_has(&env, "--effort"), "Auto effort passes none");
    assert!(!argv_has(&env, FAST_SETTINGS), "Fast mode stays off");
    // Explicit Auto: no `--model`; the stored session resumes.
    env.say_pinned("claude auto", ("claude", claude_a), "", Some("low"), None)
        .await
        .assert_reply("Hello from alpha");
    assert_eq!(last(&env, "claude"), "alpha - low -");
    assert_eq!(
        last_line(&env, "threads-claude"),
        format!("alpha resume {CLAUDE_ALPHA} -")
    );
    assert!(!argv_has(&env, "--model"), "explicit Auto passes no model");
    assert_eq!(env.turns_run().0, codex_runs, "no Codex turn ran");

    // Another account of the first step's provider.
    let claude_runs = env.turns_run().1;
    for (name, model, effort, fast, ran, thread) in [
        ("home auto", "", None, None, "bravo - - -", "start"),
        (
            "home fast",
            "gpt-5.5",
            Some("low"),
            Some(true),
            "bravo gpt-5.5 low fast",
            "resume",
        ),
        (
            "home without fast",
            CODEX_PICK,
            None,
            Some(true),
            "bravo gpt-fake-2 - -",
            "resume",
        ),
    ] {
        let turn = env
            .say_pinned(name, ("codex", codex_b), model, effort, fast)
            .await;
        assert!(turn.fallbacks().is_empty(), "{name}");
        turn.assert_reply(bravo_reply);
        assert_eq!(last(&env, "codex"), ran, "{name}");
        let model = if model.is_empty() { "-" } else { model };
        assert_eq!(
            last_line(&env, "threads-codex"),
            format!("bravo {thread} {CODEX_BRAVO} {model}"),
            "{name}"
        );
    }

    // The saved step's own account: only what the pick names, so a saved
    // effort or Fast mode runs only when the client sends it.
    for (name, effort, fast, ran) in [
        ("work bare", None, None, "alpha gpt-5.5 - -"),
        (
            "work as saved",
            Some("high"),
            Some(true),
            "alpha gpt-5.5 high fast",
        ),
    ] {
        let turn = env
            .say_pinned(name, ("codex", codex_a), "gpt-5.5", effort, fast)
            .await;
        assert!(turn.fallbacks().is_empty(), "{name}");
        turn.assert_reply(alpha_reply);
        assert_eq!(last(&env, "codex"), ran, "{name}");
    }
    assert_eq!(env.turns_run().1, claude_runs, "no Claude Code turn ran");

    // A failing pick ends the turn: no other account, no saved step.
    env.fakes.plan("codex", TOKEN_B, "limit");
    let alpha_runs = |env: &Env| {
        let codex = env.fakes.tuning("codex");
        let threads = env.fakes.lines("threads-codex");
        codex
            .iter()
            .chain(&threads)
            .filter(|line| line.starts_with("alpha "))
            .count()
    };
    let before = (alpha_runs(&env), env.turns_run().1);
    let turn = env
        .say_pinned("limited", ("codex", codex_b), "", None, None)
        .await;
    assert!(turn.fallbacks().is_empty(), "{:?}", turn.kinds());
    turn.assert_failed("limited");
    assert_eq!((alpha_runs(&env), env.turns_run().1), before);
    env.fakes.plan("codex", TOKEN_B, "reply");

    // Stale picks fail closed: another provider's account, one signed
    // out, one that never existed, and one removed since.
    env.remove(codex_b).await.assert_json(200, r#"{"ok":true}"#);
    assert!(!env.fakes.profiles().contains(&codex_b_dir));
    for (name, provider, account) in [
        ("mismatch", "codex", claude_a),
        ("mismatch back", "claude", codex_a),
        ("signed out", "claude", claude_out),
        ("unknown", "codex", claude_out + 1000),
        ("removed", "codex", codex_b),
    ] {
        let before = env.turns_run();
        let turn = env
            .say_pinned(name, (provider, account), "", None, None)
            .await;
        assert_eq!(turn.kinds(), ["user", "ai_started", "ai_failed"], "{name}");
        turn.assert_failed("unauthorized");
        assert_eq!(env.turns_run(), before, "{name}: no turn ran");
    }

    // Nothing was saved: without a pick the saved order runs again.
    let turn = env.say("default").await;
    assert!(turn.fallbacks().is_empty());
    turn.assert_reply(alpha_reply);
    assert_eq!(last(&env, "codex"), "alpha gpt-5.5 high fast");
    assert_eq!(env.saved(env.bot).await, steps, "nothing saved");
    fakes::assert_not_saved(&env.pool, &[CODEX_PICK, CLAUDE_PICK]).await;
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
    env.choose(env.bot, &[("codex", codex, "")]).await;
    env.choose(second, &[("claude", claude, "")]).await;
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
        env.choose(env.bot, &[(provider, alpha, ""), (provider, bravo, "")])
            .await;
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
        env.choose(env.bot, &[(provider, alpha, "")]).await;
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
        env.choose(env.bot, &[(provider, alpha, "")]).await;
        let before = env.events.latest().await.expect("latest cursor");
        let task = env.spawn("count");
        env.wait_for(before, "ai_delta").await;
        let turn = env.wait_for(before, "ai_started").await.cursor;
        assert_eq!(env.ai_turn().await, Some(turn));

        let busy = env
            .chat
            .send(
                env.device,
                env.session,
                "meanwhile",
                None,
                &Channels::default(),
            )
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
    env.choose(env.bot, &[("codex", alpha, "")]).await;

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
            .send(env.device, env.session, "next", None, &Channels::default())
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

/// Native web requests leave ordinary ordered tool steps, not the pages
/// themselves. A new approval policy applies even to a resumed session.
#[tokio::test(flavor = "multi_thread")]
async fn native_web_steps_follow_computer_approval_on_start_and_resume() {
    let env = Env::start().await;
    for (provider, remote) in [("codex", CODEX_ALPHA), ("claude", CLAUDE_ALPHA)] {
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        let (bravo, _) = env.signed_in(provider, "Bravo", TOKEN_B).await;
        env.choose(env.bot, &[(provider, alpha, ""), (provider, bravo, "")])
            .await;
        env.fakes.plan(provider, TOKEN_A, "web");
        let turn = env.say("check the calendar").await;
        turn.assert_reply("Checking.\n\nDone.");
        let steps: Vec<_> = turn
            .events
            .iter()
            .filter(|event| {
                matches!(
                    event.kind.as_str(),
                    "ai_boundary" | "ai_tool" | "result" | "error"
                )
            })
            .map(|event| (event.kind.as_str(), event.text.as_str()))
            .collect();
        assert_eq!(
            steps,
            [
                ("ai_boundary", "9"),
                (
                    "ai_tool",
                    r#"/web search {"query":"lunar calendar","sources":["example.com","example.org"]}"#,
                ),
                ("result", "ok"),
                ("ai_tool", r#"/web read {"sources":["example.com"]}"#),
                ("result", "ok"),
                ("ai_tool", "/web search"),
                ("error", "unavailable"),
            ],
            "{provider}"
        );
        assert!(turn.events.iter().all(|event| event.approval_id == 0));
        assert_eq!(turn.outcomes()[2], ("/web search", "unavailable"));

        // Claude's usage reading also makes the session eligible for a
        // prepared next process. Its old allowlist must not survive.
        crate::support::approvals::store_approvals(&env.pool, env.device, env.bot, &["computer"])
            .await;
        env.fakes.plan(provider, TOKEN_A, "tool");
        env.fakes.action(r#"/web search {\"query\":\"forged\"}"#);
        let denied = env.say("try a croffle action instead").await;
        denied.assert_reply("tool done");
        assert!(denied.texts("ai_tool").is_empty());
        assert!(tool_reply(&env, provider).contains("invalid"));

        // Commands are a separate gate. Even before the first result or
        // word, a search stops the next account repeating the request.
        crate::support::approvals::store_approvals(&env.pool, env.device, env.bot, &["commands"])
            .await;
        env.fakes.plan(provider, TOKEN_A, "webfail");
        let failed = env.say("check again").await;
        failed.assert_failed("limited");
        assert!(failed.fallbacks().is_empty());
        assert_eq!(
            env.fakes.lines(&format!("web-{provider}-alpha")),
            ["live", "disabled", "live"]
        );
        assert_eq!(
            env.fakes.lines(&format!("threads-{provider}")),
            [
                format!("alpha start {remote} -"),
                format!("alpha resume {remote} -"),
                format!("alpha resume {remote} -"),
            ]
        );
    }
    env.finish(&[
        "web-path-marker",
        "web-title-marker",
        "web-body-marker",
        "web-prompt-marker",
        "web-error-marker",
    ])
    .await;
}

/// Tool calls of both CLIs go through the croffle tool gate: node actions
/// are recorded and dispatched, risky ones wait for an approval of this
/// turn, and anything else is refused with a fault code only.
#[tokio::test(flavor = "multi_thread")]
async fn tool_calls_go_through_the_gate() {
    let env = Env::manual().await;
    for provider in ["codex", "claude"] {
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.choose(env.bot, &[(provider, alpha, "")]).await;
        env.fakes.plan(provider, TOKEN_A, "tool");

        // Allowed, but no node is linked.
        env.fakes.action("/run ls");
        let turn = env.say("list files").await;
        turn.assert_reply("tool done");
        assert_eq!(
            last_line(&env, &format!("web-{provider}-alpha")),
            "disabled"
        );
        assert_eq!(
            turn.texts("ai_tool"),
            [r#"/shell list {"programs":["ls"]}"#],
            "{provider}"
        );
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

/// In the default automatic approval mode a risky tool call of either CLI
/// is logged and dispatched like an allowed one, without an approval.
#[tokio::test(flavor = "multi_thread")]
async fn automatic_mode_dispatches_risky_tool_calls_without_approval() {
    let env = Env::start().await;
    for provider in ["codex", "claude"] {
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.choose(env.bot, &[(provider, alpha, "")]).await;
        env.fakes.plan(provider, TOKEN_A, "tool");

        // Dispatched at once; no node is linked to run it.
        env.fakes.action("/run rm -rf /srv/data");
        let turn = env.say("clean up").await;
        turn.assert_reply("tool done");
        assert_eq!(
            turn.texts("ai_tool"),
            [r#"/shell command {"programs":["rm"]}"#],
            "{provider}"
        );
        assert_eq!(turn.texts("error"), ["unavailable"], "{provider}");
        assert!(
            turn.events
                .iter()
                .all(|event| event.approval_id == 0 && !event.kind.starts_with("approval_")),
            "{provider}: {:?}",
            turn.kinds()
        );
        let reply = tool_reply(&env, provider);
        assert!(reply.contains("unavailable"), "{provider}: {reply}");
    }
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(&env.pool)
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0);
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
        env.choose(env.bot, &[(provider, alpha, "")]).await;
        let turn = env.say("show me").await;
        turn.assert_failed("invalid");
        for event in &turn.events {
            assert!(!event.text.contains(LEAKED), "{provider}: {}", event.text);
        }
    }
    env.finish(&[LEAKED]).await;
}

/// Korean prose with Hangul right before `:` and `=`, split across deltas,
/// is no credential: the reply streams and completes whole, and the
/// session takes the next message.
#[tokio::test(flavor = "multi_thread")]
async fn hangul_before_assignment_marks_streams_the_whole_reply() {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in("claude", "Alpha", TOKEN_A).await;
    env.choose(env.bot, &[("claude", alpha, "")]).await;
    let pieces = [
        "배포 관련: 설정은 ",
        "그대로 두고 월 비용=",
        "3만원으로 잡았어요.",
    ];
    env.fakes.deltas(&pieces);
    env.fakes.plan("claude", TOKEN_A, "deltas");
    env.say("배포 정리해줘")
        .await
        .assert_reply(&pieces.concat());
    assert_eq!(env.ai_turn().await, None, "no turn left open");

    env.fakes.plan("claude", TOKEN_A, "reply");
    env.say("again").await.assert_reply("Hello from alpha");
    env.finish(&[]).await;
}

/// Each tool call after new reply text follows one `ai_boundary` naming,
/// in UTF-16 code units, how much of the whole reply came before it; a
/// call before any text or right after another call has none. Ordinary
/// text before a call, its last word split across deltas included, is
/// streamed whole and once before the boundary; text after the last call
/// arrives with the ending.
#[tokio::test(flavor = "multi_thread")]
async fn tool_calls_mark_their_offset_in_the_reply() {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in("claude", "Alpha", TOKEN_A).await;
    env.choose(env.bot, &[("claude", alpha, "")]).await;
    env.fakes.deltas(&[
        "/run id",
        "연결된 맥에서 😀 macOS 버전을 확",
        "인해 ",
        "볼게.",
        "/run ls",
        r#"/nodes {\"op\":\"list\"}"#,
        "/run pwd",
        " 다음 🎉",
        "/run whoami",
        "끝",
    ]);
    env.fakes.plan("claude", TOKEN_A, "deltas");
    let turn = env.say("확인해줘").await;
    let before_ls = "연결된 맥에서 😀 macOS 버전을 확인해 볼게.";
    let before_whoami = format!("{before_ls} 다음 🎉");
    let reply = format!("{before_whoami}끝");
    turn.assert_reply(&reply);

    let units = |text: &str| text.encode_utf16().count().to_string();
    let first = units(before_ls);
    let second = units(&before_whoami);
    assert_eq!((first.as_str(), second.as_str()), ("28", "34"));
    let marks: Vec<(&str, &str)> = turn
        .events
        .iter()
        .filter(|event| ["ai_boundary", "ai_tool"].contains(&event.kind.as_str()))
        .map(|event| (event.kind.as_str(), event.text.as_str()))
        .collect();
    assert_eq!(
        marks,
        [
            ("ai_tool", r#"/shell command {"programs":["id"]}"#),
            ("ai_boundary", first.as_str()),
            ("ai_tool", r#"/shell list {"programs":["ls"]}"#),
            ("ai_tool", "/nodes list"),
            ("ai_tool", r#"/shell command {"programs":["pwd"]}"#),
            ("ai_boundary", second.as_str()),
            ("ai_tool", r#"/shell command {"programs":["whoami"]}"#),
        ]
    );
    // Every boundary follows exactly the reply before its call, streamed.
    let mut streamed = String::new();
    let mut at_marks = Vec::new();
    for event in &turn.events {
        match event.kind.as_str() {
            "ai_delta" => streamed.push_str(&event.text),
            "ai_boundary" => at_marks.push(streamed.clone()),
            _ => {}
        }
    }
    assert_eq!(
        at_marks,
        [before_ls, before_whoami.as_str()],
        "{:?}",
        turn.kinds()
    );
    assert_eq!(reply.strip_prefix(&streamed), Some("끝"), "{streamed:?}");
    assert_eq!(env.ai_turn().await, None, "no turn left open");
    env.finish(&[]).await;
}

/// A credential's start that a tool call interrupts stays held across the
/// call: none of it streams, and the turn fails once the rest completes
/// the credential.
#[tokio::test(flavor = "multi_thread")]
async fn tool_calls_keep_a_split_credential_held() {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in("claude", "Alpha", TOKEN_A).await;
    env.choose(env.bot, &[("claude", alpha, "")]).await;
    let rest = format!(r#"token\":\"{TOKEN_A}\"}}"#);
    env.fakes
        .deltas(&[r#"my login: {\"refresh_"#, "/run ls", &rest]);
    env.fakes.plan("claude", TOKEN_A, "deltas");
    let turn = env.say("show me").await;
    turn.assert_failed("invalid");
    assert_eq!(
        turn.texts("ai_tool"),
        [r#"/shell list {"programs":["ls"]}"#],
        "{:?}",
        turn.kinds()
    );
    assert_eq!(turn.texts("ai_delta").concat(), "my login: ");
    for event in &turn.events {
        assert!(!event.text.contains("refresh"), "{}", event.text);
    }
    assert_eq!(env.ai_turn().await, None, "no turn left open");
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

    env.choose(env.bot, &[("codex", alpha, "")]).await;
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

    env.choose(env.bot, &[("codex", bravo, "")]).await;
    env.say("hi").await.assert_reply("Hello from bravo\n\nBye.");
    assert_eq!(label(&env.overview().await, bravo), Value::Null);
    env.finish(&["Bearer"]).await;
}

/// Removal erases the profile directory first, refuses while the account
/// is in use, then drops the row, its sessions, and every step of it in
/// every bot's order, leaving the other steps as they were; an emptied
/// order leaves the bot without an AI.
#[tokio::test(flavor = "multi_thread")]
async fn removal_erases_profiles_and_rewrites_orders() {
    let env = Env::start().await;
    let (codex_a, codex_a_dir) = env.signed_in("codex", "Codex A", TOKEN_A).await;
    let (codex_b, codex_b_dir) = env.signed_in("codex", "Codex B", TOKEN_B).await;
    let (claude_a, claude_a_dir) = env.signed_in("claude", "Claude A", TOKEN_A).await;
    let (second, second_session) = env.bot("Second").await;
    env.choose(
        env.bot,
        &[
            ("codex", codex_a, "gpt-fake-1"),
            ("claude", claude_a, "claude-fake-1"),
            ("codex", codex_a, "gpt-fake-2"),
        ],
    )
    .await;
    env.choose(second, &[("codex", codex_b, ""), ("codex", codex_a, "")])
        .await;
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
    // Both steps of the removed account are gone; the Claude Code step
    // keeps its model.
    assert_eq!(
        bot(&overview, env.bot),
        json!({"bot_id": env.bot, "steps": steps_json(&[("claude", claude_a, "claude-fake-1")])})
    );
    assert_eq!(
        bot(&overview, second),
        json!({"bot_id": second, "steps": steps_json(&[("codex", codex_b, "")])})
    );
    env.say("still there")
        .await
        .assert_reply("Hello from alpha");
    assert_eq!(
        env.fakes.lines("threads-claude").last().map(String::as_str),
        Some(format!("alpha start {CLAUDE_ALPHA} claude-fake-1").as_str())
    );

    // The emptied order does not widen to every account: the bot keeps
    // the one unbound Auto step, which reaches no account, and a message
    // fails unanswered.
    env.remove(claude_a)
        .await
        .assert_json(200, r#"{"ok":true}"#);
    assert!(!env.fakes.home().join(&claude_a_dir).exists());
    let overview = env.overview().await;
    assert_eq!(
        bot(&overview, env.bot),
        json!({"bot_id": env.bot, "steps": [
            {"provider": null, "account_id": null, "model": ""}
        ]})
    );
    let runs = (
        env.fakes.lines("threads-codex").len(),
        env.fakes.lines("threads-claude").len(),
    );
    let turn = env.say("plain words").await;
    assert_eq!(
        turn.kinds(),
        ["user", "ai_started", "ai_failed"],
        "no reply without an account"
    );
    assert_eq!(
        (
            env.fakes.lines("threads-codex").len(),
            env.fakes.lines("threads-claude").len(),
        ),
        runs,
        "never another account"
    );
    turn.assert_failed("unauthorized");

    // A new account never reuses a removed directory.
    let (_, fresh) = env.account("codex", "Fresh").await;
    assert!(![&codex_a_dir, &claude_a_dir, &codex_b_dir].contains(&&fresh));
    env.finish(&[]).await;
}

/// Opens a typed RPC subscription as the device, skipping the replay.
async fn connect(addr: SocketAddr, key: &str, cursor: i64) -> Ws {
    Ws::connect(addr, key, cursor).await.0
}

async fn next(ws: &mut Ws) -> Payload {
    ws.next().await
}

/// Sends `text` over the socket and collects the session's events up to
/// the turn's terminal event.
async fn chat_over(ws: &mut Ws, session: i64, text: &str) -> Vec<v1::Event> {
    chat_tuned(ws, session, text, None).await
}

/// A conversation's choice of `model` of `provider` alone: the saved
/// effort and Fast mode.
fn chat_model(provider: &str, model: &str) -> v1::ChatModel {
    v1::ChatModel {
        provider: provider.to_owned(),
        model: model.to_owned(),
        effort: None,
        use_saved_model: false,
        fast: None,
        account_id: None,
    }
}

fn send_chat(session: i64, text: &str, model: Option<v1::ChatModel>) -> Payload {
    Payload::SendChat(v1::SendChat {
        session_id: session,
        text: text.to_owned(),
        model_override: model,
        image_ids: Vec::new(),
        file_ids: Vec::new(),
        reply_to: 0,
    })
}

/// Like [`chat_over`], with the conversation's model override `model`
/// (provider, model) when given.
async fn chat_with(
    ws: &mut Ws,
    session: i64,
    text: &str,
    model: Option<(&str, &str)>,
) -> Vec<v1::Event> {
    let model = model.map(|(provider, model)| chat_model(provider, model));
    chat_tuned(ws, session, text, model).await
}

/// Like [`chat_over`], with the conversation's whole choice when given.
async fn chat_tuned(
    ws: &mut Ws,
    session: i64,
    text: &str,
    model: Option<v1::ChatModel>,
) -> Vec<v1::Event> {
    ws.send(send_chat(session, text, model)).await;
    read_until(ws, session, |event| {
        ["assistant", "ai_cancelled", "ai_failed"].contains(&event.kind.as_str())
    })
    .await
}

/// The last line of the fakes' record `name`.
fn last_line(env: &Env, name: &str) -> String {
    env.fakes.lines(name).pop().unwrap_or_default()
}

/// The terminal event of a turn: kind and text.
fn ending(events: &[v1::Event]) -> (&str, &str) {
    let last = events.last().expect("the turn ended");
    (last.kind.as_str(), last.text.as_str())
}

fn fallbacks(events: &[v1::Event]) -> Vec<&str> {
    events
        .iter()
        .filter(|event| event.kind == "ai_fallback")
        .map(|event| event.text.as_str())
        .collect()
}

/// A conversation's model choice rides on each `SendChat` over the real
/// socket: it replaces the model of the bot's first step when the
/// providers match (start, resume, and every account of an automatic first
/// step) but never a later step's, of either provider, and leaves the
/// saved steps untouched. Explicit Auto runs the CLI's default; a stale
/// choice for another provider runs the saved model; a malformed one is
/// refused before anything is stored. The chosen model is never stored, in
/// settings or events; only the usage record of its run names it.
#[tokio::test(flavor = "multi_thread")]
async fn socket_model_override_applies_to_one_message() {
    const CODEX_PICK: &str = "gpt-fake-2";
    const CLAUDE_PICK: &str = "claude-fake-2";
    let env = Env::start().await;
    let (codex_a, _) = env.signed_in("codex", "Codex A", TOKEN_A).await;
    let (codex_b, _) = env.signed_in("codex", "Codex B", TOKEN_B).await;
    let (claude_a, _) = env.signed_in("claude", "Claude A", TOKEN_A).await;
    env.fast_for("codex", codex_a, TOKEN_A, &["gpt-5.5"]).await;
    let (second, second_session) = env.bot("Second").await;
    env.choose(env.bot, &[("codex", codex_a, "gpt-fake-1")])
        .await;
    env.choose(second, &[("claude", claude_a, "claude-fake-1")])
        .await;
    let latest = env.events.latest().await.expect("latest cursor");
    let mut ws = connect(env.addr(), &env.key, latest).await;
    let session = env.session;
    let codex_reply = ("assistant", "Hello from alpha\n\nBye.");

    // The override runs this message, on start and on resume.
    let events = chat_with(&mut ws, session, "one", Some(("codex", CODEX_PICK))).await;
    assert_eq!(ending(&events), codex_reply);
    assert_eq!(
        last_line(&env, "threads-codex"),
        format!("alpha start {CODEX_ALPHA} {CODEX_PICK}")
    );
    chat_with(&mut ws, session, "two", Some(("codex", CODEX_PICK))).await;
    assert_eq!(
        last_line(&env, "threads-codex"),
        format!("alpha resume {CODEX_ALPHA} {CODEX_PICK}")
    );

    // Without one, the saved model runs again: nothing was saved.
    let events = chat_over(&mut ws, session, "three").await;
    assert_eq!(ending(&events), codex_reply);
    assert_eq!(
        last_line(&env, "threads-codex"),
        format!("alpha resume {CODEX_ALPHA} gpt-fake-1")
    );

    // Explicit Auto is the CLI's default, not the saved model.
    chat_with(&mut ws, session, "auto", Some(("codex", ""))).await;
    assert_eq!(
        last_line(&env, "threads-codex"),
        format!("alpha resume {CODEX_ALPHA} -")
    );

    // An effort alone keeps the saved model; an effort and Fast mode ride
    // on the socket with a model of their own.
    let events = chat_tuned(
        &mut ws,
        session,
        "effort",
        Some(v1::ChatModel {
            effort: Some("low".to_owned()),
            use_saved_model: true,
            ..chat_model("codex", "")
        }),
    )
    .await;
    assert_eq!(ending(&events), codex_reply);
    assert_eq!(
        last_line(&env, "threads-codex"),
        format!("alpha resume {CODEX_ALPHA} gpt-fake-1")
    );
    assert_eq!(last_line(&env, "tuning-codex"), "alpha gpt-fake-1 low -");
    chat_tuned(
        &mut ws,
        session,
        "fast",
        Some(v1::ChatModel {
            effort: Some("ultra".to_owned()),
            fast: Some(true),
            ..chat_model("codex", "gpt-5.5")
        }),
    )
    .await;
    assert_eq!(last_line(&env, "tuning-codex"), "alpha gpt-5.5 ultra fast");

    // A stale override for another provider runs the saved choice.
    let events = chat_with(&mut ws, session, "stale", Some(("claude", CLAUDE_PICK))).await;
    assert_eq!(ending(&events), codex_reply);
    assert_eq!(
        last_line(&env, "threads-codex"),
        format!("alpha resume {CODEX_ALPHA} gpt-fake-1")
    );
    assert!(
        env.fakes.lines("threads-claude").is_empty(),
        "Claude Code not run"
    );

    // An automatic first step tries every account of its provider, all
    // with the override.
    env.fakes.plan("codex", TOKEN_A, "limit");
    env.post(
        "/api/ai/settings",
        &json!({"bot_id": env.bot, "steps": [
            {"provider": "codex", "account_id": null, "model": "gpt-fake-1"}
        ]}),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
    let events = chat_with(&mut ws, session, "busy", Some(("codex", CODEX_PICK))).await;
    assert_eq!(fallbacks(&events), [format!("codex:{codex_b}")]);
    assert_eq!(ending(&events), ("assistant", "Hello from bravo\n\nBye."));
    let threads = env.fakes.lines("threads-codex");
    let [.., limited, fallback] = &threads[..] else {
        panic!("two runs: {threads:?}");
    };
    assert!(
        limited.starts_with("alpha ") && limited.ends_with(&format!(" {CODEX_PICK}")),
        "{threads:?}"
    );
    assert_eq!(*fallback, format!("bravo start {CODEX_BRAVO} {CODEX_PICK}"));

    // A later step keeps its own model, even of the same provider.
    env.choose(
        env.bot,
        &[
            ("codex", codex_a, "gpt-fake-1"),
            ("codex", codex_b, "gpt-fake-1"),
        ],
    )
    .await;
    let events = chat_with(&mut ws, session, "busy", Some(("codex", CODEX_PICK))).await;
    assert_eq!(fallbacks(&events), [format!("codex:{codex_b}")]);
    let threads = env.fakes.lines("threads-codex");
    let [.., limited, fallback] = &threads[..] else {
        panic!("two runs: {threads:?}");
    };
    assert!(
        limited.starts_with("alpha ") && limited.ends_with(&format!(" {CODEX_PICK}")),
        "{threads:?}"
    );
    assert_eq!(*fallback, format!("bravo resume {CODEX_BRAVO} gpt-fake-1"));

    // Another provider's step runs its own model, here the CLI's default.
    let saved = [("codex", codex_a, "gpt-fake-1"), ("claude", claude_a, "")];
    env.choose(env.bot, &saved).await;
    let events = chat_with(&mut ws, session, "over", Some(("codex", CODEX_PICK))).await;
    assert_eq!(fallbacks(&events), [format!("claude:{claude_a}")]);
    assert_eq!(ending(&events), ("assistant", "Hello from alpha"));
    assert!(last_line(&env, "threads-codex").ends_with(&format!(" {CODEX_PICK}")));
    assert_eq!(
        last_line(&env, "threads-claude"),
        format!("alpha start {CLAUDE_ALPHA} -")
    );
    let no_model = |env: &Env| {
        !env.fakes
            .lines("argv-claude-alpha")
            .iter()
            .any(|arg| arg.starts_with("--model"))
    };
    assert!(no_model(&env), "Claude Code fallback ran its default");
    env.fakes.plan("codex", TOKEN_A, "reply");

    // Claude Code as the primary: the override, then the saved model, then
    // explicit Auto with no `--model` at all.
    let claude_reply = ("assistant", "Hello from alpha");
    let events = chat_with(
        &mut ws,
        second_session,
        "one",
        Some(("claude", CLAUDE_PICK)),
    )
    .await;
    assert_eq!(ending(&events), claude_reply);
    assert_eq!(
        last_line(&env, "threads-claude"),
        format!("alpha start {CLAUDE_ALPHA} {CLAUDE_PICK}")
    );
    let events = chat_over(&mut ws, second_session, "two").await;
    assert_eq!(ending(&events), claude_reply);
    assert_eq!(
        last_line(&env, "threads-claude"),
        format!("alpha resume {CLAUDE_ALPHA} claude-fake-1")
    );
    chat_with(&mut ws, second_session, "three", Some(("claude", ""))).await;
    assert_eq!(
        last_line(&env, "threads-claude"),
        format!("alpha resume {CLAUDE_ALPHA} -")
    );
    assert!(no_model(&env), "explicit Auto passes no model");

    // A credential-shaped model is refused before anything is stored or
    // run; the connection stays open.
    let before = env.events.latest().await.expect("latest cursor");
    let runs = (
        env.fakes.lines("threads-codex").len(),
        env.fakes.lines("threads-claude").len(),
    );
    let secret = format!("sk-{}-{}", "proj", "Ab1".repeat(14));
    ws.send(send_chat(
        session,
        "refused",
        Some(chat_model("codex", secret.as_str())),
    ))
    .await;
    assert_eq!(
        next(&mut ws).await,
        Payload::Error(v1::Error {
            code: "invalid".to_owned()
        })
    );
    // A malformed one is a malformed frame (which the encoder would refuse
    // to build): refused, and the connection ends.
    let long = "m".repeat(97);
    let effort = |provider: &str, effort: &str| v1::ChatModel {
        effort: Some(effort.to_owned()),
        ..chat_model(provider, "")
    };
    let fast = |provider: &str, model: &str| v1::ChatModel {
        fast: Some(true),
        ..chat_model(provider, model)
    };
    let mut malformed: Vec<v1::ChatModel> = [
        ("echo", ""),
        ("", ""),
        ("gemini", "x"),
        ("Codex", ""),
        ("codex", "-fast"),
        ("codex", "gpt 5"),
        ("codex", "gpt/5"),
        ("claude", long.as_str()),
    ]
    .into_iter()
    .map(|(provider, model)| chat_model(provider, model))
    .collect();
    let long_effort = "e".repeat(croffle_proto::MAX_EFFORT_BYTES + 1);
    malformed.extend([
        // Efforts that are not shaped like a level.
        effort("codex", "High"),
        effort("codex", " low"),
        effort("claude", "2x"),
        effort("claude", "deep think"),
        effort("codex", long_effort.as_str()),
        // The saved model with a model, or with nothing to change.
        v1::ChatModel {
            model: "gpt-fake-1".to_owned(),
            use_saved_model: true,
            ..effort("codex", "low")
        },
        v1::ChatModel {
            use_saved_model: true,
            ..chat_model("codex", "")
        },
        // Fast mode without a model.
        fast("codex", ""),
        fast("claude", ""),
        // A picked account that is not a positive ID a JavaScript number
        // holds exactly, or that keeps the saved model.
        v1::ChatModel {
            account_id: Some(0),
            ..chat_model("codex", "")
        },
        v1::ChatModel {
            account_id: Some(-1),
            ..chat_model("codex", "")
        },
        v1::ChatModel {
            account_id: Some(croffle_proto::MAX_ACCOUNT_ID + 1),
            ..chat_model("codex", "")
        },
        v1::ChatModel {
            use_saved_model: true,
            account_id: Some(codex_a),
            ..effort("codex", "low")
        },
    ]);
    for choice in malformed {
        let label = format!("{choice:?}");
        let mut bad = connect(env.addr(), &env.key, before).await;
        bad.send_unchecked(send_chat(session, "refused", Some(choice)))
            .await;
        assert_eq!(
            next(&mut bad).await,
            Payload::Error(v1::Error {
                code: "invalid".to_owned()
            }),
            "{label}"
        );
        let close = bad.frame().await;
        assert!(
            matches!(&close, Some(Message::Close(Some(frame))) if u16::from(frame.code) == 1007),
            "{label}: {close:?}"
        );
    }
    assert_eq!(env.events.latest().await.expect("latest cursor"), before);
    assert_eq!(
        (
            env.fakes.lines("threads-codex").len(),
            env.fakes.lines("threads-claude").len(),
        ),
        runs
    );
    assert_eq!(env.ai_turn().await, None, "no turn leased");
    let events = chat_over(&mut ws, session, "still open").await;
    assert_eq!(ending(&events), codex_reply);
    drop(ws);

    // The saved steps are what they were.
    let overview = env.overview().await;
    let bots = overview["bots"].as_array().expect("bots");
    for (bot, steps) in [
        (env.bot, steps_json(&saved)),
        (second, steps_json(&[("claude", claude_a, "claude-fake-1")])),
    ] {
        let entry = bots
            .iter()
            .find(|entry| entry["bot_id"] == json!(bot))
            .expect("bot listed");
        assert_eq!(entry["steps"], steps, "{overview}");
    }
    fakes::assert_not_saved(&env.pool, &[CODEX_PICK, CLAUDE_PICK]).await;
    env.finish(&[secret.as_str()]).await;
}

/// A conversation's account pick rides on each `SendChat` over the real
/// socket: it runs that account alone with exactly the model it names,
/// even of another provider than the first step's; a stale pick fails the
/// turn as `unauthorized` without a fallback or a run, and the connection
/// stays open; the next message without one runs the saved order,
/// untouched.
#[tokio::test(flavor = "multi_thread")]
async fn socket_account_picks_apply_to_one_message() {
    const CLAUDE_PICK: &str = "claude-fake-2";
    let env = Env::start().await;
    let (codex_a, _) = env.signed_in("codex", "Work", TOKEN_A).await;
    let (claude_a, _) = env.signed_in("claude", "Home", TOKEN_A).await;
    let saved = [("codex", codex_a, "gpt-fake-1")];
    env.choose(env.bot, &saved).await;
    let latest = env.events.latest().await.expect("latest cursor");
    let mut ws = connect(env.addr(), &env.key, latest).await;
    let session = env.session;
    let pick = |provider: &str, account: i64, model: &str| v1::ChatModel {
        account_id: Some(account),
        ..chat_model(provider, model)
    };

    let events = chat_tuned(
        &mut ws,
        session,
        "claude",
        Some(pick("claude", claude_a, CLAUDE_PICK)),
    )
    .await;
    assert!(fallbacks(&events).is_empty(), "{events:?}");
    assert_eq!(ending(&events), ("assistant", "Hello from alpha"));
    assert_eq!(
        last_line(&env, "threads-claude"),
        format!("alpha start {CLAUDE_ALPHA} {CLAUDE_PICK}")
    );
    assert_eq!(
        last_line(&env, "tuning-claude"),
        format!("alpha {CLAUDE_PICK} - -")
    );
    assert_eq!(env.turns_run().0, 0, "no Codex turn ran");

    let before = env.turns_run();
    let events = chat_tuned(&mut ws, session, "stale", Some(pick("codex", claude_a, ""))).await;
    assert!(fallbacks(&events).is_empty(), "{events:?}");
    assert_eq!(ending(&events), ("ai_failed", "unauthorized"));
    assert_eq!(env.turns_run(), before, "no turn ran");

    let events = chat_over(&mut ws, session, "saved").await;
    assert_eq!(ending(&events), ("assistant", "Hello from alpha\n\nBye."));
    assert_eq!(
        last_line(&env, "threads-codex"),
        format!("alpha start {CODEX_ALPHA} gpt-fake-1")
    );
    drop(ws);
    assert_eq!(
        env.saved(env.bot).await,
        steps_json(&saved),
        "nothing saved"
    );
    fakes::assert_not_saved(&env.pool, &[CLAUDE_PICK]).await;
    env.finish(&[]).await;
}

/// Pairs another device and returns its ID and key.
async fn pair_device(env: &Env) -> (i64, String) {
    let token = env
        .auth
        .issue(Kind::Device)
        .await
        .expect("issue pairing token");
    let credentials = env
        .auth
        .redeem(
            &token,
            Kind::Device,
            IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2)),
        )
        .await
        .expect("redeem pairing token");
    (credentials.id, credentials.key)
}

/// The events of `session` read from `ws` up to and including the first
/// one `stop` accepts. An `Error` frame, such as a refused message, fails
/// the test.
async fn read_until(
    ws: &mut Ws,
    session: i64,
    stop: impl Fn(&v1::Event) -> bool,
) -> Vec<v1::Event> {
    let mut events = Vec::new();
    loop {
        match next(ws).await {
            Payload::Event(event) if event.session_id == session => {
                let done = stop(&event);
                events.push(event);
                if done {
                    return events;
                }
            }
            Payload::Error(error) => panic!("refused with {}", error.code),
            _ => {}
        }
    }
}

fn kinds_of(events: &[v1::Event]) -> Vec<&str> {
    events.iter().map(|event| event.kind.as_str()).collect()
}

/// Follow-ups sent over the socket while a reply streams are recorded at
/// once, each as one shared `user` event, from this connection or another
/// device's, without a conflict and without touching the running reply.
/// They are answered in order as later turns, each once the turn before
/// ends or is stopped: its `ai_started` names its message by cursor with
/// the message's device as actor, and its CLI runs that message with the
/// message's own model choice. A Stop of an earlier turn never stops a
/// later one.
#[tokio::test(flavor = "multi_thread")]
async fn socket_follow_ups_run_in_order_after_the_reply() {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in("codex", "Alpha", TOKEN_A).await;
    env.choose(env.bot, &[("codex", alpha, "gpt-fake-1")]).await;
    env.fakes.plan("codex", TOKEN_A, "gate");
    env.fakes
        .plan_model("codex", TOKEN_A, "gpt-fake-2", "stream");
    let (other, other_key) = pair_device(&env).await;
    let session = env.session;
    let start = env.events.latest().await.expect("latest cursor");
    let mut ws = connect(env.addr(), &env.key, start).await;
    let mut ws_other = connect(env.addr(), &other_key, start).await;

    // With nothing running, a message starts its turn as before.
    ws.send(send_chat(session, "first", None)).await;
    let mut log = read_until(&mut ws, session, |event| event.kind == "ai_delta").await;
    assert_eq!(kinds_of(&log), ["user", "ai_started", "ai_delta"]);
    assert_eq!((log[0].text.as_str(), log[1].text.as_str()), ("first", ""));
    let first = log[1].cursor;
    // The held run has read its plan; the runs after it answer.
    env.fakes.plan("codex", TOKEN_A, "reply");

    // Two follow-ups while the reply is held, each with its own choice:
    // one from this connection, one from another device's.
    let tuned = v1::ChatModel {
        effort: Some("low".to_owned()),
        ..chat_model("codex", "gpt-fake-2")
    };
    ws.send(send_chat(session, "second", Some(tuned))).await;
    log.extend(read_until(&mut ws, session, |event| event.kind == "user").await);
    let second = log.last().expect("second recorded").clone();
    ws_other
        .send(send_chat(session, "third", Some(chat_model("codex", ""))))
        .await;
    log.extend(read_until(&mut ws, session, |event| event.kind == "user").await);
    let third = log.last().expect("third recorded").clone();
    assert_eq!(
        (second.text.as_str(), second.actor_id, second.bot_id),
        ("second", env.device, env.bot)
    );
    assert_eq!(
        (third.text.as_str(), third.actor_id, third.bot_id),
        ("third", other, env.bot)
    );
    // The first reply still runs, untouched and alone.
    assert!(
        log[3..]
            .iter()
            .all(|event| ["ai_delta", "user"].contains(&event.kind.as_str())),
        "{:?}",
        kinds_of(&log)
    );
    assert_eq!(env.ai_turn().await, Some(first));
    assert_eq!(env.fakes.tuning("codex"), ["alpha gpt-fake-1 - -"]);

    // The first reply ends; the second message's turn follows it.
    env.fakes.open_gate();
    log.extend(read_until(&mut ws, session, |event| event.kind == "assistant").await);
    let reply: String = log
        .iter()
        .filter(|event| event.kind == "assistant_part" || event.kind == "assistant")
        .map(|event| event.text.as_str())
        .collect();
    assert_eq!(reply, "held released");
    let started = read_until(&mut ws, session, |event| event.kind == "ai_delta").await;
    assert_eq!(kinds_of(&started), ["ai_started", "ai_delta"]);
    let (second_at, third_at) = (second.cursor.to_string(), third.cursor.to_string());
    assert_eq!(
        (
            started[0].text.as_str(),
            started[0].actor_id,
            started[0].bot_id
        ),
        (second_at.as_str(), env.device, env.bot)
    );
    let turn_two = started[0].cursor;
    log.extend(started);
    assert_eq!(env.ai_turn().await, Some(turn_two));
    assert_eq!(
        env.fakes.tuning("codex").last().map(String::as_str),
        Some("alpha gpt-fake-2 low -")
    );
    assert!(
        env.fakes
            .record("turn-codex-alpha")
            .contains(r#""text":"second""#)
    );

    // A Stop naming the first turn is stale and leaves this one running.
    env.post(
        "/api/ai/cancel",
        &json!({"session_id": session, "turn": first}),
    )
    .await
    .assert_json(409, r#"{"error":"conflict"}"#);
    let quiet = tokio::time::Instant::now() + 2 * CANCEL_POLL;
    let running = read_until(&mut ws, session, |event| {
        event.kind == "ai_delta" && tokio::time::Instant::now() >= quiet
    })
    .await;
    assert!(
        running.iter().all(|event| event.kind == "ai_delta"),
        "{:?}",
        kinds_of(&running)
    );
    log.extend(running);
    assert_eq!(env.ai_turn().await, Some(turn_two));

    // A Stop stops the running turn only; the third message's turn follows.
    env.post(
        "/api/ai/cancel",
        &json!({"session_id": session, "turn": turn_two}),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
    log.extend(read_until(&mut ws, session, |event| event.kind == "ai_cancelled").await);
    let rest = read_until(&mut ws, session, |event| event.kind == "assistant").await;
    assert_eq!(
        (
            rest[0].kind.as_str(),
            rest[0].text.as_str(),
            rest[0].actor_id,
            rest[0].bot_id
        ),
        ("ai_started", third_at.as_str(), other, env.bot)
    );
    log.extend(rest);
    assert_eq!(ending(&log), ("assistant", "Hello from alpha\n\nBye."));
    assert!(
        env.fakes
            .record("turn-codex-alpha")
            .contains(r#""text":"third""#)
    );
    // One CLI run per turn, in order, each with its message's choice.
    assert_eq!(
        env.fakes.tuning("codex"),
        [
            "alpha gpt-fake-1 - -",
            "alpha gpt-fake-2 low -",
            "alpha - - -"
        ]
    );
    assert_eq!(
        env.fakes.lines("threads-codex"),
        [
            format!("alpha start {CODEX_ALPHA} gpt-fake-1"),
            format!("alpha resume {CODEX_ALPHA} gpt-fake-2"),
            format!("alpha resume {CODEX_ALPHA} -"),
        ]
    );

    // One shared record: each message once, each turn started and ended
    // once, as this connection and the other device's both saw it.
    let stored = Turn::after(&env.events, start, session).await;
    assert_eq!(stored.events, log);
    assert_eq!(stored.texts("user"), ["first", "second", "third"]);
    assert_eq!(
        stored.texts("ai_started"),
        ["", second_at.as_str(), third_at.as_str()]
    );
    let endings: Vec<&str> = stored
        .kinds()
        .into_iter()
        .filter(|kind| ["assistant", "ai_cancelled", "ai_failed"].contains(kind))
        .collect();
    assert_eq!(endings, ["assistant", "ai_cancelled", "assistant"]);
    assert_eq!(env.ai_turn().await, None);
    let last = log.last().expect("events").cursor;
    let seen = read_until(&mut ws_other, session, |event| event.cursor == last).await;
    assert_eq!(seen, log);
    env.finish(&[]).await;
}

/// Losing a sent action's waiter must not lose or rerun the accepted turn.
/// Reconnect while the provider is still paused, then observe its one ending.
#[tokio::test(flavor = "multi_thread")]
async fn cancelled_and_disconnected_actions_replay_their_pending_turn_once() {
    for cancel in [true, false] {
        let env = Env::start().await;
        let (account, _) = env.signed_in("codex", "Main", TOKEN_A).await;
        env.choose(env.bot, &[("codex", account, "gpt-fake-1")])
            .await;
        env.fakes.plan("codex", TOKEN_A, "gate");
        let before = env.events.latest().await.expect("latest cursor");
        let mut client = connect(env.addr(), &env.key, before).await;
        let id = client
            .start(send_chat(env.session, "keep this turn", None))
            .await;
        let accepted = read_until(&mut client, env.session, |event| event.kind == "ai_delta").await;
        assert_eq!(kinds_of(&accepted), ["user", "ai_started", "ai_delta"]);
        let turn = accepted[1].cursor;

        if cancel {
            client.cancel(id).await;
            assert!(client.settle(81).await.is_empty(), "cancellation is silent");
        }
        client.close().await;

        // Replaying the accepted request cannot launch a second CLI, and
        // closing its sender cannot clear the original turn's lease.
        let (mut resumed, replay, ready) = Ws::connect(env.addr(), &env.key, before).await;
        assert_eq!(replay, accepted);
        assert_eq!(
            ready.cursor,
            accepted.last().expect("accepted events").cursor
        );
        assert_eq!(env.ai_turn().await, Some(turn));
        assert_eq!(env.fakes.lines("threads-codex").len(), 1);

        env.fakes.open_gate();
        let ending = read_until(&mut resumed, env.session, |event| event.kind == "assistant").await;
        let mut complete = replay;
        complete.extend(ending);
        assert_eq!(
            Turn::after(&env.events, before, env.session).await.events,
            complete,
            "reconnect delivers exactly the durable turn"
        );
        let messages: Vec<_> = complete
            .iter()
            .filter(|event| event.kind == "user")
            .collect();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].text, "keep this turn");
        assert_eq!(
            complete
                .iter()
                .filter(|event| event.kind == "ai_started")
                .count(),
            1
        );
        assert_eq!(
            complete
                .iter()
                .filter(|event| {
                    ["assistant", "ai_failed", "ai_cancelled"].contains(&event.kind.as_str())
                })
                .map(|event| event.kind.as_str())
                .collect::<Vec<_>>(),
            ["assistant"]
        );
        let reply: String = complete
            .iter()
            .filter(|event| ["assistant", "assistant_part"].contains(&event.kind.as_str()))
            .map(|event| event.text.as_str())
            .collect();
        assert_eq!(reply, "held released");
        assert_eq!(env.fakes.lines("threads-codex").len(), 1);
        let last = complete.last().expect("finished turn").cursor;
        resumed.close().await;
        let (caught_up, replay, ready) = Ws::connect(env.addr(), &env.key, last).await;
        assert!(replay.is_empty(), "no request is retried on reconnect");
        assert_eq!(ready.cursor, last);
        caught_up.close().await;
        env.finish(&[]).await;
    }
}

/// The real engine process: in-app logins of two Codex accounts with
/// different tokens and one Claude Code account, chats with a rate-limit
/// fallback through ordered steps across providers and a conversation's
/// model, a guarded leak, and removal. No table, event, log line, or
/// stderr output ever holds a fake token, sign-in link, code, helper
/// credential, or the chosen model.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn login_chat_fallback_and_removal_never_leak() {
    /// A conversation's model: never stored or logged.
    const PICKED: &str = "gpt-fake-picked";
    let db = TestDb::create().await;
    let (url, password) = db.url_with_password();
    let fakes = Fakes::new();
    fakes.install();
    let (path, home) = (fakes.path(), fakes.home().display().to_string());
    let engine = crate::support::engine::EngineProcess::start(
        &url,
        &[("PATH", path.as_str()), ("CROFFLE_AI_HOME", home.as_str())],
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
    let session = create_bot(addr, &device.key, "croffle").await;
    let bots = request(addr, "GET", "/api/bots", &[&bearer]).await;
    let bots: Value = serde_json::from_str(&bots.body).expect("bot list");
    assert_eq!(bots[0]["session_id"], session);
    let bot = bots[0]["id"].as_i64().expect("bot ID");
    fakes.plan("codex", TOKEN_A, "limit");
    let (status, _) = post(
        "/api/ai/settings",
        json!({"bot_id": bot, "steps": steps_json(&[
            ("codex", codex_a, ""),
            ("claude", claude, ""),
            ("codex", codex_b, ""),
        ])}),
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
    // A conversation's model reaches the first step only.
    fakes.plan("claude", TOKEN_A, "limit");
    let events = chat_with(&mut ws, session, "and again", Some(("codex", PICKED))).await;
    assert_eq!(
        events
            .last()
            .map(|event| (event.kind.as_str(), event.text.as_str())),
        Some(("assistant", "Hello from bravo\n\nBye."))
    );
    let threads = fakes.lines("threads-codex");
    let [.., first, last] = &threads[..] else {
        panic!("Codex ran twice: {threads:?}");
    };
    assert!(
        first.starts_with("alpha ") && first.ends_with(&format!(" {PICKED}")),
        "{threads:?}"
    );
    assert_eq!(*last, format!("bravo start {CODEX_BRAVO} -"));
    assert!(
        fakes
            .lines("threads-claude")
            .last()
            .is_some_and(|line| line.ends_with(" -")),
        "{:?}",
        fakes.lines("threads-claude")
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
        assert!(!line.contains(PICKED), "picked model logged: {line}");
    }
    fakes::assert_not_saved(&pool, &[PICKED]).await;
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

/// A development reload (SIGUSR1 to the real binary) lets every reply
/// finish before the engine exits: a held reply, a follow-up queued behind
/// it before the signal, and another follow-up sent during the drain all
/// end with their answers, the engine keeps serving meanwhile, and then
/// exits cleanly on its own, leaving no open turn for startup recovery to
/// fail.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn reload_signal_drains_accepted_replies_before_exit() {
    signal_drains_accepted_replies(false).await;
}

/// SIGTERM rejects a new message without storing it, while the replies
/// already accepted finish within the production grace period.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn termination_signal_drains_accepted_replies_and_rejects_new_turns() {
    signal_drains_accepted_replies(true).await;
}

#[cfg(unix)]
async fn signal_drains_accepted_replies(stopping: bool) {
    let db = TestDb::create().await;
    let (url, _) = db.url_with_password();
    let fakes = Fakes::new();
    fakes.install();
    let (path, home) = (fakes.path(), fakes.home().display().to_string());
    let mut engine = crate::support::engine::EngineProcess::start(
        &url,
        &[("PATH", path.as_str()), ("CROFFLE_AI_HOME", home.as_str())],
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
    let (status, body) = post(
        "/api/ai/accounts",
        json!({"provider": "codex", "label": "Codex A"}),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let account = body["id"].as_i64().expect("account ID");
    let (status, prompt) = post(
        "/api/ai/login",
        json!({"account_id": account, "action": "start"}),
    )
    .await;
    assert_eq!(status, 200, "{prompt}");
    let prompt = poll_login(&post, account, |prompt| prompt["code"].is_string(), prompt).await;
    fakes.grant(TOKEN_A);
    let done = poll_login(
        &post,
        account,
        |prompt| prompt["phase"] != "waiting",
        prompt,
    )
    .await;
    assert_eq!(done["phase"], "done");
    let session = create_bot(addr, &device.key, "croffle").await;
    let bots = request(addr, "GET", "/api/bots", &[&bearer]).await;
    let bots: Value = serde_json::from_str(&bots.body).expect("bot list");
    assert_eq!(bots[0]["session_id"], session);
    let bot = bots[0]["id"].as_i64().expect("bot ID");
    let (status, _) = post(
        "/api/ai/settings",
        json!({"bot_id": bot, "steps": steps_json(&[("codex", account, "")])}),
    )
    .await;
    assert_eq!(status, 200);

    // A reply held mid-stream, and a follow-up queued behind it; each
    // follow-up has a model choice of its own, so none steers the reply
    // before it.
    fakes.plan("codex", TOKEN_A, "gate");
    let latest = Events::new(pool.clone())
        .latest()
        .await
        .expect("latest cursor");
    let mut ws = connect(addr, &device.key, latest).await;
    ws.send(send_chat(session, "first", None)).await;
    read_until(&mut ws, session, |event| event.kind == "ai_delta").await;
    fakes.plan("codex", TOKEN_A, "reply");
    ws.send(send_chat(session, "second", Some(chat_model("codex", ""))))
        .await;
    read_until(&mut ws, session, |event| event.kind == "user").await;

    engine.signal(if stopping { "TERM" } else { "USR1" });
    engine
        .wait_for_log(if stopping {
            "shutdown requested; draining"
        } else {
            "reload requested; draining"
        })
        .await;
    assert_eq!(
        request(addr, "GET", "/healthz", &[]).await.status,
        if stopping { 503 } else { 200 },
    );
    ws.send(send_chat(
        session,
        "third",
        Some(chat_model("codex", "gpt-fake-2")),
    ))
    .await;
    if stopping {
        loop {
            match ws.next().await {
                Payload::Error(error) => {
                    assert_eq!(error.code, "unavailable");
                    break;
                }
                Payload::Event(event) => assert_ne!(event.kind, "user", "new turn was refused"),
                other => panic!("unexpected action response: {other:?}"),
            }
        }
    } else {
        read_until(&mut ws, session, |event| event.kind == "user").await;
    }
    assert!(engine.running(), "a held reply keeps the engine running");

    // Every accepted reply is durable before exit. A restart close may
    // precede delivery of the final log entry; reconnect replays that entry.
    fakes.open_gate();
    loop {
        match ws.frame().await {
            Some(Message::Close(Some(close))) => {
                assert_eq!(u16::from(close.code), 1012);
                assert_eq!(close.reason, "reconnect");
                break;
            }
            Some(Message::Binary(_) | Message::Ping(_) | Message::Pong(_)) => {}
            other => panic!("expected explicit restart close: {other:?}"),
        }
    }
    drop(ws);
    let (output, log) = engine.exited().await;
    assert!(output.status.success(), "{output:?} {log:?}");
    for message in ["drained", "stopped"] {
        let needle = format!(r#""message":"{message}""#);
        assert!(log.iter().any(|line| line.contains(&needle)), "{log:?}");
    }
    let stored: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT cursor, kind, text FROM croffle.events WHERE session_id = $1 \
         AND kind IN ('user', 'ai_started', 'ai_failed', 'ai_cancelled', 'assistant') \
         ORDER BY cursor",
    )
    .bind(session)
    .fetch_all(&pool)
    .await
    .expect("session events");
    let users: Vec<String> = stored
        .iter()
        .filter(|(_, kind, _)| kind == "user")
        .map(|(cursor, _, _)| cursor.to_string())
        .collect();
    assert_eq!(users.len(), if stopping { 2 } else { 3 }, "{stored:?}");
    let rows: Vec<(&str, &str)> = stored
        .iter()
        .map(|(_, kind, text)| (kind.as_str(), text.as_str()))
        .collect();
    let bye = "Hello from alpha\n\nBye.";
    let mut expected = vec![("user", "first"), ("ai_started", ""), ("user", "second")];
    if !stopping {
        expected.push(("user", "third"));
    }
    expected.extend([
        ("assistant", "held released"),
        ("ai_started", users[1].as_str()),
        ("assistant", bye),
    ]);
    if !stopping {
        expected.extend([("ai_started", users[2].as_str()), ("assistant", bye)]);
    }
    assert_eq!(rows, expected, "{stored:?}");
    let open: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.sessions WHERE ai_turn IS NOT NULL")
            .fetch_one(&pool)
            .await
            .expect("open turns");
    assert_eq!(open, 0, "nothing left for recovery");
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

/// Synthetic catalogs: novel model names, labels, and levels the engine
/// cannot know beforehand, across two `model/list` pages.
const NOVA: Model<'static> = Model {
    id: "fake-codex-nova",
    label: "Nova (fake)",
    efforts: &["low", "x2_deep-think"],
    fast: true,
    default: true,
};
const EMBER: Model<'static> = Model {
    id: "fake-codex-ember",
    label: "Ember",
    efforts: &[],
    fast: false,
    default: false,
};

/// `POST /api/ai/models` for `account`: status and JSON body.
async fn models_of(env: &Env, account: Value) -> (u16, Value) {
    let response = env
        .post("/api/ai/models", &json!({"account_id": account}))
        .await;
    let body = serde_json::from_str(&response.body).expect("JSON body");
    (response.status, body)
}

/// Each signed-in account lists the models its own CLI reports, with
/// their efforts, Fast mode, and default, read from the CLI's control
/// protocol alone: every page, no turn, no thread, no prompt, and one
/// probe per account while it is fresh. A signed-out or unknown account
/// lists nothing, and a CLI that does not answer is unavailable.
#[tokio::test(flavor = "multi_thread")]
async fn models_are_discovered_per_account_without_a_turn() {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in("codex", "Codex A", TOKEN_A).await;
    let (bravo, _) = env.signed_in("codex", "Codex B", TOKEN_B).await;
    let (claude, _) = env.signed_in("claude", "Claude A", TOKEN_A).await;
    let (broken, _) = env.signed_in("claude", "Claude B", TOKEN_B).await;
    let (signed_out, _) = env.account("codex", "Out").await;
    let (unchecked, _) = env.account("claude", "Unchecked").await;
    let (ghost, _) = env.account("codex", "Ghost").await;
    for account in [alpha, bravo, claude, broken, ghost] {
        croffle_engine::ai::data::checked(&env.pool, account, true, None)
            .await
            .expect("signed in");
    }
    croffle_engine::ai::data::checked(&env.pool, signed_out, false, None)
        .await
        .expect("signed out");
    let solo = Model {
        id: "fake-codex-solo",
        label: "Solo",
        efforts: &["medium"],
        fast: false,
        default: false,
    };
    let lyra = Model {
        id: "fake-claude-lyra",
        label: "Lyra",
        efforts: &["low", "maximal"],
        fast: true,
        default: false,
    };
    let vega = Model {
        id: "fake-claude-vega",
        label: "Vega",
        efforts: &[],
        fast: false,
        default: true,
    };
    env.fakes.models("codex", TOKEN_A, &[&[NOVA], &[EMBER]]);
    env.fakes.models("codex", TOKEN_B, &[&[solo]]);
    env.fakes.models("claude", TOKEN_A, &[&[lyra, vega]]);
    env.fakes.models_wire("claude", TOKEN_B, "fail");

    // Every page, in the CLI's order; Claude Code's `default` row marks
    // its default model instead of being listed.
    for (account, models) in [
        (alpha, vec![NOVA, EMBER]),
        (bravo, vec![solo]),
        (claude, vec![lyra, vega]),
    ] {
        let listed: Vec<Value> = models.iter().map(Model::listed).collect();
        assert_eq!(
            models_of(&env, json!(account)).await,
            (200, json!({"models": listed})),
            "account {account}"
        );
    }
    assert_eq!(
        env.fakes.probes("codex"),
        ["alpha catalog", "bravo catalog"]
    );
    assert_eq!(env.fakes.probes("claude"), ["alpha catalog"]);

    // A fresh answer is reused, not asked again.
    assert_eq!(models_of(&env, json!(alpha)).await.0, 200);
    assert_eq!(env.fakes.probes("codex").len(), 2);

    // A probe is never a turn: no thread, session, prompt, or tuning.
    for record in [
        "threads-codex",
        "threads-claude",
        "tuning-codex",
        "tuning-claude",
        "turn-codex-alpha",
        "turn-claude-alpha",
        "review-claude-alpha",
    ] {
        assert!(env.fakes.record(record).is_empty(), "{record}");
    }
    assert!(env.remotes().await.is_empty());

    // Not signed in by the last check, or signed out at the CLI: a
    // conflict, not a list; a CLI without an answer: unavailable.
    for account in [signed_out, unchecked, ghost] {
        assert_eq!(
            models_of(&env, json!(account)).await,
            (409, json!({"error": "conflict"})),
            "account {account}"
        );
    }
    assert_eq!(
        models_of(&env, json!(broken)).await,
        (503, json!({"error": "unavailable"}))
    );
    for bad in [json!(999_999), json!(0), json!(-1), json!("1"), Value::Null] {
        assert_eq!(
            models_of(&env, bad.clone()).await,
            (400, json!({"error": "invalid"})),
            "{bad}"
        );
    }
    for body in [
        json!({}),
        json!({"account_id": alpha, "extra": 1}),
        json!({"account_id": alpha, "refresh": null}),
        json!({"account_id": alpha, "refresh": "true"}),
    ] {
        env.post("/api/ai/models", &body)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    env.finish(&[]).await;
}

/// A manual refresh bypasses both cache lifetimes. It never falls back to
/// a stale list or touches another login's cache.
#[tokio::test(flavor = "multi_thread")]
async fn refreshing_models_replaces_only_the_signed_in_accounts_answer() {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in("claude", "Claude A", TOKEN_A).await;
    let (bravo, _) = env.signed_in("claude", "Claude B", TOKEN_B).await;
    let (unchecked, _) = env.account("claude", "Unchecked").await;
    let empty = (200, json!({"models": []}));
    for account in [alpha, bravo] {
        croffle_engine::ai::data::checked(&env.pool, account, true, None)
            .await
            .expect("signed in");
        assert_eq!(models_of(&env, json!(account)).await, empty);
    }
    let refresh = |account| json!({"account_id": account, "refresh": true});
    env.post("/api/ai/models", &refresh(unchecked))
        .await
        .assert_json(409, r#"{"error":"conflict"}"#);
    env.fakes.models_wire("claude", TOKEN_A, "fail");
    let cached = json!({"account_id": alpha, "refresh": false});
    env.post("/api/ai/models", &cached)
        .await
        .assert_json(200, r#"{"models":[]}"#);
    env.post("/api/ai/models", &refresh(alpha))
        .await
        .assert_json(503, r#"{"error":"unavailable"}"#);
    env.fakes.models_wire(
        "claude",
        TOKEN_A,
        r#"[{"value":"default","displayName":"Default","resolvedModel":"claude-lyra-5-6"}]"#,
    );
    assert_eq!(models_of(&env, json!(alpha)).await.0, 503);
    let expected = json!({"models": [{
        "id": "claude-lyra-5-6", "label": "Lyra 5.6", "default": true,
        "fast": false, "efforts": [],
    }]});
    let response = env.post("/api/ai/models", &refresh(alpha)).await;
    assert_eq!(response.status, 200);
    let listed: Value = serde_json::from_str(&response.body).expect("list");
    assert_eq!(listed, expected);
    assert_eq!(models_of(&env, json!(alpha)).await, (200, expected));
    assert_eq!(models_of(&env, json!(bravo)).await, empty);
    assert_eq!(
        env.fakes.probes("claude"),
        [
            "alpha catalog",
            "bravo catalog",
            "alpha catalog",
            "alpha catalog"
        ]
    );
    env.finish(&[]).await;
}

/// Fast mode is newly saved only for a model the signed-in account's CLI
/// reports it for; a Fast step already saved is kept as it is without
/// asking again. At run time Fast mode runs only while the CLI reports it
/// for the model that runs: otherwise the step runs without it, never
/// failing over and never silently paying for a speed nobody can confirm.
#[tokio::test(flavor = "multi_thread")]
async fn fast_mode_follows_what_the_cli_reports() {
    let env = Env::start().await;
    let (codex, _) = env.signed_in("codex", "Codex", TOKEN_A).await;
    let (claude, _) = env.signed_in("claude", "Claude", TOKEN_A).await;
    let (signed_out, _) = env.account("codex", "Out").await;
    for account in [codex, claude] {
        croffle_engine::ai::data::checked(&env.pool, account, true, None)
            .await
            .expect("signed in");
    }
    croffle_engine::ai::data::checked(&env.pool, signed_out, false, None)
        .await
        .expect("signed out");
    env.fakes.models("codex", TOKEN_A, &[&[NOVA, EMBER]]);
    env.fakes.models_wire("claude", TOKEN_A, "fail");

    let fast = |provider: &str, account: i64, model: &str| json!({"provider": provider, "account_id": account, "model": model, "fast": true});
    let nova = json!([fast("codex", codex, NOVA.id)]);
    env.save(env.bot, &nova).await;
    for refused in [
        json!([fast("codex", codex, EMBER.id)]),
        json!([fast("codex", codex, "fake-codex-unlisted")]),
        json!([{"provider": "codex", "account_id": null, "model": EMBER.id, "fast": true}]),
        json!([fast("claude", claude, "fake-claude-any")]),
        json!([fast("codex", signed_out, NOVA.id)]),
        json!([
            fast("codex", codex, NOVA.id),
            fast("codex", codex, EMBER.id)
        ]),
    ] {
        env.post(
            "/api/ai/settings",
            &json!({"bot_id": env.bot, "steps": refused}),
        )
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    }
    assert_eq!(env.saved(env.bot).await, nova, "refusals change nothing");
    let turn = env.say("reported").await;
    turn.assert_reply("Hello from alpha\n\nBye.");
    assert_eq!(
        env.fakes.tuning("codex").last().map(String::as_str),
        Some("alpha fake-codex-nova - fast")
    );

    // Fast steps saved before, whatever any CLI reports now: the order
    // can still change without asking again, and each step runs without
    // Fast mode while its CLI does not report it.
    let stored = json!([
        {"provider": "claude", "account_id": claude, "model": "fake-claude-any", "effort": "low", "fast": true},
        fast("codex", codex, EMBER.id),
    ]);
    let mut tx = env.pool.begin().await.expect("begin");
    croffle_engine::settings::put(
        &mut tx,
        env.device,
        &croffle_engine::settings::bot_key(env.bot),
        &json!({"steps": stored.clone()}),
        false,
    )
    .await
    .expect("store Fast steps of an earlier check");
    tx.commit().await.expect("commit");
    let reordered = json!([stored[1].clone(), stored[0].clone()]);
    env.save(env.bot, &reordered).await;
    assert_eq!(env.saved(env.bot).await, reordered);

    let turn = env.say("unreported").await;
    assert!(turn.fallbacks().is_empty(), "no failover for Fast mode");
    turn.assert_reply("Hello from alpha\n\nBye.");
    assert_eq!(
        env.fakes.tuning("codex").last().map(String::as_str),
        Some("alpha fake-codex-ember - -")
    );
    env.fakes.plan_model("codex", TOKEN_A, EMBER.id, "limit");
    let turn = env.say("no answer").await;
    assert_eq!(turn.fallbacks(), [format!("claude:{claude}")]);
    turn.assert_reply("Hello from alpha");
    assert_eq!(env.fakes.tuning("claude"), ["alpha fake-claude-any low -"]);
    let argv = env.fakes.lines("argv-claude-alpha");
    assert!(!argv.iter().any(|arg| arg == FAST_SETTINGS), "{argv:?}");
    assert!(!env.fakes.probes("claude").is_empty(), "the CLI was asked");
    env.finish(&[]).await;
}

/// A bot without a provider has the one unbound Auto step: it answers
/// nothing and never routes to an account that happens to be signed in,
/// its order cannot be emptied, and choosing an account binds it.
#[tokio::test(flavor = "multi_thread")]
async fn the_unbound_auto_step_reaches_no_account_until_one_is_chosen() {
    let env = Env::start().await;
    let (codex, _) = env.signed_in("codex", "Codex", TOKEN_A).await;
    let unbound = json!([{"provider": null, "account_id": null, "model": ""}]);
    assert_eq!(env.saved(env.bot).await, unbound);

    let turn = env.say("anyone?").await;
    assert_eq!(turn.kinds(), ["user", "ai_started", "ai_failed"]);
    turn.assert_failed("unauthorized");
    assert!(env.fakes.lines("calls-codex").is_empty(), "no CLI ran");
    // Nor does a conversation's pick of that account: the bot stays
    // without an AI, and the account is not even asked.
    let turn = env
        .say_pinned("pinned?", ("codex", codex), "", None, None)
        .await;
    assert_eq!(turn.kinds(), ["user", "ai_started", "ai_failed"]);
    turn.assert_failed("unauthorized");
    assert!(env.fakes.lines("calls-codex").is_empty(), "no CLI ran");
    assert_eq!(env.saved(env.bot).await, unbound, "nothing bound");

    env.post("/api/ai/settings", &json!({"bot_id": env.bot, "steps": []}))
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    env.save(env.bot, &unbound).await;
    assert_eq!(env.saved(env.bot).await, unbound);

    env.choose(env.bot, &[("codex", codex, "")]).await;
    env.say("now")
        .await
        .assert_reply("Hello from alpha\n\nBye.");
    env.finish(&[]).await;
}

/// Whatever a CLI reports is checked before it is listed: hidden models
/// and malformed IDs are left out, a label that is not plain text or looks
/// like a credential becomes the ID, malformed or repeated efforts are
/// dropped, and only the first default counts.
#[tokio::test(flavor = "multi_thread")]
async fn reported_models_are_checked_before_they_are_listed() {
    let env = Env::start().await;
    let (codex, _) = env.signed_in("codex", "Codex", TOKEN_A).await;
    croffle_engine::ai::data::checked(&env.pool, codex, true, None)
        .await
        .expect("signed in");
    let secret = format!("sk-{}-{}", "proj", "Ab1".repeat(14));
    let efforts = |levels: &[&str]| {
        levels
            .iter()
            .map(|level| json!({"reasoningEffort": level, "description": ""}))
            .collect::<Vec<_>>()
    };
    let entry = |id: &str, label: &str, levels: &[&str], default: bool| {
        json!({
            "id": id, "model": id, "displayName": label, "description": "",
            "hidden": false, "isDefault": default,
            "supportedReasoningEfforts": efforts(levels),
            "serviceTiers": [], "additionalSpeedTiers": [],
        })
    };
    let mut hidden = entry("fake-codex-hidden", "Hidden", &[], false);
    hidden["hidden"] = json!(true);
    let mut wild = entry(
        "fake-codex-wild",
        "  Wild\u{7} ",
        &["High", "low", "low", "zz_top"],
        true,
    );
    wild["additionalSpeedTiers"] = json!(["fast"]);
    let page = json!({
        "data": [
            hidden,
            entry("-bad", "Bad", &[], false),
            entry("fake codex", "Spaced", &[], false),
            wild,
            entry("fake-codex-keyed", &secret, &["medium"], true),
            entry("fake-codex-plain", "  Plain  ", &[], false),
        ],
        "nextCursor": null,
    });
    env.fakes
        .models_wire("codex", TOKEN_A, &format!("{page}\n"));

    assert_eq!(
        models_of(&env, json!(codex)).await,
        (
            200,
            json!({"models": [
                {"id": "fake-codex-wild", "label": "fake-codex-wild",
                 "efforts": ["low", "zz_top"], "fast": true, "default": true},
                {"id": "fake-codex-keyed", "label": "fake-codex-keyed",
                 "efforts": ["medium"], "fast": false, "default": false},
                {"id": "fake-codex-plain", "label": "Plain",
                 "efforts": [], "fast": false, "default": false},
            ]})
        )
    );
    env.finish(&[secret.as_str()]).await;
}
