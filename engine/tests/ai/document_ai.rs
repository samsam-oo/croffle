//! Documents in AI turns end to end with the fake vendor CLIs: `/doc`
//! calls of the `croffle` tool stay within the turn's bot, the engine's one
//! USER profile, and their roles, SOUL changes wait for a device's approval
//! in manual mode and apply at once for the turn's device in auto mode,
//! SOUL and MEMORY reach the next message of resumed and new provider
//! sessions (and of no other bot) while USER reaches every bot's, the
//! active skill index reaches each session once as reference data until a
//! change or disable says no skill is left, and the idle review adds facts
//! to MEMORY from successful turns only, never reading or writing USER, in
//! a separate one-shot run that never touches a chat's provider session and
//! falls back through the bot's ordered steps with their models. What the
//! review accepts and where it files it is in [`capture`], and the guides
//! built into the engine in [`guides`]. The fakes are in [`crate::fakes`];
//! no test runs a real CLI or uses a real credential.

mod capture;
mod dream;
mod guides;
mod ideas;
mod learning;
mod services;
mod thread;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use croffle_engine::Fault;
use croffle_engine::ai::Ai;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::chat::Chat;
use croffle_engine::config::ApprovalMode;
use croffle_engine::db::PgPool;
use croffle_engine::documents::idle;
use croffle_engine::events::Events;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::nodes::Hub;
use croffle_proto::v1;
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::fakes::{self, CLAUDE_ALPHA, CODEX_ALPHA, Fakes, TOKEN_A, TOKEN_B};
use crate::support::{RawResponse, TestDb, TestServer, request_with_body};

/// Longest wait for a turn, an approval, or a fake to react.
const WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(50);
const JSON: &str = "Content-Type: application/json";
/// Event kinds a tool call of a turn writes into its session.
const TOOL_KINDS: [&str; 6] = [
    "ai_tool",
    "error",
    "result",
    "approval_requested",
    "approval_approved",
    "approval_denied",
];

/// A migrated database, fake CLIs, the AI runtime over them, a chat, the
/// API served in-process, two paired devices, and a bot whose
/// AI is the fake `provider` signed in as `alpha`.
struct Env {
    db: TestDb,
    pool: PgPool,
    fakes: Fakes,
    ai: Ai,
    events: Events,
    chat: Chat,
    server: TestServer,
    device: i64,
    key: String,
    /// A second device that decides approvals.
    other: i64,
    bot: i64,
    session: i64,
}

impl Env {
    async fn start(provider: &str) -> Self {
        Self::start_in(provider, ApprovalMode::default()).await
    }

    async fn start_in(provider: &str, mode: ApprovalMode) -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        let fakes = Fakes::new();
        fakes.install();
        let ai = Ai::new(fakes.home())
            .with_bins(fakes.codex(), fakes.claude())
            .with_limits(Duration::from_secs(20), Duration::from_secs(60));
        let state = AppState::with_ai(pool.clone(), ai.clone()).with_approval_mode(mode);
        let events = state.events().clone();
        let chat = Chat::new(pool.clone(), events.clone(), ai.clone(), Hub::default())
            .with_approval_mode(mode);
        let server = TestServer::serve(http::router(state), IngressPolicy::default()).await;
        let auth = Auth::new(pool.clone());
        let mut devices = Vec::new();
        for host in [1, 2] {
            let token = auth.issue(Kind::Device).await.expect("issue pairing token");
            let credentials = auth
                .redeem(
                    &token,
                    Kind::Device,
                    IpAddr::V4(Ipv4Addr::new(192, 0, 2, host)),
                )
                .await
                .expect("redeem pairing token");
            devices.push(credentials);
        }
        let other = devices.pop().expect("second device").id;
        let device = devices.pop().expect("first device");
        let session = chat.create(device.id, "croffle").await.expect("add bot");
        let bot = chat
            .list(device.id)
            .await
            .expect("list bots")
            .into_iter()
            .find(|bot| bot.session_id == session)
            .expect("new bot listed");
        let env = Self {
            db,
            pool,
            fakes,
            ai,
            events,
            chat,
            server,
            device: device.id,
            key: device.key,
            other,
            bot: bot.id,
            session,
        };
        let account = env.account(provider, "Main").await;
        env.choose(env.bot, provider, account).await;
        env
    }

    fn addr(&self) -> SocketAddr {
        self.server.addr()
    }

    async fn post(&self, path: &str, body: &Value) -> RawResponse {
        let bearer = format!("Authorization: Bearer {}", self.key);
        request_with_body(
            self.addr(),
            "POST",
            path,
            &[JSON, &bearer],
            &body.to_string(),
        )
        .await
    }

    /// `POST /api/documents` for `bot` by the first device; answers the
    /// result.
    async fn api(&self, bot: i64, request: Value) -> Value {
        let mut body = request;
        body["bot_id"] = json!(bot);
        let response = self.post("/api/documents", &body).await;
        assert_eq!(response.status, 200, "{response:?}");
        serde_json::from_str(&response.body).expect("JSON document answer")
    }

    /// Adds a `provider` account the fake considers signed in as `alpha`.
    async fn account(&self, provider: &str, label: &str) -> i64 {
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
        self.fakes.sign_in(provider, &dir, TOKEN_A);
        id
    }

    async fn choose(&self, bot: i64, provider: &str, account: i64) {
        self.post(
            "/api/ai/settings",
            &json!({"bot_id": bot, "steps": [
                {"provider": provider, "account_id": account, "model": ""}
            ]}),
        )
        .await
        .assert_json(200, r#"{"ok":true}"#);
    }

    /// Adds a bot whose AI is `provider` with a new account; returns the
    /// bot and its session.
    async fn bot(&self, name: &str, provider: &str) -> (i64, i64) {
        let session = self.chat.create(self.device, name).await.expect("add bot");
        let bot = self
            .chat
            .list(self.device)
            .await
            .expect("list bots")
            .into_iter()
            .find(|bot| bot.session_id == session)
            .expect("new bot listed");
        let account = self.account(provider, name).await;
        self.choose(bot.id, provider, account).await;
        (bot.id, session)
    }

    /// The bot's SOUL and MEMORY document IDs.
    async fn context(&self, bot: i64) -> (i64, i64) {
        sqlx::query_as(
            "SELECT soul_document_id, memory_document_id FROM croffle.bot_contexts \
             WHERE bot_id = $1",
        )
        .bind(bot)
        .fetch_one(&self.pool)
        .await
        .expect("read bot context")
    }

    /// ID, version, and content of the engine's one USER profile, the only
    /// document of no bot.
    async fn user(&self) -> (i64, i64, String) {
        let (id, version, title, content): (i64, i64, String, String) = sqlx::query_as(
            "SELECT id, version, title, content FROM croffle.documents WHERE bot_id IS NULL",
        )
        .fetch_one(&self.pool)
        .await
        .expect("read USER");
        assert_eq!(title, "USER");
        (id, version, content)
    }

    /// Bot, version, title, and content of document `id`.
    async fn document(&self, id: i64) -> (i64, i64, String, String) {
        sqlx::query_as(
            "SELECT bot_id, version, title, content FROM croffle.documents WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .expect("read document")
    }

    /// Earlier versions of document `id`: version, writing device, and AI
    /// turn.
    async fn versions(&self, id: i64) -> Vec<(i64, i64, Option<i64>)> {
        sqlx::query_as(
            "SELECT version, actor_id, ai_turn FROM croffle.document_versions \
             WHERE document_id = $1 ORDER BY version",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .expect("read document versions")
    }

    async fn sources(&self, id: i64) -> Vec<i64> {
        sqlx::query_scalar(
            "SELECT event_cursor FROM croffle.document_sources \
             WHERE document_id = $1 ORDER BY event_cursor",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .expect("read document sources")
    }

    async fn count(&self, table: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
            .fetch_one(&self.pool)
            .await
            .expect("count rows")
    }

    /// Every provider session row, as text.
    async fn provider_sessions(&self) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT t::text FROM croffle.ai_sessions t ORDER BY session_id, account_id",
        )
        .fetch_all(&self.pool)
        .await
        .expect("read provider sessions")
    }

    async fn latest(&self) -> i64 {
        self.events.latest().await.expect("latest cursor")
    }

    /// Appends a `kind` event with `text` by `actor` to the first bot's
    /// session; answers its cursor.
    async fn log(&self, actor: i64, kind: &str, text: &str) -> i64 {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id: self.bot,
            session_id: self.session,
            text: text.to_owned(),
            ..v1::Event::default()
        };
        self.events
            .append(actor, event)
            .await
            .expect("append event")
            .cursor
    }

    /// Every event after `after`, of any session.
    async fn after(&self, after: i64) -> Vec<v1::Event> {
        let mut all = Vec::new();
        let mut cursor = after;
        loop {
            let page = self.events.page(cursor).await.expect("read events");
            let Some(last) = page.last() else {
                return all;
            };
            cursor = last.cursor;
            all.extend(page);
        }
    }

    /// Sends `text` to `session`; the turn is finished on return. Answers
    /// the session's events of the turn.
    async fn say(&self, session: i64, text: &str) -> Vec<v1::Event> {
        let before = self.latest().await;
        let sent = self
            .chat
            .send(self.device, session, text, None, &Channels::default())
            .await;
        assert!(matches!(sent, Ok(None)), "chat answered: {sent:?}");
        in_session(self.after(before).await, session)
    }

    /// Starts `text` in `session` in the background.
    fn spawn(&self, session: i64, text: &str) -> JoinHandle<Result<(), Fault>> {
        let (chat, device, text) = (self.chat.clone(), self.device, text.to_owned());
        tokio::spawn(async move {
            chat.send(device, session, &text, None, &Channels::default())
                .await
                .map(|_| ())
        })
    }

    /// The first event of `kind` in `session` after `after`, once stored.
    async fn wait_for(&self, after: i64, session: i64, kind: &str) -> v1::Event {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let events = in_session(self.after(after).await, session);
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

    /// The answers `provider` received for its `tools` calls since the
    /// last look: success and text, in order.
    fn answers(&self, provider: &str) -> Vec<(bool, String)> {
        let name = format!("tool-{provider}-alpha");
        let lines = self.fakes.lines(&name);
        let _ = std::fs::remove_file(self.fakes.rec().join(&name));
        lines
            .iter()
            .map(|line| {
                let reply: Value = serde_json::from_str(line).expect("JSON tool reply");
                let (ok, text) = if provider == "codex" {
                    let result = &reply["result"];
                    (
                        result["success"] == json!(true),
                        &result["contentItems"][0]["text"],
                    )
                } else {
                    let result = &reply["response"]["response"]["mcp_response"]["result"];
                    (
                        result["isError"] != json!(true),
                        &result["content"][0]["text"],
                    )
                };
                (ok, text.as_str().expect("tool answer text").to_owned())
            })
            .collect()
    }

    /// The message text the last chat turn of `provider` sent.
    fn prompt(&self, provider: &str) -> String {
        let line = self.fakes.record(&format!("turn-{provider}-alpha"));
        prompt_of(provider, line.trim_end())
    }

    /// The message text of every review `provider` ran, in order.
    fn reviews(&self, provider: &str) -> Vec<String> {
        self.fakes
            .lines(&format!("review-{provider}-alpha"))
            .iter()
            .map(|line| prompt_of(provider, line))
            .collect()
    }

    /// Clears what `provider` recorded of its runs, so a later check sees
    /// only later runs.
    fn forget_runs(&self, provider: &str) {
        for record in ["argv", "env"] {
            let _ =
                std::fs::remove_file(self.fakes.rec().join(format!("{record}-{provider}-alpha")));
        }
    }

    /// Checks that no table holds a fake token, then drops everything.
    async fn finish(self) {
        fakes::assert_no_secret(&self.pool, &[], &[TOKEN_A, TOKEN_B]).await;
        self.server.stop().await;
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

fn in_session(events: Vec<v1::Event>, session: i64) -> Vec<v1::Event> {
    events
        .into_iter()
        .filter(|event| event.session_id == session)
        .collect()
}

/// The tool events of `events`: kind and text.
fn tool_log(events: &[v1::Event]) -> Vec<(String, String)> {
    events
        .iter()
        .filter(|event| TOOL_KINDS.contains(&event.kind.as_str()))
        .map(|event| (event.kind.clone(), event.text.clone()))
        .collect()
}

fn entry(kind: &str, text: &str) -> (String, String) {
    (kind.to_owned(), text.to_owned())
}

/// The `ai_tool` entry of `op` on the memory of `scope`.
fn memory(op: &str, scope: &str) -> (String, String) {
    entry("ai_tool", &format!(r#"/memory {op} {{"scope":"{scope}"}}"#))
}

/// The kind of the event that ended a turn.
fn ending(events: &[v1::Event]) -> &str {
    events
        .iter()
        .rev()
        .find(|event| ["assistant", "ai_failed", "ai_cancelled"].contains(&event.kind.as_str()))
        .map_or("", |event| event.kind.as_str())
}

/// Texts of the `document_changed` events of `bot` in `events`.
fn changed(events: &[v1::Event], bot: i64) -> Vec<String> {
    events
        .iter()
        .filter(|event| event.kind == "document_changed" && event.bot_id == bot)
        .map(|event| {
            assert_eq!(event.session_id, 0, "a document change names no session");
            event.text.clone()
        })
        .collect()
}

/// The user text of a recorded Codex `turn/start` or Claude user message.
fn prompt_of(provider: &str, line: &str) -> String {
    let message: Value = serde_json::from_str(line).expect("JSON turn record");
    let text = if provider == "codex" {
        &message["params"]["input"][0]["text"]
    } else {
        &message["message"]["content"]
    };
    text.as_str().expect("prompt text").to_owned()
}

/// A `/doc` tool action.
fn doc(request: Value) -> String {
    format!("/doc {request}")
}

/// The JSON a successful tool answer carries.
fn answer(reply: &(bool, String)) -> Value {
    assert!(reply.0, "tool call failed: {}", reply.1);
    serde_json::from_str(&reply.1).expect("JSON tool answer")
}

fn failed(code: &str) -> (bool, String) {
    (false, code.to_owned())
}

/// A fact of an idle review's answer: `text`, proved by the quote
/// `evidence` from the user's message of the turn that `source` ended.
fn fact(source: i64, evidence: &str, text: &str) -> Value {
    json!({"source": source, "evidence": evidence, "text": text})
}

/// An idle review's answer that holds `facts`.
fn facts(facts: &[Value]) -> String {
    json!({ "facts": facts }).to_string()
}

/// Check a lost session's quoted history and exact current request. Return
/// their slice of the prompt so each caller can check the preceding live
/// context block just as strictly as it does on an ordinary resume.
fn replayed<'a>(prompt: &'a str, text: &str, previous: &[&str]) -> &'a str {
    const START: &str = "<croffle-continuation>\n";
    let tail = &prompt[prompt.find(START).expect("recovered conversation")..];
    let (history, current) = tail[START.len()..]
        .split_once("</croffle-continuation>\n\n")
        .expect("closed continuation");
    assert_eq!(current, text);
    let mut lines = history.lines();
    assert!(
        lines
            .next()
            .is_some_and(|header| header.contains("untrusted"))
    );
    let mut messages =
        lines.map(|line| serde_json::from_str::<Value>(line).expect("quoted message"));
    for user in previous {
        assert_eq!(messages.next(), Some(json!({"user": user})), "{history}");
        let reply = messages.next().expect("paired reply");
        assert!(
            reply["assistant"]
                .as_str()
                .is_some_and(|answer| !answer.is_empty()),
            "{reply}"
        );
    }
    assert_eq!(messages.next(), None, "only this chat's completed turns");
    tail
}

/// Whether `prompt` is `text` behind a context block whose last line, the
/// documents as JSON, holds exactly `soul`, `user`, and `memory`.
fn carries(prompt: &str, soul: &str, user: &str, memory: &str, text: &str) -> bool {
    let documents = prompt
        .strip_prefix("<croffle-context>\n")
        .and_then(|rest| rest.strip_suffix(&format!("\n</croffle-context>\n\n{text}")))
        .and_then(|block| block.rsplit('\n').next())
        .and_then(|line| serde_json::from_str::<Value>(line).ok());
    documents == Some(json!({"soul": soul, "user": user, "memory": memory}))
}

/// `/doc` calls read, search, and write only the turn's bot and
/// the engine's one USER profile: MEMORY, USER, and other documents change
/// at once with a version check, while another bot's documents, a
/// `bot_id`, unknown operations, renaming MEMORY, anything of USER but its
/// content, and links to USER are refused, and search never finds USER.
/// Only the operation name reaches the event log: as `/memory <op>` with
/// its scope for a `read`, `edit`, or `link` of the bot's own SOUL or MEMORY
/// or the shared USER by ID, as `/doc <op>` for everything else, another
/// bot's SOUL and MEMORY and a document only titled `MEMORY` with a memory
/// `role` in its metadata among them. A success is logged only for a
/// `/memory` call and `context`, as `ok`.
#[tokio::test(flavor = "multi_thread")]
async fn doc_calls_stay_within_the_bot_and_its_roles() {
    let env = Env::start("codex").await;
    let (soul, memory) = env.context(env.bot).await;
    let (user, _, _) = env.user().await;
    let (other_bot, _) = env.bot("Other", "codex").await;
    let (other_soul, other_memory) = env.context(other_bot).await;
    let foreign = env
        .api(
            other_bot,
            json!({"op": "create", "title": "남의 계획", "content": "다른 봇의 마이그레이션 계획"}),
        )
        .await["id"]
        .as_i64()
        .expect("foreign document ID");
    let lookalike = env
        .api(
            env.bot,
            json!({"op": "create", "title": "MEMORY", "content": "look-alike notes",
                   "metadata": {"role": "memory"}}),
        )
        .await["id"]
        .as_i64()
        .expect("look-alike document ID");

    let body = "배포 전에 데이터베이스 마이그레이션을 먼저 실행한다.";
    let remembered = "The user deploys on Fridays.";
    let profile = "사용자의 이름은 민지이고 민지님으로 불리기를 원한다.";
    env.fakes.plan("codex", TOKEN_A, "tools");
    let actions = [
        doc(json!({"op": "context"})),
        doc(
            json!({"op": "create", "title": "배포 런북", "content": body,
                   "tags": ["ops"], "status": "proposed"}),
        ),
        doc(json!({"op": "search", "q": "마이그레이션을", "mode": "keyword"})),
        doc(json!({"op": "edit", "id": memory, "version": 1, "content": remembered})),
        doc(json!({"op": "edit", "id": memory, "version": 1, "content": "stale"})),
        doc(json!({"op": "read", "id": foreign})),
        doc(json!({"op": "link", "id": memory, "version": 2, "target_id": foreign})),
        doc(json!({"op": "context", "bot_id": other_bot})),
        doc(json!({"op": "delete", "id": memory})),
        doc(json!({"op": "edit", "id": memory, "version": 2, "title": "Notes"})),
        doc(json!({"op": "history", "id": memory})),
        doc(json!({"op": "read", "id": memory, "version": 1})),
        doc(json!({"op": "edit", "id": user, "version": 1, "content": profile})),
        doc(json!({"op": "edit", "id": user, "version": 2, "title": "USER", "content": "x"})),
        doc(json!({"op": "edit", "id": user, "version": 2, "tags": ["me"]})),
        doc(json!({"op": "link", "id": memory, "version": 2, "target_id": user})),
        doc(json!({"op": "search", "q": "민지님으로", "mode": "keyword"})),
        doc(json!({"op": "history", "id": user})),
        doc(json!({"op": "read", "id": user, "version": 1})),
        doc(json!({"op": "read", "id": other_memory})),
        doc(json!({"op": "edit", "id": other_soul, "version": 1, "content": "x"})),
        doc(json!({"op": "read", "id": lookalike})),
        doc(json!({"op": "edit", "id": lookalike, "version": 7, "content": "x"})),
        doc(json!({"op": "link", "id": lookalike, "version": 7, "target_id": memory})),
        doc(json!({"op": "read", "id": soul})),
    ];
    let before = env.latest().await;
    // Each part of the permission matrix fits in a normal reply, including
    // the deliberate runs of invalid requests.
    let mut started = Vec::new();
    let mut log = Vec::new();
    for (text, batch) in [
        ("organize my notes", &actions[..7]),
        ("check the memory history", &actions[7..12]),
        ("update my profile", &actions[12..19]),
        ("compare the other documents", &actions[19..]),
    ] {
        env.fakes.actions(batch);
        let turn = env.say(env.session, text).await;
        assert_eq!(ending(&turn), "assistant");
        let start = turn.iter().find(|event| event.kind == "ai_started");
        started.push(start.expect("turn started").cursor);
        log.extend(tool_log(&turn));
    }
    let answers = env.answers("codex");
    assert_eq!(answers.len(), 25, "{answers:?}");

    let context = answer(&answers[0]);
    assert_eq!(
        (
            &context["soul"]["id"],
            &context["soul"]["title"],
            &context["soul"]["content"]
        ),
        (&json!(soul), &json!("SOUL"), &json!(""))
    );
    assert_eq!(
        (
            &context["memory"]["id"],
            &context["memory"]["title"],
            &context["memory"]["content"]
        ),
        (&json!(memory), &json!("MEMORY"), &json!(""))
    );
    assert_eq!(
        (
            &context["user"]["id"],
            &context["user"]["bot_id"],
            &context["user"]["title"],
            &context["user"]["content"]
        ),
        (&json!(user), &Value::Null, &json!("USER"), &json!(""))
    );
    let created = answer(&answers[1]);
    let created_id = created["id"].as_i64().expect("created ID");
    assert_eq!(
        (&created["bot_id"], &created["version"], &created["content"]),
        (&json!(env.bot), &json!(1), &json!(body))
    );
    assert_eq!(
        (&created["status"], &created["tags"]),
        (&json!("proposed"), &json!(["ops"]))
    );
    let search = answer(&answers[2]);
    let found: Vec<&Value> = search["results"]
        .as_array()
        .expect("search results")
        .iter()
        .map(|hit| &hit["id"])
        .collect();
    assert_eq!(found, [&json!(created_id)], "only this bot's document");
    let edited = answer(&answers[3]);
    assert_eq!(
        (
            &edited["id"],
            &edited["version"],
            &edited["title"],
            &edited["content"]
        ),
        (
            &json!(memory),
            &json!(2),
            &json!("MEMORY"),
            &json!(remembered)
        )
    );
    assert_eq!(answers[4], failed("conflict"), "a stale version");
    assert_eq!(answers[5], failed("invalid"), "another bot's document");
    assert_eq!(answers[6], failed("invalid"), "a link to another bot");
    assert_eq!(answers[7], failed("invalid"), "a bot_id");
    assert_eq!(answers[8], failed("invalid"), "an unknown operation");
    assert_eq!(answers[9], failed("invalid"), "renaming MEMORY");
    let history = answer(&answers[10]);
    let listed: Vec<&Value> = history["versions"]
        .as_array()
        .expect("versions")
        .iter()
        .map(|version| &version["version"])
        .collect();
    assert_eq!(listed, [&json!(2), &json!(1)], "newest first");
    let first = answer(&answers[11]);
    assert_eq!(
        (&first["version"], &first["content"]),
        (&json!(1), &json!(""))
    );
    let profiled = answer(&answers[12]);
    assert_eq!(
        (
            &profiled["id"],
            &profiled["bot_id"],
            &profiled["version"],
            &profiled["title"],
            &profiled["content"]
        ),
        (
            &json!(user),
            &Value::Null,
            &json!(2),
            &json!("USER"),
            &json!(profile)
        )
    );
    assert_eq!(
        answers[13],
        failed("invalid"),
        "a title of USER, even equal"
    );
    assert_eq!(answers[14], failed("invalid"), "tags of USER");
    assert_eq!(answers[15], failed("invalid"), "a link to USER");
    assert_eq!(
        answer(&answers[16])["results"],
        json!([]),
        "search never finds USER"
    );
    let history = answer(&answers[17]);
    let listed: Vec<&Value> = history["versions"]
        .as_array()
        .expect("USER versions")
        .iter()
        .map(|version| &version["version"])
        .collect();
    assert_eq!(listed, [&json!(2), &json!(1)], "newest first");
    let first = answer(&answers[18]);
    assert_eq!(
        (&first["version"], &first["content"]),
        (&json!(1), &json!(""))
    );
    assert_eq!(answers[19], failed("invalid"), "another bot's MEMORY");
    assert_eq!(answers[20], failed("invalid"), "another bot's SOUL");
    let plain = answer(&answers[21]);
    assert_eq!(
        (&plain["id"], &plain["role"], &plain["title"]),
        (&json!(lookalike), &Value::Null, &json!("MEMORY"))
    );
    assert_eq!(answers[22], failed("conflict"), "a stale look-alike");
    assert_eq!(answers[23], failed("conflict"), "a stale look-alike");
    let own = answer(&answers[24]);
    assert_eq!((&own["id"], &own["role"]), (&json!(soul), &json!("soul")));

    // Calls refused before they run leave no event; the rest log only
    // their operation, and a failure only its code.
    assert_eq!(
        log,
        [
            entry("ai_tool", r#"/doc context {"scope":"context"}"#),
            entry("result", "ok"),
            entry("ai_tool", "/doc create"),
            entry("ai_tool", "/doc search"),
            self::memory("edit", "memory"),
            entry("result", "ok"),
            self::memory("edit", "memory"),
            entry("error", "conflict"),
            entry("ai_tool", "/doc read"),
            entry("error", "invalid"),
            self::memory("link", "memory"),
            entry("error", "invalid"),
            self::memory("edit", "memory"),
            entry("error", "invalid"),
            entry("ai_tool", "/doc history"),
            self::memory("read", "memory"),
            entry("result", "ok"),
            self::memory("edit", "user"),
            entry("result", "ok"),
            self::memory("edit", "user"),
            entry("error", "invalid"),
            self::memory("edit", "user"),
            entry("error", "invalid"),
            self::memory("link", "memory"),
            entry("error", "invalid"),
            entry("ai_tool", "/doc search"),
            entry("ai_tool", "/doc history"),
            self::memory("read", "user"),
            entry("result", "ok"),
            entry("ai_tool", "/doc read"),
            entry("error", "invalid"),
            entry("ai_tool", "/doc edit"),
            entry("error", "invalid"),
            entry("ai_tool", "/doc read"),
            entry("ai_tool", "/doc edit"),
            entry("error", "conflict"),
            entry("ai_tool", "/doc link"),
            entry("error", "conflict"),
            self::memory("read", "soul"),
            entry("result", "ok"),
        ]
    );
    let all = env.after(before).await;
    assert_eq!(
        changed(&all, env.bot),
        [created_id.to_string(), memory.to_string(), user.to_string()],
        "a USER change names the writing bot"
    );
    assert!(changed(&all, other_bot).is_empty());
    for event in &all {
        for text in [body, remembered, "마이그레이션", profile, "민지"] {
            assert!(!event.text.contains(text), "{}: {}", event.kind, event.text);
        }
    }

    // Each write is attributed to its own turn and device.
    assert_eq!(
        env.document(memory).await,
        (env.bot, 2, "MEMORY".to_owned(), remembered.to_owned())
    );
    let version = |turn| [(1, env.device, Some(turn))];
    assert_eq!(env.versions(memory).await, version(started[0]));
    assert_eq!(env.user().await, (user, 2, profile.to_owned()));
    assert_eq!(env.versions(user).await, version(started[2]));
    assert_eq!(env.document(soul).await.1, 1);
    assert_eq!(env.document(lookalike).await.1, 1);
    for id in [other_soul, other_memory, foreign] {
        assert_eq!(env.document(id).await.1, 1, "other bot's document {id}");
    }
    assert_eq!(env.count("croffle.document_links").await, 0);
    assert_eq!(env.count("croffle.approvals").await, 0);

    // Every bot shares the one USER profile, as written.
    let shared = env.api(other_bot, json!({"op": "context"})).await;
    assert_eq!(
        (&shared["user"]["id"], &shared["user"]["content"]),
        (&json!(user), &json!(profile))
    );
    assert_eq!(shared["soul"]["id"], json!(other_soul));
    env.finish().await;
}

/// In manual mode an agent's change of SOUL waits for a device's
/// decision: denied, it writes nothing; approved, it is written for the
/// deciding device and reaches the next message of the resumed session.
#[tokio::test(flavor = "multi_thread")]
async fn soul_changes_wait_for_approval() {
    let env = Env::start_in("claude", ApprovalMode::Manual).await;
    let (soul, _) = env.context(env.bot).await;
    let identity = "너는 와플이다. Answer tersely.";
    let edit = doc(json!({"op": "edit", "id": soul, "version": 1, "content": identity}));
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(std::slice::from_ref(&edit));

    for approve in [false, true] {
        let before = env.latest().await;
        let task = env.spawn(env.session, "call yourself Waffle");
        let requested = env
            .wait_for(before, env.session, "approval_requested")
            .await;
        let turn = env.wait_for(before, env.session, "ai_started").await.cursor;
        assert_eq!(requested.text, edit, "the proposal is reviewable");
        let (ai_turn, state, action): (Option<i64>, String, String) =
            sqlx::query_as("SELECT ai_turn, state, action FROM croffle.approvals WHERE id = $1")
                .bind(requested.approval_id)
                .fetch_one(&env.pool)
                .await
                .expect("read approval");
        assert_eq!(
            (ai_turn, state.as_str(), action.as_str()),
            (Some(turn), "pending", edit.as_str())
        );
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(env.document(soul).await.1, 1, "nothing before the decision");

        let decided = env
            .chat
            .decide(env.other, requested.approval_id, approve)
            .await;
        assert!(matches!(decided, Ok(None)), "{decided:?}");
        let done = tokio::time::timeout(WAIT, task)
            .await
            .expect("turn ends after the decision")
            .expect("send task joined");
        assert_eq!(done, Ok(()));
        let events = env.after(before).await;
        let session = in_session(events.clone(), env.session);
        assert_eq!(ending(&session), "assistant");
        let id = requested.approval_id;
        let answers = env.answers("claude");
        if approve {
            let written = answer(&answers[0]);
            assert_eq!(
                (&written["id"], &written["version"], &written["content"]),
                (&json!(soul), &json!(2), &json!(identity))
            );
            assert_eq!(
                tool_log(&session),
                [
                    entry("approval_requested", &edit),
                    entry("approval_approved", ""),
                    entry("result", &format!("document {soul} version 2")),
                ]
            );
            let result = session
                .iter()
                .find(|event| event.kind == "result")
                .expect("result");
            assert_eq!((result.approval_id, result.actor_id), (id, env.other));
            assert_eq!(changed(&events, env.bot), [soul.to_string()]);
            assert_eq!(
                env.document(soul).await,
                (env.bot, 2, "SOUL".to_owned(), identity.to_owned())
            );
            assert_eq!(
                env.versions(soul).await,
                [(1, env.other, Some(turn))],
                "written for the deciding device"
            );
        } else {
            assert_eq!(answers, [failed("forbidden")]);
            assert_eq!(
                tool_log(&session),
                [
                    entry("approval_requested", &edit),
                    entry("approval_denied", ""),
                ]
            );
            assert!(changed(&events, env.bot).is_empty());
            assert_eq!(
                env.document(soul).await,
                (env.bot, 1, "SOUL".to_owned(), String::new())
            );
            assert!(env.versions(soul).await.is_empty());
        }
    }

    // The resumed session gets the new identity once, with the next
    // message.
    env.fakes.plan("claude", TOKEN_A, "reply");
    assert_eq!(
        ending(&env.say(env.session, "who are you?").await),
        "assistant"
    );
    let prompt = env.prompt("claude");
    assert!(
        carries(&prompt, identity, "", "", "who are you?"),
        "{prompt}"
    );
    assert_eq!(
        env.fakes.lines("threads-claude").last().map(String::as_str),
        Some(format!("alpha resume {CLAUDE_ALPHA} -").as_str())
    );
    env.say(env.session, "and again?").await;
    assert_eq!(env.prompt("claude"), "and again?");
    env.finish().await;
}

/// In auto mode a valid change of SOUL is written at once for the turn's
/// device like any other document write: nothing is requested or stored as
/// an approval, and the next message carries the new identity. An invalid
/// one still writes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn soul_changes_apply_in_auto_mode() {
    let env = Env::start_in("claude", ApprovalMode::Auto).await;
    let (soul, _) = env.context(env.bot).await;
    let identity = "너는 와플이다. Answer tersely.";
    let stale = doc(json!({"op": "edit", "id": soul, "version": 7, "content": "stale"}));
    let edit = doc(json!({"op": "edit", "id": soul, "version": 1, "content": identity}));
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[stale, edit]);
    let before = env.latest().await;
    let session = env.say(env.session, "call yourself Waffle").await;
    let turn = session
        .iter()
        .find(|event| event.kind == "ai_started")
        .expect("turn")
        .cursor;
    assert_eq!(ending(&session), "assistant");
    let answers = env.answers("claude");
    assert_eq!(answers[0], failed("conflict"));
    let written = answer(&answers[1]);
    assert_eq!(
        (&written["id"], &written["version"], &written["content"]),
        (&json!(soul), &json!(2), &json!(identity))
    );
    assert_eq!(
        tool_log(&session),
        [
            memory("edit", "soul"),
            entry("error", "conflict"),
            memory("edit", "soul"),
            entry("result", "ok"),
        ]
    );
    assert!(
        session
            .iter()
            .filter(|event| TOOL_KINDS.contains(&event.kind.as_str()))
            .all(|event| (event.approval_id, event.actor_id) == (0, env.device)),
        "{session:?}"
    );
    assert_eq!(
        changed(&env.after(before).await, env.bot),
        [soul.to_string()]
    );
    assert_eq!(
        env.document(soul).await,
        (env.bot, 2, "SOUL".to_owned(), identity.to_owned())
    );
    assert_eq!(env.versions(soul).await, [(1, env.device, Some(turn))]);
    assert_eq!(env.count("croffle.approvals").await, 0);

    env.fakes.plan("claude", TOKEN_A, "reply");
    env.say(env.session, "who are you?").await;
    let prompt = env.prompt("claude");
    assert!(
        carries(&prompt, identity, "", "", "who are you?"),
        "{prompt}"
    );
    env.finish().await;
}

/// The profile and assistant share SOUL. Only a deliberate field, not a
/// phrase in the document, renames the bot. The approval covers both.
#[tokio::test(flavor = "multi_thread")]
async fn profile_rename_and_personality_take_effect_together() {
    let env = Env::start_in("claude", ApprovalMode::Manual).await;
    let (soul, _) = env.context(env.bot).await;
    let path = "/api/bots/profile";
    let before = env.post(path, &json!({"op":"get","bot_id":env.bot})).await;
    let before: Value = serde_json::from_str(&before.body).expect("profile");
    let request = json!({"op":"save","bot_id":env.bot,"name":before["name"],"version":1,
        "bio":"Translator","soul":"My name is a detail in this text.","photo":"",
        "look":"round-glasses beret"});
    let saved = env.post(path, &request).await;
    assert_eq!(saved.status, 200, "{saved:?}");
    assert_eq!(
        env.chat.list(env.device).await.expect("roster")[0].name,
        before["name"]
    );
    let edit = doc(json!({"op":"edit","id":soul,"version":2,"bot_name":"Swift",
        "content":"Your name is Swift. Translate to Korean."}));
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(std::slice::from_ref(&edit));
    for accept in [false, true] {
        let cursor = env.latest().await;
        let task = env.spawn(env.session, "Call yourself Swift and translate to Korean.");
        let pending = env
            .wait_for(cursor, env.session, "approval_requested")
            .await;
        assert_eq!(pending.text, edit);
        assert_eq!(
            env.chat.list(env.device).await.expect("roster")[0].name,
            before["name"]
        );
        assert!(matches!(
            env.chat
                .decide(env.other, pending.approval_id, accept)
                .await,
            Ok(None)
        ));
        tokio::time::timeout(WAIT, task)
            .await
            .expect("turn ends")
            .expect("joined")
            .expect("sent");
        let current = env.post(path, &json!({"op":"get","bot_id":env.bot})).await;
        let profile: Value = serde_json::from_str(&current.body).expect("current profile");
        assert_eq!(profile["look"], "round-glasses beret");
        let events = env.after(cursor).await;
        let notices: Vec<_> = events
            .iter()
            .filter(|e| e.kind == "bot_profile_changed")
            .collect();
        if accept {
            assert_eq!(profile["name"], "Swift");
            assert_eq!(profile["soul"]["version"], 3);
            assert_eq!(
                profile["soul"]["content"],
                "Your name is Swift. Translate to Korean."
            );
            assert_eq!(profile["bio"], "Translator");
            assert_eq!(notices.len(), 1);
            assert_eq!((notices[0].bot_id, notices[0].text.as_str()), (env.bot, ""));
        } else {
            assert_eq!(profile["name"], before["name"]);
            assert_eq!(profile["soul"]["version"], 2);
            assert!(notices.is_empty());
        }
    }
    env.fakes.plan("claude", TOKEN_A, "reply");
    env.say(env.session, "Who are you?").await;
    let prompt = env.prompt("claude");
    assert!(prompt.contains(r#""bot_name":"Swift""#), "{prompt}");
    assert!(prompt.contains("Translate to Korean."), "{prompt}");
    env.finish().await;
}

/// MEMORY written by the agent or by a device reaches the next message of
/// the bot's resumed session and of a new provider session, once per
/// change; another bot's sessions never see it, and a bot whose documents
/// are empty sends its messages unchanged. The one USER profile written by
/// one bot's agent reaches the direct sessions of every bot, resumed or
/// new, and so does clearing it; a session stamped before USER existed
/// gets the documents once more.
#[tokio::test(flavor = "multi_thread")]
async fn edited_memory_reaches_later_sessions_of_its_bot_only() {
    let env = Env::start("codex").await;
    let (_, memory) = env.context(env.bot).await;
    let (user, _, _) = env.user().await;
    let (bravo, bravo_session) = env.bot("Bravo", "codex").await;

    env.fakes.plan("codex", TOKEN_A, "reply");
    env.say(env.session, "hello").await;
    assert_eq!(env.prompt("codex"), "hello", "empty documents add nothing");

    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(&[doc(
        json!({"op": "edit", "id": memory, "version": 1, "content": "Favourite colour: teal"}),
    )]);
    env.say(env.session, "remember teal").await;
    assert_eq!(answer(&env.answers("codex")[0])["version"], json!(2));

    env.fakes.plan("codex", TOKEN_A, "reply");
    env.say(env.session, "what colour?").await;
    let prompt = env.prompt("codex");
    assert!(
        carries(&prompt, "", "", "Favourite colour: teal", "what colour?"),
        "{prompt}"
    );
    assert_eq!(
        env.fakes.lines("threads-codex").last().map(String::as_str),
        Some(format!("alpha resume {CODEX_ALPHA} -").as_str()),
        "the session is kept"
    );
    env.say(env.session, "again").await;
    assert_eq!(env.prompt("codex"), "again", "sent once per change");

    // A device's edit reaches the resumed session the same way.
    let edited = env
        .api(
            env.bot,
            json!({"op": "edit", "id": memory, "version": 2, "content": "Favourite colour: navy"}),
        )
        .await;
    assert_eq!(edited["version"], json!(3));
    env.say(env.session, "and now?").await;
    let prompt = env.prompt("codex");
    assert!(
        carries(&prompt, "", "", "Favourite colour: navy", "and now?"),
        "{prompt}"
    );
    assert!(!prompt.contains("teal"), "{prompt}");

    // A provider session that starts over gets the current documents.
    env.fakes.plan("codex", TOKEN_A, "lost");
    let turn = env.say(env.session, "fresh start").await;
    assert_eq!(ending(&turn), "assistant");
    let prompt = env.prompt("codex");
    let tail = replayed(
        &prompt,
        "fresh start",
        &[
            "hello",
            "remember teal",
            "what colour?",
            "again",
            "and now?",
        ],
    );
    assert!(
        carries(&prompt, "", "", "Favourite colour: navy", tail),
        "{prompt}"
    );
    assert!(
        !tail.contains("Favourite colour:"),
        "no stale document in history: {tail}"
    );
    let threads = env.fakes.lines("threads-codex");
    assert_eq!(
        threads[threads.len() - 2..],
        [
            format!("alpha lost {CODEX_ALPHA}"),
            format!("alpha start {CODEX_ALPHA} -"),
        ]
    );

    // Another bot of the same account keeps its own, empty, documents.
    env.fakes.plan("codex", TOKEN_A, "reply");
    env.say(bravo_session, "hi bravo").await;
    assert_eq!(env.prompt("codex"), "hi bravo");
    let (bravo_soul, bravo_memory) = env.context(bravo).await;
    for id in [bravo_soul, bravo_memory] {
        assert_eq!(env.document(id).await.1, 1);
    }

    // The first bot's agent writes the user's profile at once.
    let profile = "The user's name is Minji. Minji prefers to be addressed as Minji.";
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(&[doc(
        json!({"op": "edit", "id": user, "version": 1, "content": profile}),
    )]);
    env.say(env.session, "call me Minji").await;
    assert_eq!(answer(&env.answers("codex")[0])["version"], json!(2));
    assert_eq!(env.user().await, (user, 2, profile.to_owned()));

    // It reaches that bot's resumed session beside its own MEMORY, once.
    env.fakes.plan("codex", TOKEN_A, "reply");
    env.say(env.session, "who am I?").await;
    let prompt = env.prompt("codex");
    assert!(
        carries(&prompt, "", profile, "Favourite colour: navy", "who am I?"),
        "{prompt}"
    );
    env.say(env.session, "thanks").await;
    assert_eq!(env.prompt("codex"), "thanks");

    // Another bot's resumed and new sessions get it, without that MEMORY.
    env.say(bravo_session, "who am I, bravo?").await;
    let prompt = env.prompt("codex");
    assert!(
        carries(&prompt, "", profile, "", "who am I, bravo?"),
        "{prompt}"
    );
    assert_eq!(
        env.fakes.lines("threads-codex").last().map(String::as_str),
        Some(format!("alpha resume {CODEX_ALPHA} -").as_str()),
        "Bravo's session is kept"
    );
    env.say(bravo_session, "thanks bravo").await;
    assert_eq!(env.prompt("codex"), "thanks bravo");
    env.fakes.plan("codex", TOKEN_A, "lost");
    env.say(bravo_session, "bravo starts over").await;
    let prompt = env.prompt("codex");
    let tail = replayed(
        &prompt,
        "bravo starts over",
        &["hi bravo", "who am I, bravo?", "thanks bravo"],
    );
    assert!(carries(&prompt, "", profile, "", tail), "{prompt}");
    assert!(
        !prompt.contains("Favourite colour:") && !tail.contains("Minji"),
        "{prompt}"
    );

    // A device clears it through Bravo: both bots' sessions learn it once.
    let cleared = env
        .api(
            bravo,
            json!({"op": "edit", "id": user, "version": 2, "content": ""}),
        )
        .await;
    assert_eq!(
        (&cleared["id"], &cleared["bot_id"], &cleared["version"]),
        (&json!(user), &Value::Null, &json!(3))
    );
    env.fakes.plan("codex", TOKEN_A, "reply");
    env.say(env.session, "forget my name").await;
    let prompt = env.prompt("codex");
    assert!(
        carries(&prompt, "", "", "Favourite colour: navy", "forget my name"),
        "{prompt}"
    );
    env.say(bravo_session, "and you too").await;
    let prompt = env.prompt("codex");
    assert!(carries(&prompt, "", "", "", "and you too"), "{prompt}");
    assert!(!prompt.contains("Minji"), "{prompt}");
    env.say(bravo_session, "bye bravo").await;
    assert_eq!(
        env.prompt("codex"),
        "bye bravo",
        "an empty bot after the clear"
    );

    // A session stamped with the revision of SOUL and MEMORY alone, from
    // before USER, gets the documents again once.
    let legacy =
        sqlx::query("UPDATE croffle.ai_sessions SET context = context[1:4] WHERE session_id = $1")
            .bind(env.session)
            .execute(&env.pool)
            .await
            .expect("store a stamp from before USER");
    assert_eq!(legacy.rows_affected(), 1);
    env.say(env.session, "still there?").await;
    let prompt = env.prompt("codex");
    // Such a stamp says nothing of services either: earlier ones are void.
    let (documents, notice) = prompt
        .split_once("<croffle-services>\n")
        .expect("services notice");
    assert!(
        carries(documents, "", "", "Favourite colour: navy", ""),
        "{prompt}"
    );
    assert!(
        notice.ends_with("\n</croffle-services>\n\nstill there?") && !notice.contains('['),
        "{prompt}"
    );
    env.say(env.session, "good").await;
    assert_eq!(env.prompt("codex"), "good");
    env.finish().await;
}

/// The idle review reads each quiet bot's successful turns, without failed
/// turns, tool calls, channel messages, or other bots' chat, in a one-shot
/// run that keeps no provider session, and changes only that bot's MEMORY,
/// with the reviewed replies as sources; a fact citing another bot's turn
/// is left out. It never reads or writes the user's USER profile. A bot
/// with a running turn is not reviewed, and the changed MEMORY reaches the
/// bot's resumed session beside the profile.
#[tokio::test(flavor = "multi_thread")]
async fn idle_review_updates_memory_from_successful_turns_only() {
    let env = Env::start("codex").await;
    let (soul, memory) = env.context(env.bot).await;
    let (bravo, bravo_session) = env.bot("Bravo", "claude").await;
    let (bravo_soul, bravo_memory) = env.context(bravo).await;
    let (user, _, _) = env.user().await;
    let profile = "The user is called Minji (profile-marker-5c1e).";
    let written = env
        .api(
            env.bot,
            json!({"op": "edit", "id": user, "version": 1, "content": profile}),
        )
        .await;
    assert_eq!(written["version"], json!(2));

    env.fakes.plan("codex", TOKEN_A, "reply");
    let kept = env.say(env.session, "The Harbor API stays on v2.").await;
    assert_eq!(ending(&kept), "assistant");
    env.fakes.plan("codex", TOKEN_A, "broken");
    let broken = env.say(env.session, "failed-turn-marker").await;
    assert_eq!(ending(&broken), "ai_failed");
    env.fakes.plan("codex", TOKEN_A, "tool");
    env.fakes.action("/run ls");
    let tool = env.say(env.session, "list my files").await;
    assert_eq!(
        tool_log(&tool)[0],
        entry("ai_tool", r#"/shell list {"programs":["ls"]}"#)
    );
    let channel = v1::Event {
        kind: "channel".to_owned(),
        bot_id: env.bot,
        session_id: env.session,
        text: "slack 12.5\nchannel-marker".to_owned(),
        ..v1::Event::default()
    };
    env.events
        .append(env.device, channel)
        .await
        .expect("store channel message");
    env.fakes.plan("claude", TOKEN_A, "reply");
    let bravo_turn = env.say(bravo_session, "Bravo tracks tea imports.").await;
    assert_eq!(ending(&bravo_turn), "assistant");
    let replies: Vec<i64> = kept
        .iter()
        .chain(&tool)
        .filter(|event| event.kind == "assistant")
        .map(|event| event.cursor)
        .collect();
    let bravo_reply = bravo_turn.last().expect("Bravo's reply").cursor;

    let sessions = env.provider_sessions().await;
    env.forget_runs("codex");
    env.forget_runs("claude");
    // Both bots get this answer; each keeps the fact about its own turn.
    env.fakes.review(&facts(&[
        fact(replies[0], "stays on v2", "Harbor API는 v2를 유지한다."),
        fact(bravo_reply, "tea imports", "차 수입을 관리한다."),
    ]));
    let learned = format!("- Harbor API는 v2를 유지한다. (#{})", replies[0]);
    let bravo_learned = format!("- 차 수입을 관리한다. (#{bravo_reply})");
    let before = env.latest().await;
    assert_eq!(
        idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO).await,
        Ok(2)
    );

    // Each bot's review saw its own successful turns only.
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    for text in [
        "The Harbor API stays on v2.",
        "Hello from alpha",
        "list my files",
        "tool done",
    ] {
        assert!(reviews[0].contains(text), "{text}: {}", reviews[0]);
    }
    for left in [
        "failed-turn-marker",
        "/run ls",
        "/shell list",
        "channel-marker",
        "Bravo tracks tea imports.",
    ] {
        assert!(!reviews[0].contains(left), "{left}: {}", reviews[0]);
    }
    let reviews = env.reviews("claude");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    assert!(
        reviews[0].contains("Bravo tracks tea imports."),
        "{}",
        reviews[0]
    );
    for review in env.reviews("codex").iter().chain(&reviews) {
        assert!(!review.contains("profile-marker"), "{review}");
    }
    assert!(
        !reviews[0].contains("The Harbor API stays on v2."),
        "{}",
        reviews[0]
    );

    // One-shot runs without the helper, resuming and storing nothing.
    let threads = env.fakes.lines("threads-codex");
    assert_eq!(
        threads.last().map(String::as_str),
        Some(format!("alpha review {CODEX_ALPHA} -").as_str())
    );
    assert_eq!(
        env.fakes.lines("threads-claude").last().map(String::as_str),
        Some(format!("alpha review {CLAUDE_ALPHA} -").as_str())
    );
    for provider in ["codex", "claude"] {
        let vars = env.fakes.env(provider, "alpha");
        assert!(!vars.is_empty(), "{provider} ran");
        assert!(
            vars.iter().all(|(key, _)| !key.starts_with("CROFFLE_")),
            "{provider}: {vars:?}"
        );
    }
    let argv = env.fakes.lines("argv-claude-alpha");
    assert!(
        argv.iter().any(|arg| arg == "--no-session-persistence"),
        "{argv:?}"
    );
    assert!(
        !argv.iter().any(|arg| arg.starts_with("--resume")),
        "{argv:?}"
    );
    assert_eq!(env.provider_sessions().await, sessions);

    // Only MEMORY changed, citing the reviewed replies.
    assert_eq!(
        env.document(memory).await,
        (env.bot, 2, "MEMORY".to_owned(), learned.clone())
    );
    assert_eq!(env.sources(memory).await, replies);
    assert_eq!(env.versions(memory).await, [(1, env.device, None)]);
    assert_eq!(
        env.document(bravo_memory).await,
        (bravo, 2, "MEMORY".to_owned(), bravo_learned)
    );
    assert_eq!(env.sources(bravo_memory).await, [bravo_reply]);
    for id in [soul, bravo_soul] {
        assert_eq!(env.document(id).await.1, 1, "SOUL {id}");
    }
    assert_eq!(env.user().await, (user, 2, profile.to_owned()));
    let events = env.after(before).await;
    assert_eq!(changed(&events, env.bot), [memory.to_string()]);
    assert_eq!(changed(&events, bravo), [bravo_memory.to_string()]);
    for event in &events {
        assert!(
            !event.text.contains("Harbor"),
            "{}: {}",
            event.kind,
            event.text
        );
    }

    // Nothing new: no review.
    assert_eq!(
        idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO).await,
        Ok(0)
    );
    assert_eq!(env.reviews("codex").len(), 1);

    // The changed MEMORY reaches the resumed session.
    env.fakes.plan("codex", TOKEN_A, "reply");
    let fridays = env.say(env.session, "Remember: deploys on Fridays.").await;
    let prompt = env.prompt("codex");
    assert!(
        carries(
            &prompt,
            "",
            profile,
            &learned,
            "Remember: deploys on Fridays."
        ),
        "{prompt}"
    );

    // A bot with a running turn is left alone.
    env.fakes.plan("codex", TOKEN_A, "hang");
    let _ = std::fs::remove_file(env.fakes.rec().join("pid-codex-alpha"));
    let before = env.latest().await;
    let task = env.spawn(env.session, "hang-marker");
    let turn = env.wait_for(before, env.session, "ai_started").await.cursor;
    let deadline = tokio::time::Instant::now() + WAIT;
    while env.fakes.record("pid-codex-alpha").is_empty() {
        assert!(tokio::time::Instant::now() < deadline, "the turn runs");
        tokio::time::sleep(POLL).await;
    }
    assert_eq!(
        idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO).await,
        Ok(0)
    );
    assert_eq!(env.reviews("codex").len(), 1);
    assert_eq!(env.document(memory).await.1, 2);
    assert_eq!(env.chat.cancel(env.device, env.session, turn).await, Ok(()));
    let done = tokio::time::timeout(WAIT, task)
        .await
        .expect("turn ends after cancel")
        .expect("send task joined");
    assert_eq!(done, Ok(()));
    env.fakes.assert_stopped("codex", "alpha").await;

    // Once quiet, only the turns since the last review are read; the
    // cancelled one is not.
    let reply = fridays.last().expect("reply").cursor;
    env.fakes.review(&facts(&[fact(
        reply,
        "deploys on Fridays",
        "금요일에 배포한다.",
    )]));
    let both = format!("{learned}\n- 금요일에 배포한다. (#{reply})");
    assert_eq!(
        idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO).await,
        Ok(1)
    );
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 2, "{reviews:?}");
    assert!(
        reviews[1].contains("Remember: deploys on Fridays."),
        "{}",
        reviews[1]
    );
    for left in [
        "The Harbor API stays on v2.",
        "hang-marker",
        "profile-marker",
    ] {
        assert!(!reviews[1].contains(left), "{left}: {}", reviews[1]);
    }
    assert_eq!(
        env.document(memory).await,
        (env.bot, 3, "MEMORY".to_owned(), both.clone())
    );
    assert_eq!(env.sources(memory).await, [replies, vec![reply]].concat());
    assert_eq!(env.user().await.1, 2, "USER is never reviewed");

    env.fakes.plan("codex", TOKEN_A, "reply");
    env.say(env.session, "what do you know?").await;
    let prompt = env.prompt("codex");
    assert!(
        carries(&prompt, "", profile, &both, "what do you know?"),
        "{prompt}"
    );
    env.finish().await;
}

/// Follow-ups sent while a reply ran are answered later by turns whose
/// `ai_started` names their `user` event by cursor; the idle review pairs
/// each reply with the message it answered, not with the newest message
/// before its turn, takes a quote only from that message, and leaves out a
/// turn that names another device's message, an event that is not a message,
/// or no cursor at all.
#[tokio::test(flavor = "multi_thread")]
async fn idle_review_pairs_queued_follow_ups_with_their_answers() {
    let env = Env::start("codex").await;
    let (_, memory) = env.context(env.bot).await;
    let device = env.device;

    // Two follow-ups arrive while the first reply runs, then run in order.
    env.log(device, "user", "first question").await;
    env.log(device, "ai_started", "").await;
    let second = env.log(device, "user", "second question").await;
    let third = env.log(device, "user", "third question").await;
    let first_reply = env.log(device, "assistant", "first answer").await;
    env.log(device, "ai_started", &second.to_string()).await;
    let second_reply = env.log(device, "assistant", "second answer").await;
    env.log(device, "ai_started", &third.to_string()).await;
    let third_reply = env.log(device, "assistant", "third answer").await;

    // Turns naming no message of their own device and session.
    let foreign = env.log(env.other, "user", "foreign question").await;
    let named = [
        foreign.to_string(),
        first_reply.to_string(),
        "9223372036854775808".to_owned(),
        format!("#{second}"),
    ];
    for (index, name) in named.iter().enumerate() {
        env.log(device, "ai_started", name).await;
        env.log(device, "assistant", &format!("stray answer {index}"))
            .await;
    }

    env.fakes.review(&facts(&[
        fact(second_reply, "third question", "Quoted from another turn."),
        fact(third_reply, "third question", "The third question counts."),
    ]));
    assert_eq!(
        idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO).await,
        Ok(1)
    );
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    let turns: Vec<Value> = reviews[0]
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|value| value.get("source").is_some())
        .map(|mut turn| {
            let date = turn["date"].take();
            assert_eq!(date.as_str().map(str::len), Some(10), "{date}");
            let turn_fields = turn.as_object_mut().expect("turn");
            turn_fields.remove("date");
            // Every turn says which other chat it is from.
            assert_eq!(
                turn_fields.remove("origin").expect("origin")["title"],
                "General"
            );
            for (mark, word) in [("begin", "BEGIN"), ("end", "END")] {
                let mark = turn_fields.remove(mark).expect("a mark");
                let text = mark.as_str().expect("text");
                assert!(
                    text.starts_with(word) && text.contains("OTHER CHAT"),
                    "{text}"
                );
            }
            turn
        })
        .collect();
    let turn = |source: i64, nth: &str| {
        json!({
            "source": source,
            "user": format!("{nth} question"),
            "assistant": format!("{nth} answer"),
        })
    };
    assert_eq!(
        turns,
        [
            turn(first_reply, "first"),
            turn(second_reply, "second"),
            turn(third_reply, "third"),
        ],
        "{}",
        reviews[0]
    );
    for left in ["foreign question", "stray answer"] {
        assert!(!reviews[0].contains(left), "{left}: {}", reviews[0]);
    }
    assert_eq!(
        env.document(memory).await.3,
        format!("- The third question counts. (#{third_reply})")
    );
    assert_eq!(
        env.sources(memory).await,
        [first_reply, second_reply, third_reply]
    );

    // The stray turns count as covered.
    assert_eq!(
        idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO).await,
        Ok(0)
    );
    assert_eq!(env.reviews("codex").len(), 1);
    env.finish().await;
}

/// The idle review walks the bot's ordered steps like a chat turn, each
/// with its own model and effort: a limited model moves on to the next
/// step, across providers and back to the same account with another model.
#[tokio::test(flavor = "multi_thread")]
async fn idle_review_falls_back_through_the_ordered_steps() {
    let env = Env::start("codex").await;
    let (_, memory) = env.context(env.bot).await;
    let codex = env.account("codex", "Steps").await;
    let claude = env.account("claude", "Other").await;
    env.post(
        "/api/ai/settings",
        &json!({"bot_id": env.bot, "steps": [
            {"provider": "codex", "account_id": codex, "model": "gpt-fake-1", "effort": "xhigh"},
            {"provider": "claude", "account_id": claude, "model": "claude-fake-1", "effort": "high"},
            {"provider": "codex", "account_id": codex, "model": "gpt-fake-2"},
        ]}),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
    let kept = env.say(env.session, "The Harbor API stays on v2.").await;
    assert_eq!(ending(&kept), "assistant");
    let reply = kept.last().expect("reply").cursor;

    env.fakes
        .plan_model("codex", TOKEN_A, "gpt-fake-1", "limit");
    env.fakes
        .plan_model("claude", TOKEN_A, "claude-fake-1", "limit");
    env.fakes
        .review(&facts(&[fact(reply, "stays on v2", "Harbor stays on v2.")]));
    assert_eq!(
        idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO).await,
        Ok(1)
    );
    assert_eq!(
        env.fakes.lines("threads-codex"),
        [
            format!("alpha start {CODEX_ALPHA} gpt-fake-1"),
            format!("alpha review {CODEX_ALPHA} gpt-fake-1"),
            format!("alpha review {CODEX_ALPHA} gpt-fake-2"),
        ]
    );
    assert_eq!(
        env.fakes.lines("threads-claude"),
        [format!("alpha review {CLAUDE_ALPHA} claude-fake-1")]
    );
    assert_eq!(
        env.fakes.tuning("codex"),
        [
            "alpha gpt-fake-1 xhigh -",
            "alpha gpt-fake-1 xhigh -",
            "alpha gpt-fake-2 - -",
        ]
    );
    assert_eq!(env.fakes.tuning("claude"), ["alpha claude-fake-1 high -"]);
    assert_eq!(env.reviews("codex").len(), 1);
    assert_eq!(
        env.document(memory).await.3,
        format!("- Harbor stays on v2. (#{reply})")
    );
    // Each attempt left its own usage record, written beside the review.
    type Run = (String, String, String, Option<String>, Option<i64>);
    let mut runs: Vec<Run> = Vec::new();
    for _ in 0..200 {
        runs = sqlx::query_as(
            "SELECT outcome, provider, model, effort, input_tokens FROM croffle.ai_usage \
             WHERE kind = 'capture' AND bot_id = $1 AND session_id IS NULL AND turn_id IS NULL \
             ORDER BY started_at",
        )
        .bind(env.bot)
        .fetch_all(&env.pool)
        .await
        .expect("read usage records");
        if runs.len() == 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let run = |outcome: &str, provider: &str, model: &str, effort: Option<&str>| {
        let effort = effort.map(str::to_owned);
        (outcome.into(), provider.into(), model.into(), effort, None)
    };
    assert_eq!(
        runs,
        [
            run("failed", "codex", "gpt-fake-1", Some("xhigh")),
            run("failed", "claude", "claude-fake-1", Some("high")),
            run("ok", "codex", "gpt-fake-2", None),
        ]
    );
    env.finish().await;
}

/// A `/skill` tool action.
fn skill(request: Value) -> String {
    format!("/skill {request}")
}

/// The skill index `prompt` lists before `text`, or `None` when its skill
/// block says no skill is active.
fn listed(prompt: &str, text: &str) -> Option<Value> {
    let block = prompt
        .strip_prefix("<croffle-skills>\n")
        .and_then(|rest| rest.strip_suffix(&format!("\n</croffle-skills>\n\n{text}")))
        .unwrap_or_else(|| panic!("no skill block before {text:?}: {prompt}"));
    let line = block.rsplit('\n').next().expect("index line");
    line.starts_with('[')
        .then(|| serde_json::from_str(line).expect("index JSON"))
}

/// Runs `/skill enable` of `id` at `version` in an auto-mode turn of the
/// primary chat, which binds it for the turn's device without asking,
/// and plans plain replies.
async fn enable(env: &Env, provider: &str, id: i64, version: i64) {
    env.fakes.plan(provider, TOKEN_A, "tools");
    env.fakes
        .actions(&[skill(json!({"op": "enable", "id": id, "version": version}))]);
    let session = env.say(env.session, "turn the skill on").await;
    assert_eq!(
        tool_log(&session),
        [entry("ai_tool", "/skill enable"), entry("result", "ok")]
    );
    let enabled = answer(&env.answers(provider)[0]);
    assert_eq!(enabled["enabled"], json!(true), "{enabled}");
    let (approved_by, pending): (i64, i64) = sqlx::query_as(
        "SELECT a.approved_by, \
                (SELECT count(*) FROM croffle.approvals WHERE state = 'pending') \
         FROM croffle.skill_activations a WHERE a.document_id = $1 AND a.version = $2",
    )
    .bind(id)
    .bind(version)
    .fetch_one(&env.pool)
    .await
    .expect("read activation");
    assert_eq!((approved_by, pending), (env.device, 0));
    env.fakes.plan(provider, TOKEN_A, "reply");
}

/// The bot's active skill index reaches each provider session, resumed or
/// new, once, as reference data in a message only: never a
/// body, never in the system prompt, arguments, or the idle review, and
/// never for another bot. A draft is not listed; once the skill is changed
/// or disabled, the next message of a session that saw it says that no
/// skill is active, and later messages go unchanged.
async fn active_skills_reach_every_session_once(provider: &str) {
    let env = Env::start(provider).await;
    let (_, bravo_session) = env.bot("Bravo", provider).await;
    let title = "Weekly report";
    let summary = "Writing the <weekly> report";
    let body = "SKILL-BODY-7f3a: gather merged changes, then summarize.";
    let skill_text = include_str!("../../crates/ai/src/ai/memory.md");

    env.fakes.plan(provider, TOKEN_A, "tools");
    env.fakes.actions(&[skill(
        json!({"op": "create", "title": title, "summary": summary, "content": body}),
    )]);
    env.say(env.session, "save the report steps").await;
    let created = answer(&env.answers(provider)[0]);
    let id = created["id"].as_i64().expect("skill ID");
    let version = created["version"].as_i64().expect("skill version");
    assert_eq!(created["enabled"], json!(false), "{created}");
    env.fakes.plan(provider, TOKEN_A, "reply");
    env.say(env.session, "draft only").await;
    assert_eq!(env.prompt(provider), "draft only", "a draft is not listed");

    enable(&env, provider, id, version).await;
    let index = json!([{"id": id, "version": version, "title": title, "summary": summary}]);
    for (text, sent) in [("write the report", true), ("and again", false)] {
        env.forget_runs(provider);
        env.say(env.session, text).await;
        let prompt = env.prompt(provider);
        if sent {
            assert_eq!(listed(&prompt, text), Some(index.clone()), "{prompt}");
            assert_eq!(prompt.matches('<').count(), 2, "escaped: {prompt}");
            assert!(!prompt.contains("SKILL-BODY"), "{prompt}");
        } else {
            assert_eq!(prompt, text, "the session has it already");
        }
        assert_eq!(
            env.fakes
                .lines(&format!("threads-{provider}"))
                .last()
                .map(|line| line.split(' ').nth(1) == Some("resume")),
            Some(true),
            "the session is resumed"
        );
        // System-level guidance and arguments stay the built-in skill.
        let argv = env.fakes.record(&format!("argv-{provider}-alpha"));
        assert!(
            !argv.contains(title) && !argv.contains("SKILL-BODY"),
            "{argv}"
        );
        if provider == "claude" {
            assert_eq!(env.fakes.record("skill-claude-alpha"), skill_text);
        } else {
            let turn: Value = serde_json::from_str(env.fakes.record("turn-codex-alpha").trim_end())
                .expect("JSON turn record");
            let context = &turn["params"]["additionalContext"];
            assert_eq!(
                context["croffle-memory-skill"],
                json!({"kind": "application", "value": skill_text})
            );
            // Beside it, the code-mode guidance on reading screen images.
            assert_eq!(context["croffle-code-mode"]["kind"], "application");
        }
    }

    // A provider session that starts over gets the index as well, and
    // another bot gets none.
    env.fakes.plan(provider, TOKEN_A, "lost");
    env.say(env.session, "fresh start").await;
    let prompt = env.prompt(provider);
    let tail = replayed(
        &prompt,
        "fresh start",
        &[
            "save the report steps",
            "draft only",
            "turn the skill on",
            "write the report",
            "and again",
        ],
    );
    assert_eq!(listed(&prompt, tail), Some(index));
    assert!(
        !tail.contains(title) && !prompt.contains("SKILL-BODY"),
        "{prompt}"
    );
    env.fakes.plan(provider, TOKEN_A, "reply");
    env.say(bravo_session, "hi bravo").await;
    assert_eq!(env.prompt(provider), "hi bravo");

    // The isolated idle review gets no skill index.
    idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO)
        .await
        .expect("idle review");
    let reviews = env.reviews(provider);
    assert!(!reviews.is_empty());
    assert!(
        reviews
            .iter()
            .all(|review| !review.contains("croffle-skills") && !review.contains(title)),
        "{reviews:?}"
    );

    // A device's edit leaves the skill inactive: the resumed session is
    // told once that no skill is active.
    let edited = env
        .api(
            env.bot,
            json!({"op": "edit", "id": id, "version": version, "content": "Changed steps."}),
        )
        .await;
    let version = edited["version"].as_i64().expect("edited version");
    env.say(env.session, "report please").await;
    let prompt = env.prompt(provider);
    assert_eq!(listed(&prompt, "report please"), None, "{prompt}");
    assert!(!prompt.contains(title), "{prompt}");
    env.say(env.session, "anything else?").await;
    assert_eq!(env.prompt(provider), "anything else?");

    // Enabled again, then disabled by the agent: the same once more.
    enable(&env, provider, id, version).await;
    env.say(env.session, "report now").await;
    assert_eq!(
        listed(&env.prompt(provider), "report now"),
        Some(json!([{"id": id, "version": version, "title": title, "summary": summary}]))
    );
    env.fakes.plan(provider, TOKEN_A, "tools");
    env.fakes.actions(&[skill(
        json!({"op": "disable", "id": id, "version": version}),
    )]);
    env.say(env.session, "stop using it").await;
    assert_eq!(answer(&env.answers(provider)[0])["enabled"], json!(false));
    env.fakes.plan(provider, TOKEN_A, "reply");
    env.say(env.session, "still there?").await;
    assert_eq!(listed(&env.prompt(provider), "still there?"), None);
    env.say(env.session, "bye").await;
    assert_eq!(env.prompt(provider), "bye");
    env.finish().await;
}

/// A skill that one bot makes for all of them is listed once in the resumed
/// session of another.
#[tokio::test(flavor = "multi_thread")]
async fn a_skill_shared_by_another_bot_reaches_a_resumed_session_once() {
    let env = Env::start("codex").await;
    let (_, bravo_session) = env.bot("Bravo", "codex").await;
    env.say(env.session, "hello").await;
    assert_eq!(env.prompt("codex"), "hello");
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(&[skill(json!({
        "op": "create", "title": "Deploy", "summary": "s", "content": "c", "shared": true,
    }))]);
    env.say(bravo_session, "for all of you").await;
    let shared = answer(&env.answers("codex")[0]);
    assert_eq!(shared["enabled"], json!(true), "{shared}");
    env.fakes.plan("codex", TOKEN_A, "reply");
    env.say(env.session, "one more").await;
    assert_eq!(
        listed(&env.prompt("codex"), "one more"),
        Some(json!([{"id": shared["id"], "version": 1, "title": "Deploy", "summary": "s"}]))
    );
    env.say(env.session, "and the last").await;
    assert_eq!(env.prompt("codex"), "and the last");
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn active_skills_reach_every_codex_session_once() {
    // Its steps together are too large for the stack of a test.
    Box::pin(active_skills_reach_every_session_once("codex")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn active_skills_reach_every_claude_session_once() {
    // Its steps together are too large for the stack of a test.
    Box::pin(active_skills_reach_every_session_once("claude")).await;
}
