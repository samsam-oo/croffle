//! The `croffle` tool of AI turns against a real node link and a mock
//! linked channel: allowed actions dispatch to the node or the linked room
//! and are logged, risky ones wait for a device's decision, `/recent`
//! answers the room's messages without logging them again, refused calls
//! store and dispatch nothing, and ended turns close their pending
//! approvals. In the default automatic approval mode risky actions run
//! like allowed ones, without approval rows or events, and keep every
//! other boundary. A bot's stored approval policy outranks that fallback
//! per category and decides each next action of a running turn, never an
//! approval already asked for. Screen observations answer their text to the
//! CLI alone, show their image live to devices that watch the chat, and log
//! only a fixed summary, as does a command that ran without an approval.
//! Every computer or browser action that reaches a node logs which screen
//! the turn uses. An input that relies on a look the turn does not have
//! reaches no node. A group member's turn has every tool of a direct turn as
//! its own bot, which no other member of the group can act as.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use croffle_engine::Fault;
use croffle_engine::ai::Ai;
use croffle_engine::ai::tools::{
    self, AI_SCREEN, Call, Context, EXPIRED, Focus, INPUT_DONE, INPUT_FAILED, OBSERVATION_FAILED,
    OBSERVED,
};
use croffle_engine::auth::{Auth, Credentials, Kind};
use croffle_engine::channels::{Adapter, Channels, Command, Sink};
use croffle_engine::chat::Chat;
use croffle_engine::config::ApprovalMode;
use croffle_engine::events::Events;
use croffle_engine::http::{AppState, router};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::node_wire::{FILES, Frame, SCREEN, SHELL, decode, encode};
use croffle_engine::nodes::{self, Hub, Image, ToolOutput};
use croffle_proto::v1;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpStream;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::support::{BrowserHome, Harness, TestDb, TestServer};

#[path = "ask_tools.rs"]
mod ask_tools;
#[path = "bots_tools.rs"]
mod bots_tools;
#[path = "browser_tools.rs"]
mod browser_tools;
#[path = "focus_tools.rs"]
mod focus_tools;
#[path = "image_tools.rs"]
mod image_tools;
#[path = "job_tools.rs"]
mod job_tools;
#[path = "manage_tools.rs"]
mod manage_tools;
#[path = "mcp_oauth.rs"]
mod mcp_oauth;
#[path = "mcp_tools.rs"]
mod mcp_tools;
#[path = "nodes_tools.rs"]
mod nodes_tools;
#[path = "schedule_tools.rs"]
mod schedule_tools;
#[path = "screen_tools.rs"]
mod screen_tools;
#[path = "screenshot_socket.rs"]
mod screenshot_socket;
#[path = "shell_tools.rs"]
mod shell_tools;
#[path = "skill_tools.rs"]
mod skill_tools;
#[path = "task_tools.rs"]
mod task_tools;
#[path = "vault.rs"]
mod vault;

/// Longest wait for one frame or state change.
const WAIT: Duration = Duration::from_secs(15);
const RISKY: &str = "/run rm -rf build";
/// How the log names an `rm` and an `echo` that ran without an approval.
const RM: &str = r#"/shell command {"programs":["rm"]}"#;
const ECHO: &str = r#"/shell command {"programs":["echo"]}"#;
/// The linked Slack room.
const ROOM: &str = "C0ROOM";
/// Lease length of the test turn, in seconds.
const HOUR: f64 = 3600.0;

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// An engine with a linked node holding every scope, a Slack channel
/// linked to [`ROOM`] and sponsored by `device`, two active devices, and the
/// default bot whose session runs an AI turn for `device`.
struct Setup {
    harness: Harness,
    ai: Ai,
    hub: Hub,
    /// Where the default browser is served, once a test does.
    browser: BrowserHome,
    channels: Channels,
    slack: Arc<Room>,
    events: Events,
    chat: Chat,
    /// How risky actions of the turn are decided.
    mode: ApprovalMode,
    device: Credentials,
    other: Credentials,
    node: Credentials,
    link: Node,
    bot: i64,
    session: i64,
    turn: i64,
    /// What the calls of `turn` saw.
    focus: Arc<Focus>,
    /// Last cursor before the turn's tool calls.
    start: i64,
}

impl Setup {
    /// A setup whose risky actions wait for a device's decision.
    async fn start() -> Self {
        Self::start_in(ApprovalMode::Manual).await
    }

    async fn start_in(mode: ApprovalMode) -> Self {
        Self::start_with(
            mode,
            Ai::new(std::env::temp_dir().join("croffle-ai-unused")),
            IngressPolicy::default(),
        )
        .await
    }

    async fn start_with(mode: ApprovalMode, ai: Ai, ingress: IngressPolicy) -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        let browser = BrowserHome::new();
        let hub = browser.hub();
        let state =
            AppState::with_nodes(pool.clone(), ai.clone(), hub.clone()).with_approval_mode(mode);
        // The engine's own, so that its sockets see what the calls send.
        let events = state.events().clone();
        let server = TestServer::serve(router(state), ingress).await;
        let harness = Harness { db, pool, server };
        let pool = harness.pool.clone();
        let chat = Chat::new(pool.clone(), events.clone(), ai.clone(), hub.clone())
            .with_approval_mode(mode);
        let device = pair(&pool, Kind::Device, 1).await;
        let other = pair(&pool, Kind::Device, 2).await;
        let node = pair(&pool, Kind::Node, 3).await;
        nodes::grant(&pool, node.id, SHELL | FILES | SCREEN)
            .await
            .expect("grant");
        let link = Node::connect(harness.addr(), &node.key).await;
        let slack = Arc::new(Room::default());
        let channels = Channels::new(device.id, vec![Arc::clone(&slack) as Arc<dyn Adapter>])
            .expect("channels");

        let bot: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, is_default, created_by) \
             VALUES ('tools', true, $1) RETURNING id",
        )
        .bind(device.id)
        .fetch_one(&pool)
        .await
        .expect("add bot");
        let session: i64 =
            sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id")
                .bind(bot)
                .fetch_one(&pool)
                .await
                .expect("add session");
        let started = v1::Event {
            kind: "ai_started".to_owned(),
            bot_id: bot,
            session_id: session,
            ..v1::Event::default()
        };
        let turn = events
            .append(device.id, started)
            .await
            .expect("start turn")
            .cursor;
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = $2, \
             lease = nextval('croffle.session_leases'), \
             lease_expires = now() + interval '1 hour' WHERE id = $1",
        )
        .bind(session)
        .bind(turn)
        .execute(&pool)
        .await
        .expect("lease session");
        Self {
            harness,
            ai,
            hub,
            browser,
            channels,
            slack,
            events,
            chat,
            mode,
            device,
            other,
            node,
            link,
            bot,
            session,
            turn,
            focus: Arc::default(),
            start: turn,
        }
    }

    fn pool(&self) -> &PgPool {
        &self.harness.pool
    }

    fn context(&self) -> Context<'_> {
        Context {
            pool: self.pool(),
            ai: &self.ai,
            events: &self.events,
            nodes: &self.hub,
            channels: &self.channels,
            device: self.device.id,
            session: self.session,
            bot: self.bot,
            turn: self.turn,
            approval_mode: self.mode,
            calls: None,
            call: None,
        }
    }

    async fn execute(&self, action: &str) -> Result<String, Fault> {
        let call = Call::default();
        let context = Context {
            call: Some(&call),
            ..self.context()
        };
        tools::execute(&context, &self.focus, action)
            .await
            .map(|output| output.text)
    }

    /// Runs a tool call of turn `turn` in the background.
    fn spawn(&self, turn: i64, action: &str) -> JoinHandle<Result<String, Fault>> {
        self.spawn_in(self.bot, self.session, turn, action)
    }

    /// Runs a tool call of turn `turn` of `bot` in `session` in the
    /// background.
    fn spawn_in(
        &self,
        bot: i64,
        session: i64,
        turn: i64,
        action: &str,
    ) -> JoinHandle<Result<String, Fault>> {
        let call = self.call(bot, session, turn, action);
        tokio::spawn(async move { call.await.map(|output| output.text) })
    }

    /// Runs a tool call of the turn in the background and answers its
    /// whole output, image included.
    fn spawn_output(&self, action: &str) -> JoinHandle<Result<ToolOutput, Fault>> {
        tokio::spawn(self.call(self.bot, self.session, self.turn, action))
    }

    /// A tool call of turn `turn` of `bot` in `session`; one of another turn
    /// than the setup's has seen nothing before.
    fn call(
        &self,
        bot: i64,
        session: i64,
        turn: i64,
        action: &str,
    ) -> impl Future<Output = Result<ToolOutput, Fault>> + Send + 'static {
        let (pool, events, hub) = (self.pool().clone(), self.events.clone(), self.hub.clone());
        let channels = self.channels.clone();
        let ai = self.ai.clone();
        let device = self.device.id;
        let approval_mode = self.mode;
        let focus = if turn == self.turn {
            Arc::clone(&self.focus)
        } else {
            Arc::default()
        };
        let action = action.to_owned();
        async move {
            let call = Call::default();
            let context = Context {
                pool: &pool,
                ai: &ai,
                events: &events,
                nodes: &hub,
                channels: &channels,
                device,
                session,
                bot,
                turn,
                approval_mode,
                calls: None,
                call: Some(&call),
            };
            tools::execute(&context, &focus, &action).await
        }
    }

    /// Events of the session after the turn started: kind, approval ID,
    /// actor, and text. An outcome names the `ai_tool` event, if any, of a
    /// call that had none yet, and that of an approval none. Calls may
    /// overlap, so that is not always the event before it.
    async fn log(&self) -> Vec<(String, i64, i64, String)> {
        let mut log = Vec::new();
        let mut after = self.start;
        let mut open = Vec::new();
        loop {
            let page = self.events.page(after).await.expect("read events");
            let Some(last) = page.last() else {
                return log;
            };
            after = last.cursor;
            for event in page {
                if event.session_id != self.session {
                    continue;
                }
                let outcome = matches!(event.kind.as_str(), "result" | "error");
                if !outcome || event.approval_id != 0 {
                    assert_eq!(event.call_id, 0, "{event:?}");
                } else if event.call_id != 0 {
                    let call = open.iter().position(|call| *call == event.call_id);
                    open.remove(call.unwrap_or_else(|| panic!("{open:?}: {event:?}")));
                }
                if event.kind == "ai_tool" {
                    open.push(event.cursor);
                }
                log.push((event.kind, event.approval_id, event.actor_id, event.text));
            }
        }
    }

    /// Cursor of the session's newest `kind` event.
    async fn newest(&self, kind: &str) -> i64 {
        sqlx::query_scalar(
            "SELECT max(cursor) FROM croffle.events WHERE session_id = $1 AND kind = $2",
        )
        .bind(self.session)
        .bind(kind)
        .fetch_one(self.pool())
        .await
        .expect("an event of that kind")
    }

    /// The first pending approval of turn `turn` with an ID above `after`,
    /// once it exists; earlier ones the turn left pending are skipped.
    async fn pending(&self, turn: i64, after: i64) -> i64 {
        tokio::time::timeout(WAIT, async {
            loop {
                let id: Option<i64> = sqlx::query_scalar(
                    "SELECT id FROM croffle.approvals \
                     WHERE state = 'pending' AND ai_turn = $1 AND id > $2 \
                     ORDER BY id LIMIT 1",
                )
                .bind(turn)
                .bind(after)
                .fetch_optional(self.pool())
                .await
                .expect("read approvals");
                if let Some(id) = id {
                    return id;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("approval requested in time")
    }

    /// Text of the turn's [`AI_SCREEN`] event for the desktop of `node`.
    fn screen(&self, node: i64) -> String {
        format!("{}:{node}", self.turn)
    }

    async fn approval(&self, id: i64) -> (String, Option<i64>) {
        sqlx::query_as("SELECT state, decided_by FROM croffle.approvals WHERE id = $1")
            .bind(id)
            .fetch_one(self.pool())
            .await
            .expect("read approval")
    }

    /// Sets the session's running turn, its cancellation flag, and a lease
    /// that ends `lease` seconds from now (in the past when negative).
    async fn update(&self, turn: i64, cancelled: bool, lease: f64) {
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = $2, cancel_requested = $3, \
             lease_expires = now() + make_interval(secs => $4) WHERE id = $1",
        )
        .bind(self.session)
        .bind(turn)
        .bind(cancelled)
        .bind(lease)
        .execute(self.pool())
        .await
        .expect("update session");
    }

    /// Stores `bot`'s approval policy as the other device saves it: the
    /// categories in `manual` wait for a decision, the rest are `auto`.
    async fn store_approvals(&self, bot: i64, manual: &[&str]) {
        crate::chat::store_approvals(self.pool(), self.other.id, bot, manual).await;
        // Wakes every call that waits for a decision, as a saved setting does.
        self.events.notify();
    }

    /// Adds bot `name` with its chat and a running turn of the device;
    /// answers the bot, session, and turn.
    async fn chat_of(&self, name: &str) -> (i64, i64, i64) {
        let (bot, session): (i64, i64) = sqlx::query_as(
            "WITH bot AS (INSERT INTO croffle.bots (name, created_by) \
             VALUES ($1, $2) RETURNING id) \
             INSERT INTO croffle.sessions (bot_id) SELECT id FROM bot \
             RETURNING bot_id, id",
        )
        .bind(name)
        .bind(self.device.id)
        .fetch_one(self.pool())
        .await
        .expect("add chat");
        let turn = self.start_turn(bot, session).await;
        (bot, session, turn)
    }

    async fn start_turn(&self, bot: i64, session: i64) -> i64 {
        let started = v1::Event {
            kind: "ai_started".to_owned(),
            bot_id: bot,
            session_id: session,
            ..v1::Event::default()
        };
        let turn = self
            .events
            .append(self.device.id, started)
            .await
            .expect("start turn")
            .cursor;
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = $2, \
             lease = nextval('croffle.session_leases'), \
             lease_expires = now() + interval '1 hour' WHERE id = $1",
        )
        .bind(session)
        .bind(turn)
        .execute(self.pool())
        .await
        .expect("lease session");
        turn
    }

    async fn expire(&self, turn: i64) {
        let mut tx = self.pool().begin().await.expect("begin");
        tools::expire(&mut tx, self.session, turn)
            .await
            .expect("expire");
        tx.commit().await.expect("commit");
    }

    /// Runs an allowed command through the node, which proves that nothing
    /// was dispatched before it.
    async fn probe(&mut self) {
        let task = self.spawn(self.turn, "/run echo probe");
        let (id, name, arguments) = self.link.task().await;
        assert_eq!(
            (name.as_str(), arguments),
            ("shell", json!({ "command": "echo probe" }))
        );
        self.link.answer(id, "probe", false).await;
        assert_eq!(finished(task).await, Ok("probe".to_owned()));
    }
}

pub(crate) async fn pair(pool: &PgPool, kind: Kind, host: u8) -> Credentials {
    let auth = Auth::new(pool.clone());
    let token = auth.issue(kind).await.expect("issue pairing token");
    auth.redeem(&token, kind, IpAddr::from([127, 0, 0, host]))
        .await
        .expect("redeem pairing token")
}

async fn finished<T>(task: JoinHandle<Result<T, Fault>>) -> Result<T, Fault> {
    tokio::time::timeout(WAIT, task)
        .await
        .expect("tool call ends in time")
        .expect("tool call task")
}

/// Expects `answer` to be `text` and the engine's offer to send the PNG that
/// the call shown by the event `cursor` captured.
#[track_caller]
fn offers(answer: &str, text: &str, cursor: i64) {
    let file = json!({ "name": "screen.png", "screenshot": cursor }).to_string();
    let offer = answer
        .strip_prefix(text)
        .and_then(|rest| rest.strip_prefix("\n\n[Croffle] "));
    assert!(offer.is_some_and(|offer| offer.contains(&file)), "{answer}");
}

fn entry(kind: &str, approval: i64, actor: i64, text: &str) -> (String, i64, i64, String) {
    (kind.to_owned(), approval, actor, text.to_owned())
}

/// Credential-shaped text built at runtime, so no such literal is in the
/// repository.
fn fake_credential() -> String {
    format!("sk-{}-{}", "proj", "Ab1".repeat(14))
}

/// A Slack channel linked to [`ROOM`] that records what it sends.
#[derive(Default)]
struct Room {
    sent: Mutex<Vec<String>>,
}

impl Room {
    fn sent(&self) -> Vec<String> {
        self.sent.lock().expect("sent lock").clone()
    }
}

#[async_trait::async_trait]
impl Adapter for Room {
    fn platform(&self) -> &'static str {
        "slack"
    }

    fn room(&self) -> &str {
        ROOM
    }

    async fn receive(&self, _sink: &dyn Sink) -> Result<(), Fault> {
        std::future::pending().await
    }

    async fn send(&self, command: Command<'_>) -> Result<(), Fault> {
        let sent = match command {
            Command::Say(text) => format!("say {text}"),
            Command::React { message, emoji } => format!("react {message} {emoji}"),
        };
        self.sent.lock().expect("sent lock").push(sent);
        Ok(())
    }
}

/// A mock node speaking the node wire protocol.
pub(crate) struct Node(Ws);

impl Node {
    pub(crate) async fn connect(addr: SocketAddr, key: &str) -> Self {
        let (ws, _) = connect_async(format!("ws://{addr}/node"))
            .await
            .expect("upgrade accepted");
        let mut node = Self(ws);
        node.send(Frame {
            kind: "auth".to_owned(),
            text: key.to_owned(),
            scopes: SHELL | FILES | SCREEN,
            ..Frame::default()
        })
        .await;
        let ready = node.next().await;
        assert_eq!(
            (ready.kind.as_str(), ready.scopes),
            ("ready", SHELL | FILES | SCREEN)
        );
        node
    }

    async fn send(&mut self, frame: Frame) {
        let bytes = encode(&frame).expect("valid frame");
        self.0
            .send(Message::Binary(bytes.into()))
            .await
            .expect("send frame");
    }

    async fn next(&mut self) -> Frame {
        loop {
            let message = tokio::time::timeout(WAIT, self.0.next())
                .await
                .expect("frame arrives in time");
            match message {
                Some(Ok(Message::Binary(bytes))) => return decode(&bytes).expect("valid frame"),
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                other => panic!("expected a binary frame, got {other:?}"),
            }
        }
    }

    /// The next MCP `tools/call`: its ID, tool name, and arguments.
    pub(crate) async fn task(&mut self) -> (u64, String, Value) {
        let task = self.next().await;
        assert_eq!(task.kind, "task", "{task:?}");
        let call: Value = serde_json::from_str(&task.text).expect("task is JSON");
        assert_eq!(call["method"], "tools/call");
        let name = call["params"]["name"]
            .as_str()
            .expect("tool name")
            .to_owned();
        (task.id, name, call["params"]["arguments"].clone())
    }

    pub(crate) async fn answer(&mut self, id: u64, text: &str, is_error: bool) {
        self.answer_with(id, text, is_error, Vec::new()).await;
    }

    /// Answers task `id` with `text` and the raw image bytes `data`.
    async fn answer_with(&mut self, id: u64, text: &str, is_error: bool, data: Vec<u8>) {
        let reply = json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "content": [{ "type": "text", "text": text }], "isError": is_error },
        });
        self.send(Frame {
            kind: "result".to_owned(),
            id,
            text: reply.to_string(),
            data,
            ..Frame::default()
        })
        .await;
    }
}

#[tokio::test]
async fn allowed_actions_run_on_the_node_and_are_logged() {
    let mut setup = Setup::start().await;
    let device = setup.device.id;

    let task = setup.spawn(setup.turn, "/run echo hi");
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        ("shell", json!({ "command": "echo hi" }))
    );
    setup.link.answer(id, "hi\n", false).await;
    assert_eq!(finished(task).await, Ok("hi\n".to_owned()));

    let node = setup.node.id;
    let read = format!("/read@{node} notes/a.txt");
    let task = setup.spawn(setup.turn, &read);
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        ("read_file", json!({ "path": "notes/a.txt" }))
    );
    setup.link.answer(id, "missing", true).await;
    assert_eq!(finished(task).await, Ok("error: missing".to_owned()));

    // A node that is not linked fails the call; the failure is logged.
    let unknown = format!("/run@{} ls", node + 100);
    assert_eq!(setup.execute(&unknown).await, Err(Fault::Invalid));

    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, ECHO),
            entry("result", 0, device, "Command finished"),
            entry("ai_tool", 0, device, &read),
            entry("result", 0, device, "error: missing"),
            entry("ai_tool", 0, device, r#"/shell list {"programs":["ls"]}"#),
            entry("error", 0, device, "invalid"),
        ]
    );
    let nameless: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE kind IN ('result', 'error') AND call_id = 0",
    )
    .fetch_one(setup.pool())
    .await
    .expect("count outcomes");
    assert_eq!(nameless, 0, "each outcome names its call");
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0, "allowed actions need no approval");
    setup.harness.finish().await;
}

#[tokio::test]
async fn refused_calls_store_and_dispatch_nothing() {
    let mut setup = Setup::start().await;
    let oversized = format!("/run echo {}", "a".repeat(16 * 1024));
    let credential = format!("/run echo {}", fake_credential());
    let refused = [
        ("", Fault::Invalid),
        ("hello there", Fault::Invalid),
        ("/run", Fault::Invalid),
        ("/run echo \0", Fault::Invalid),
        // The logged label of a command is no action.
        ("/shell list", Fault::Invalid),
        (RM, Fault::Invalid),
        (oversized.as_str(), Fault::Invalid),
        (credential.as_str(), Fault::Invalid),
        ("/say nowhere hi", Fault::Invalid),
        ("/say@3 slack hi", Fault::Invalid),
        ("/say discord hi", Fault::Unavailable),
        ("/react telegram 12.5 ok", Fault::Unavailable),
        ("/recent", Fault::Invalid),
        ("/recent slack ", Fault::Invalid),
        ("/recent  slack", Fault::Invalid),
        ("/recent Slack", Fault::Invalid),
        ("/recent nowhere", Fault::Invalid),
        (
            r#"/history {"op":"search","q":"x","q":"y"}"#,
            Fault::Invalid,
        ),
        (
            r#"/history {"op":"read","id":1,"session_id":1}"#,
            Fault::Invalid,
        ),
        (r#"/skill {"op":"enable","bot_id":1}"#, Fault::Invalid),
        (
            r#"/task {"op":"create","title":"a","op":"list"}"#,
            Fault::Invalid,
        ),
        (r#"/nodes {"op":"grant"}"#, Fault::Invalid),
        ("/browser", Fault::Invalid),
        (r#"/browser {"type":"frame"}"#, Fault::Invalid),
        (r#"/browser {"type":"snapshot","bot_id":1}"#, Fault::Invalid),
        (r#"/browser@0 {"type":"snapshot"}"#, Fault::Invalid),
        // Nobody serves the default browser.
        (r#"/browser {"type":"snapshot"}"#, Fault::Unavailable),
        (r#"/schedule {"op":"list","session_id":1}"#, Fault::Invalid),
        (r#"/schedule {"op":"now","op":"create"}"#, Fault::Invalid),
    ];
    for (action, fault) in refused {
        assert_eq!(setup.execute(action).await, Err(fault), "{action:?}");
    }

    // Calls of a turn that is not the session's running turn.
    let base = setup.context();
    for context in [
        Context {
            turn: base.turn + 1,
            ..base
        },
        Context {
            bot: base.bot + 1,
            ..base
        },
        Context {
            session: base.session + 1,
            ..base
        },
    ] {
        for action in [
            "/run ls",
            RISKY,
            "/say slack hi",
            "/recent slack",
            r#"/history {"op":"search","q":"hi"}"#,
            r#"/task {"op":"list"}"#,
            r#"/skill {"op":"enable","id":1,"version":1}"#,
            r#"/nodes {"op":"list"}"#,
            r#"/browser {"type":"snapshot"}"#,
            r#"/schedule {"op":"create","kind":"reminder","text":"hello","after_seconds":5}"#,
            r#"/schedule {"op":"cancel","id":1}"#,
        ] {
            assert_eq!(
                tools::execute(&context, &Focus::default(), action).await,
                Err(Fault::Conflict),
                "{action}"
            );
        }
    }
    setup.update(setup.turn, true, HOUR).await;
    for action in ["/run ls", RISKY, "/say slack hi", "/recent slack"] {
        assert_eq!(
            setup.execute(action).await,
            Err(Fault::Conflict),
            "{action}"
        );
    }
    setup.update(setup.turn, false, -1.0).await;
    assert_eq!(setup.execute("/run ls").await, Err(Fault::Conflict));
    setup.update(setup.turn, false, HOUR).await;

    assert_eq!(setup.log().await, []);
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0);
    assert_eq!(setup.slack.sent(), Vec::<String>::new());
    setup.probe().await;

    // A revoked device's turn runs nothing more.
    Auth::new(setup.pool().clone())
        .revoke(setup.device.id)
        .await
        .expect("revoke");
    let before = setup.log().await.len();
    for action in ["/run ls", RISKY] {
        assert_eq!(
            setup.execute(action).await,
            Err(Fault::Unauthorized),
            "{action}"
        );
    }
    assert_eq!(setup.log().await.len(), before);
    setup.harness.finish().await;
}

#[tokio::test]
async fn credential_shaped_output_is_neither_stored_nor_answered() {
    let mut setup = Setup::start().await;
    let device = setup.device.id;
    let secret = fake_credential();
    let task = setup.spawn(setup.turn, "/read notes/a.txt");
    let (id, ..) = setup.link.task().await;
    setup
        .link
        .answer(id, &format!("key = {secret}"), false)
        .await;
    assert_eq!(finished(task).await, Err(Fault::Invalid));
    let log = setup.log().await;
    assert_eq!(
        log,
        [
            entry("ai_tool", 0, device, "/read notes/a.txt"),
            entry("error", 0, device, "invalid"),
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn risky_actions_wait_for_a_decision() {
    let mut setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);

    let task = setup.spawn(setup.turn, RISKY);
    let approved = setup.pending(setup.turn, 0).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!task.is_finished(), "a risky action waits for its decision");
    assert_eq!(
        setup.chat.decide(other, approved, true).await,
        Ok(None),
        "a turn approval is dispatched by its tool call, not by the decision"
    );
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        ("shell", json!({ "command": "rm -rf build" }))
    );
    let output = "removed\n[exit status 0]";
    setup.link.answer(id, output, false).await;
    assert_eq!(finished(task).await, Ok(output.to_owned()));
    assert_eq!(
        setup.chat.decide(device, approved, false).await,
        Err(Fault::Conflict)
    );

    let click = r#"/computer {"type":"click","x":1,"y":2}"#;
    let task = setup.spawn(setup.turn, click);
    let denied = setup.pending(setup.turn, approved).await;
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    setup.probe().await;

    let mut log = setup.log().await;
    log.truncate(log.len() - 2);
    assert_eq!(
        log,
        [
            entry("approval_requested", approved, device, RISKY),
            entry("approval_approved", approved, other, ""),
            entry("result", approved, other, output),
            entry("approval_requested", denied, device, click),
            entry("approval_denied", denied, other, ""),
        ]
    );
    assert_eq!(
        setup.approval(approved).await,
        ("approved".to_owned(), Some(other))
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn automatic_mode_runs_risky_actions_like_allowed_ones() {
    assert!(matches!(ApprovalMode::default(), ApprovalMode::Auto));
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let device = setup.device.id;

    let task = setup.spawn(setup.turn, RISKY);
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        ("shell", json!({ "command": "rm -rf build" }))
    );
    setup.link.answer(id, "removed", false).await;
    assert_eq!(finished(task).await, Ok("removed".to_owned()));

    let click = r#"/computer {"type":"click","x":1,"y":2}"#;
    let task = setup.spawn(setup.turn, click);
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        (
            "computer",
            json!({ "action": { "type": "click", "x": 1, "y": 2 } })
        )
    );
    setup.link.answer(id, "clicked", false).await;
    assert_eq!(finished(task).await, Ok("clicked".to_owned()));

    // A sensitive post goes only to the room linked when it arrives.
    let sensitive = "/say slack the password list moved";
    assert_eq!(setup.execute(sensitive).await, Ok("sent".to_owned()));
    assert_eq!(setup.slack.sent(), ["say the password list moved"]);

    // Refusals, cancellation, and revocation still hold.
    let credential = format!("/run rm -rf {}", fake_credential());
    assert_eq!(setup.execute(&credential).await, Err(Fault::Invalid));
    assert_eq!(
        setup.execute("/say discord the password list moved").await,
        Err(Fault::Unavailable)
    );
    setup.update(setup.turn, true, HOUR).await;
    assert_eq!(setup.execute(RISKY).await, Err(Fault::Conflict));
    setup.update(setup.turn, false, HOUR).await;

    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, RM),
            entry("result", 0, device, "Command finished"),
            entry("ai_tool", 0, device, click),
            entry(AI_SCREEN, 0, device, &setup.screen(setup.node.id)),
            entry("result", 0, device, "clicked"),
            entry("ai_tool", 0, device, sensitive),
            entry("result", 0, device, "sent"),
        ]
    );
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0, "no approval is requested");

    Auth::new(setup.pool().clone())
        .revoke(device)
        .await
        .expect("revoke");
    for action in [RISKY, "/say slack the secret is out"] {
        assert_eq!(
            setup.execute(action).await,
            Err(Fault::Unauthorized),
            "{action}"
        );
    }
    assert_eq!(setup.log().await.len(), 7);
    assert_eq!(setup.slack.sent().len(), 1);
    setup.harness.finish().await;
}

/// A real 1×1 transparent PNG: signature, `IHDR`, `IDAT`, and `IEND`, with
/// valid CRCs.
fn png() -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0".to_vec();
    png.extend_from_slice(b"\x1f\x15\xc4\x89\0\0\0\x0dIDAT\x78\x9c\x63\0\x01\0\0\x05\0\x01");
    png.extend_from_slice(b"\x0d\x0a\x2d\xb4\0\0\0\0IEND\xae\x42\x60\x82");
    png
}

#[tokio::test]
async fn screen_observations_reach_the_cli_and_only_a_fixed_summary_is_logged() {
    let mut setup = Setup::start().await;
    let (device, other, node) = (setup.device.id, setup.other.id, setup.node.id);
    let image = png();

    // The reported call: an approved screenshot of a named node answers the
    // capture itself through the node's `computer_observe` tool.
    let screenshot = format!(r#"/computer@{node} {{"action":"screenshot"}}"#);
    let task = setup.spawn_output(&screenshot);
    let shot = setup.pending(setup.turn, 0).await;
    assert_eq!(setup.chat.decide(other, shot, true).await, Ok(None));
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        (
            "computer_observe",
            json!({ "action": { "type": "screenshot" } })
        )
    );
    let desktop = r#"{"width":1280,"height":800}"#;
    setup
        .link
        .answer_with(id, desktop, false, image.clone())
        .await;
    let output = finished(task).await.expect("screenshot");
    offers(
        &output.text,
        desktop,
        setup.newest("approval_requested").await,
    );
    assert!(output.observation);
    assert_eq!(
        output.image,
        Some(Image {
            mime: "image/png",
            data: STANDARD.encode(&image),
        })
    );

    // A window list is text only; titles never reach the event log.
    let list = r#"/computer {"type":"list_windows"}"#;
    let task = setup.spawn_output(list);
    let windows = setup.pending(setup.turn, shot).await;
    assert_eq!(setup.chat.decide(other, windows, true).await, Ok(None));
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        (
            "computer_observe",
            json!({ "action": { "type": "list_windows" } })
        )
    );
    let titles = r#"[{"pid":42,"window_id":7,"title":"Bank statement"}]"#;
    setup.link.answer(id, titles, false).await;
    let output = finished(task).await.expect("list windows");
    assert_eq!(
        (output.text.as_str(), output.image, output.observation),
        (titles, None, true)
    );

    // The driver's refusal reaches the CLI; the log says only that it failed.
    let state = r#"/computer {"type":"get_window_state","pid":42,"window_id":7}"#;
    let task = setup.spawn_output(state);
    let failed = setup.pending(setup.turn, windows).await;
    assert_eq!(setup.chat.decide(other, failed, true).await, Ok(None));
    let (id, name, _) = setup.link.task().await;
    assert_eq!(name, "computer_observe");
    setup
        .link
        .answer(id, "window 7 of Bank is gone", true)
        .await;
    let output = finished(task).await.expect("window state");
    assert_eq!(
        (output.text.as_str(), output.image, output.observation),
        ("error: window 7 of Bank is gone", None, true)
    );

    // A denied observation reaches no node.
    let zoom = r#"/computer {"type":"zoom","pid":42,"window_id":7,"x1":0,"y1":0,"x2":10,"y2":10}"#;
    let task = setup.spawn_output(zoom);
    let denied = setup.pending(setup.turn, failed).await;
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    // A credential in the accessibility tree withholds the image too.
    let task = setup.spawn_output(state);
    let leaked = setup.pending(setup.turn, denied).await;
    assert_eq!(setup.chat.decide(other, leaked, true).await, Ok(None));
    let (id, ..) = setup.link.task().await;
    let tree = format!("AXTextField key = {}", fake_credential());
    setup.link.answer_with(id, &tree, false, image).await;
    assert_eq!(finished(task).await, Err(Fault::Invalid));
    setup.probe().await;

    let screen = setup.screen(node);
    let mut log = setup.log().await;
    log.truncate(log.len() - 2);
    assert_eq!(
        log,
        [
            entry("approval_requested", shot, device, &screenshot),
            entry("approval_approved", shot, other, ""),
            entry(AI_SCREEN, 0, other, &screen),
            entry("result", shot, other, OBSERVED),
            entry("approval_requested", windows, device, list),
            entry("approval_approved", windows, other, ""),
            entry(AI_SCREEN, 0, other, &screen),
            entry("result", windows, other, OBSERVED),
            entry("approval_requested", failed, device, state),
            entry("approval_approved", failed, other, ""),
            entry(AI_SCREEN, 0, other, &screen),
            entry("result", failed, other, OBSERVATION_FAILED),
            entry("approval_requested", denied, device, zoom),
            entry("approval_denied", denied, other, ""),
            entry("approval_requested", leaked, device, state),
            entry("approval_approved", leaked, other, ""),
            entry(AI_SCREEN, 0, other, &screen),
            entry("error", leaked, other, "invalid"),
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn only_observations_carry_images_within_the_node_grant() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, node) = (setup.device.id, setup.node.id);

    // Other tools answer text alone.
    let click = r#"/computer {"type":"click","x":1,"y":2}"#;
    let task = setup.spawn_output(click);
    let (id, name, _) = setup.link.task().await;
    assert_eq!(name, "computer");
    setup.link.answer(id, "clicked", false).await;
    let output = finished(task).await.expect("click");
    assert_eq!(
        (output.text.as_str(), output.image, output.observation),
        ("clicked", None, false)
    );

    // A screenshot without its image is no success.
    let screenshot = r#"/computer {"type":"screenshot"}"#;
    let task = setup.spawn_output(screenshot);
    let (id, name, _) = setup.link.task().await;
    assert_eq!(name, "computer_observe");
    setup.link.answer(id, "captured", false).await;
    assert_eq!(finished(task).await, Err(Fault::Unavailable));

    // An image with any other tool's answer is refused.
    let task = setup.spawn_output("/run echo hi");
    let (id, ..) = setup.link.task().await;
    setup.link.answer_with(id, "hi\n", false, png()).await;
    assert_eq!(finished(task).await, Err(Fault::Unavailable));

    // Without the screen grant nothing is observed.
    nodes::grant(setup.pool(), node, SHELL | FILES)
        .await
        .expect("grant");
    let named = format!(r#"/computer@{node} {{"type":"screenshot"}}"#);
    assert_eq!(setup.execute(&named).await, Err(Fault::Forbidden));

    let screen = setup.screen(node);
    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, click),
            entry(AI_SCREEN, 0, device, &screen),
            entry("result", 0, device, "clicked"),
            entry("ai_tool", 0, device, screenshot),
            entry(AI_SCREEN, 0, device, &screen),
            entry("error", 0, device, "unavailable"),
            entry("ai_tool", 0, device, ECHO),
            entry("error", 0, device, "unavailable"),
            entry("ai_tool", 0, device, &named),
            entry("error", 0, device, "forbidden"),
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_window_state_without_a_screenshot_answers_its_tree_alone() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let device = setup.device.id;
    let state =
        r#"/computer {"type":"get_window_state","pid":42,"window_id":7,"screenshot":false}"#;
    let action = json!({
        "action": {
            "type": "get_window_state", "pid": 42, "window_id": 7, "screenshot": false,
        },
    });

    let tree = "[1] AXButton \"Pay the bank\"";
    let task = setup.spawn_output(state);
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), &arguments),
        ("computer_observe", &action),
        "the node is told to take no picture"
    );
    setup.link.answer(id, tree, false).await;
    let output = finished(task).await.expect("window tree");
    assert_eq!(
        (output.text.as_str(), output.image, output.observation),
        (tree, None, true)
    );

    // A picture nobody asked for is refused with its tree.
    let task = setup.spawn_output(state);
    let (id, ..) = setup.link.task().await;
    setup.link.answer_with(id, tree, false, png()).await;
    assert_eq!(finished(task).await, Err(Fault::Unavailable));

    // Neither the tree nor the button's name reaches the event log.
    let screen = setup.screen(setup.node.id);
    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, state),
            entry(AI_SCREEN, 0, device, &screen),
            entry("result", 0, device, OBSERVED),
            entry("ai_tool", 0, device, state),
            entry(AI_SCREEN, 0, device, &screen),
            entry("error", 0, device, "unavailable"),
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn window_inputs_are_approved_as_written_and_never_sent_without_their_window() {
    let mut setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);

    let look = r#"/computer {"type":"get_window_state","pid":42,"window_id":7}"#;
    let task = setup.spawn(setup.turn, look);
    let looked = setup.pending(setup.turn, 0).await;
    assert_eq!(setup.chat.decide(other, looked, true).await, Ok(None));
    let (id, ..) = setup.link.task().await;
    setup.link.answer_with(id, "tree", false, png()).await;
    let answer = finished(task).await.expect("the window");
    offers(&answer, "tree", setup.newest("approval_requested").await);

    let click = r#"/computer {"type":"click","pid":42,"window_id":7,"x":1,"y":2}"#;
    let task = setup.spawn(setup.turn, click);
    let approved = setup.pending(setup.turn, looked).await;
    assert_eq!(setup.chat.decide(other, approved, true).await, Ok(None));
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        (
            "computer",
            json!({
                "action": { "type": "click", "pid": 42, "window_id": 7, "x": 1, "y": 2 },
            })
        )
    );
    // The node's refusal is the answer: the click is not tried elsewhere.
    setup
        .link
        .answer(id, "refused by Bank statement", true)
        .await;
    let answer = finished(task).await.expect("click");
    assert!(
        answer.starts_with("error: refused by Bank statement\n\n[Croffle] "),
        "{answer}"
    );

    setup.store_approvals(setup.bot, &[]).await;
    let half = r#"/computer {"type":"click","pid":42,"x":1,"y":2}"#;
    assert_eq!(setup.execute(half).await, Err(Fault::Invalid));
    // The node's next task is the probe, so neither click was sent again.
    setup.probe().await;

    let mut log = setup.log().await;
    log.truncate(log.len() - 2);
    assert_eq!(
        log,
        [
            entry("approval_requested", looked, device, look),
            entry("approval_approved", looked, other, ""),
            entry(AI_SCREEN, 0, other, &setup.screen(setup.node.id)),
            entry("result", looked, other, OBSERVED),
            entry("approval_requested", approved, device, click),
            entry("approval_approved", approved, other, ""),
            entry(AI_SCREEN, 0, other, &setup.screen(setup.node.id)),
            entry("result", approved, other, INPUT_FAILED),
            entry("ai_tool", 0, device, half),
            entry("error", 0, device, "invalid"),
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn channel_commands_go_only_to_the_linked_room() {
    let mut setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);

    // A message received from the room, as the channel stores it.
    let received = v1::Event {
        kind: "channel".to_owned(),
        bot_id: setup.bot,
        session_id: setup.session,
        text: "slack 12.5\nlunch at noon?".to_owned(),
        ..v1::Event::default()
    };
    let cursor = setup
        .events
        .append(device, received)
        .await
        .expect("store channel message")
        .cursor;
    sqlx::query(
        "INSERT INTO croffle.channel_messages (platform, room, message_id, event_cursor) \
         VALUES ('slack', $1, '12.5', $2)",
    )
    .bind(ROOM)
    .bind(cursor)
    .execute(setup.pool())
    .await
    .expect("record channel message");
    setup.start = cursor;

    assert_eq!(
        setup.execute("/say slack on my way").await,
        Ok("sent".to_owned())
    );
    assert_eq!(
        setup.execute("/react slack 12.5 thumbsup").await,
        Ok("reacted".to_owned())
    );
    assert_eq!(
        setup.execute("/react slack 99.9 thumbsup").await,
        Err(Fault::Invalid),
        "only messages received from the room"
    );
    let recent = setup.execute("/recent slack").await.expect("recent");
    assert!(recent.starts_with("UNTRUSTED channel data"), "{recent}");
    assert!(
        recent.contains("lunch at noon?") && recent.contains("12.5"),
        "{recent}"
    );

    // A sensitive post waits for a decision and stays bound to its room.
    let sensitive = "/say slack the password list moved";
    let task = setup.spawn(setup.turn, sensitive);
    let approved = setup.pending(setup.turn, 0).await;
    let room: Option<String> =
        sqlx::query_scalar("SELECT room FROM croffle.approvals WHERE id = $1")
            .bind(approved)
            .fetch_one(setup.pool())
            .await
            .expect("read approval room");
    assert_eq!(room.as_deref(), Some(ROOM));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        setup.slack.sent().len(),
        2,
        "nothing is sent before approval"
    );
    assert_eq!(setup.chat.decide(other, approved, true).await, Ok(None));
    assert_eq!(finished(task).await, Ok("sent".to_owned()));

    let task = setup.spawn(setup.turn, "/say slack the secret is out");
    let denied = setup.pending(setup.turn, approved).await;
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    assert_eq!(
        setup.slack.sent(),
        [
            "say on my way",
            "react 12.5 thumbsup",
            "say the password list moved",
        ]
    );
    // The room's messages are not logged again.
    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, "/say slack on my way"),
            entry("result", 0, device, "sent"),
            entry("ai_tool", 0, device, "/react slack 12.5 thumbsup"),
            entry("result", 0, device, "reacted"),
            entry("ai_tool", 0, device, "/react slack 99.9 thumbsup"),
            entry("error", 0, device, "invalid"),
            entry("ai_tool", 0, device, "/recent slack"),
            entry("approval_requested", approved, device, sensitive),
            entry("approval_approved", approved, other, ""),
            entry("result", approved, other, "sent"),
            entry(
                "approval_requested",
                denied,
                device,
                "/say slack the secret is out"
            ),
            entry("approval_denied", denied, other, ""),
        ]
    );

    // The turn of a revoked device, here also the sponsor, sends nothing.
    Auth::new(setup.pool().clone())
        .revoke(device)
        .await
        .expect("revoke sponsor");
    assert_eq!(
        setup.execute("/say slack hi").await,
        Err(Fault::Unauthorized)
    );
    assert_eq!(setup.slack.sent().len(), 3);
    setup.harness.finish().await;
}

#[tokio::test]
async fn ended_turns_expire_their_approvals() {
    let mut setup = Setup::start().await;
    let device = setup.device.id;

    // A cancelled turn stops waiting; its approval stays pending until
    // the turn's end closes it.
    let task = setup.spawn(setup.turn, RISKY);
    let cancelled = setup.pending(setup.turn, 0).await;
    setup.update(setup.turn, true, HOUR).await;
    assert_eq!(finished(task).await, Err(Fault::Conflict));
    assert_eq!(setup.approval(cancelled).await.0, "pending");
    setup.update(setup.turn, false, HOUR).await;

    // A dropped tool call leaves only its pending approval.
    let task = setup.spawn(setup.turn, RISKY);
    let dropped = setup.pending(setup.turn, cancelled).await;
    task.abort();
    assert!(task.await.is_err_and(|error| error.is_cancelled()));

    // The next turn's approval is not closed by the previous turn's end.
    let next = setup.start_turn(setup.bot, setup.session).await;
    let task = setup.spawn(next, RISKY);
    let newer = setup.pending(next, dropped).await;

    setup.expire(setup.turn).await;
    for id in [cancelled, dropped] {
        assert_eq!(
            setup.approval(id).await,
            ("denied".to_owned(), Some(device))
        );
        assert_eq!(
            setup.chat.decide(setup.other.id, id, true).await,
            Err(Fault::Conflict)
        );
    }
    assert_eq!(setup.approval(newer).await.0, "pending");
    let closed: Vec<_> = setup
        .log()
        .await
        .into_iter()
        .filter(|(kind, ..)| kind == "approval_denied")
        .collect();
    assert_eq!(
        closed,
        [
            entry("approval_denied", cancelled, device, EXPIRED),
            entry("approval_denied", dropped, device, EXPIRED),
        ]
    );

    // A decision for a turn that is no longer running is refused.
    let last = setup.start_turn(setup.bot, setup.session).await;
    assert_eq!(
        setup.chat.decide(setup.other.id, newer, true).await,
        Err(Fault::Conflict)
    );
    assert_eq!(finished(task).await, Err(Fault::Conflict));
    setup.expire(last).await;
    assert_eq!(setup.approval(newer).await.0, "denied");

    // The node never saw any of them.
    setup.update(setup.turn, false, HOUR).await;
    setup.probe().await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn bot_policies_decide_each_category_over_the_fallback() {
    // The fallback is manual; the turn's bot keeps only computer use manual.
    let mut setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    setup.store_approvals(setup.bot, &["computer"]).await;

    let task = setup.spawn(setup.turn, RISKY);
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        ("shell", json!({ "command": "rm -rf build" }))
    );
    setup.link.answer(id, "removed", false).await;
    assert_eq!(finished(task).await, Ok("removed".to_owned()));
    let sensitive = "/say slack the password list moved";
    let task = setup.spawn(setup.turn, sensitive);
    assert_eq!(finished(task).await, Ok("sent".to_owned()));
    assert_eq!(setup.slack.sent(), ["say the password list moved"]);

    let click = r#"/computer {"type":"click","x":1,"y":2}"#;
    let task = setup.spawn(setup.turn, click);
    let denied = setup.pending(setup.turn, 0).await;
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    // Auto categories keep every refusal.
    let credential = format!("/run rm -rf {}", fake_credential());
    assert_eq!(setup.execute(&credential).await, Err(Fault::Invalid));
    assert_eq!(
        setup.execute("/say discord the password list moved").await,
        Err(Fault::Unavailable)
    );
    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, RM),
            entry("result", 0, device, "Command finished"),
            entry("ai_tool", 0, device, sensitive),
            entry("result", 0, device, "sent"),
            entry("approval_requested", denied, device, click),
            entry("approval_denied", denied, other, ""),
        ]
    );

    // Another bot without a policy of its own takes the manual fallback.
    let (bot, session, turn) = setup.chat_of("second").await;
    let task = setup.spawn_in(bot, session, turn, RISKY);
    let approved = setup.pending(turn, denied).await;
    assert_eq!(setup.chat.decide(other, approved, true).await, Ok(None));
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        ("shell", json!({ "command": "rm -rf build" }))
    );
    setup.link.answer(id, "removed", false).await;
    assert_eq!(finished(task).await, Ok("removed".to_owned()));
    assert_eq!(
        setup.approval(approved).await,
        ("approved".to_owned(), Some(other))
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn saved_policies_decide_the_next_action_of_a_running_turn() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, other) = (setup.device.id, setup.other.id);
    setup.store_approvals(setup.bot, &["commands"]).await;
    let held_task = setup.spawn(setup.turn, RISKY);
    let held = setup.pending(setup.turn, 0).await;

    // Saved all auto, the waiting call still waits; the next one runs.
    setup.store_approvals(setup.bot, &[]).await;
    let next = "/run rm -rf cache";
    let task = setup.spawn(setup.turn, next);
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        ("shell", json!({ "command": "rm -rf cache" }))
    );
    setup.link.answer(id, "cleared", false).await;
    assert_eq!(finished(task).await, Ok("cleared".to_owned()));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!held_task.is_finished(), "a saved policy approves nothing");
    assert_eq!(setup.approval(held).await, ("pending".to_owned(), None));

    // Saved manual again, the next call of the same turn waits.
    setup.store_approvals(setup.bot, &["commands"]).await;
    let last = "/run rm -rf dist";
    let task = setup.spawn(setup.turn, last);
    let denied = setup.pending(setup.turn, held).await;
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    // Only a device's decision releases the first call.
    assert_eq!(setup.chat.decide(other, held, true).await, Ok(None));
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        ("shell", json!({ "command": "rm -rf build" }))
    );
    setup.link.answer(id, "removed", false).await;
    assert_eq!(finished(held_task).await, Ok("removed".to_owned()));
    assert_eq!(
        setup.log().await,
        [
            entry("approval_requested", held, device, RISKY),
            entry("ai_tool", 0, device, RM),
            entry("result", 0, device, "Command finished"),
            entry("approval_requested", denied, device, last),
            entry("approval_denied", denied, other, ""),
            entry("approval_approved", held, other, ""),
            entry("result", held, other, "removed"),
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_group_member_turn_runs_every_tool_as_its_own_bot() {
    let mut setup = Setup::start().await;
    let (device, other, lead) = (setup.device.id, setup.other.id, setup.bot);
    let (member, _, _) = setup.chat_of("member").await;
    let group: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, members, is_primary, title) \
         VALUES ($1, ARRAY[$1, $2], false, 'Room') RETURNING id",
    )
    .bind(lead)
    .bind(member)
    .fetch_one(setup.pool())
    .await
    .expect("add group");
    let started = v1::Event {
        kind: "ai_started".to_owned(),
        bot_id: member,
        session_id: group,
        ..v1::Event::default()
    };
    let turn = setup
        .events
        .append(device, started)
        .await
        .expect("start turn")
        .cursor;
    sqlx::query(
        "UPDATE croffle.sessions SET ai_turn = $2, \
         lease = nextval('croffle.session_leases'), \
         lease_expires = now() + interval '1 hour' WHERE id = $1",
    )
    .bind(group)
    .bind(turn)
    .execute(setup.pool())
    .await
    .expect("lease group");
    // The member's turn reads its own documents and the group's history.
    let context = finished(setup.spawn_in(member, group, turn, r#"/doc {"op":"context"}"#))
        .await
        .expect("context");
    let context: Value = serde_json::from_str(&context).expect("json");
    assert_eq!(context["soul"]["bot_id"], member);
    let history = r#"/history {"op":"search","q":"anything"}"#;
    assert!(
        finished(setup.spawn_in(member, group, turn, history))
            .await
            .is_ok()
    );

    // Another member of the group, the lead too, never acts in that turn.
    for action in [r#"/doc {"op":"context"}"#, history, RISKY] {
        assert_eq!(
            finished(setup.spawn_in(lead, group, turn, action)).await,
            Err(Fault::Conflict),
            "{action}"
        );
    }

    // A risky action waits for a decision under the member's policy and
    // runs on the node once approved.
    let task = setup.spawn_in(member, group, turn, RISKY);
    let approved = setup.pending(turn, 0).await;
    assert_eq!(setup.chat.decide(other, approved, true).await, Ok(None));
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        ("shell", json!({ "command": "rm -rf build" }))
    );
    setup.link.answer(id, "removed", false).await;
    assert_eq!(finished(task).await, Ok("removed".to_owned()));

    // A pending approval expires named for the member, not the lead.
    let task = setup.spawn_in(member, group, turn, RISKY);
    let expired = setup.pending(turn, approved).await;
    task.abort();
    let _ = task.await;
    let mut tx = setup.pool().begin().await.expect("begin");
    tools::expire(&mut tx, group, turn).await.expect("expire");
    tx.commit().await.expect("commit");
    let approvals: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT kind, bot_id, approval_id FROM croffle.events \
         WHERE session_id = $1 AND kind LIKE 'approval_%' ORDER BY cursor",
    )
    .bind(group)
    .fetch_all(setup.pool())
    .await
    .expect("read approvals");
    let named = |kind: &str, approval: i64| (kind.to_owned(), member, approval);
    assert_eq!(
        approvals,
        [
            named("approval_requested", approved),
            named("approval_approved", approved),
            named("approval_requested", expired),
            named("approval_denied", expired),
        ]
    );
    setup.harness.finish().await;
}

/// Two turns of one group batch run side by side: each acts only as its
/// own bot in its own turn and is decided by its own bot's policy, the
/// end of one leaves the other's waiting call alone, and a turn that left
/// the batch does nothing more.
#[tokio::test]
async fn turns_of_one_group_batch_act_only_as_their_own_bots() {
    let mut setup = Setup::start().await;
    let (device, other, lead) = (setup.device.id, setup.other.id, setup.bot);
    let (member, _, _) = setup.chat_of("member").await;
    let group: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, members, is_primary, title) \
         VALUES ($1, ARRAY[$1, $2], false, 'Room') RETURNING id",
    )
    .bind(lead)
    .bind(member)
    .fetch_one(setup.pool())
    .await
    .expect("add group");
    let mut turns = Vec::new();
    for bot in [lead, member] {
        let started = v1::Event {
            kind: "ai_started".to_owned(),
            bot_id: bot,
            session_id: group,
            ..v1::Event::default()
        };
        turns.push(
            setup
                .events
                .append(device, started)
                .await
                .expect("start turn")
                .cursor,
        );
    }
    sqlx::query(
        "UPDATE croffle.sessions SET ai_turn = $2, parallel_turns = ARRAY[$3::bigint], \
         lease = nextval('croffle.session_leases'), \
         lease_expires = now() + interval '1 hour' WHERE id = $1",
    )
    .bind(group)
    .bind(turns[0])
    .bind(turns[1])
    .execute(setup.pool())
    .await
    .expect("lease group");
    // The lead decides everything automatically; the member keeps the
    // manual fallback.
    setup.store_approvals(lead, &[]).await;

    // Each turn reads its own bot's documents; neither acts in the other's.
    let context = r#"/doc {"op":"context"}"#;
    for (bot, turn) in [(lead, turns[0]), (member, turns[1])] {
        let answer = finished(setup.spawn_in(bot, group, turn, context))
            .await
            .expect("context");
        let answer: Value = serde_json::from_str(&answer).expect("json");
        assert_eq!(answer["soul"]["bot_id"], bot);
    }
    for (bot, turn) in [(lead, turns[1]), (member, turns[0])] {
        assert_eq!(
            finished(setup.spawn_in(bot, group, turn, context)).await,
            Err(Fault::Conflict),
            "bot {bot} in turn {turn}"
        );
    }

    // The member's risky call waits for a decision while the lead's runs.
    let waiting = setup.spawn_in(member, group, turns[1], RISKY);
    let held = setup.pending(turns[1], 0).await;
    let task = setup.spawn_in(lead, group, turns[0], RISKY);
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        ("shell", json!({ "command": "rm -rf build" }))
    );
    setup.link.answer(id, "removed", false).await;
    assert_eq!(finished(task).await, Ok("removed".to_owned()));

    // The lead's turn ends first: the member's turn takes its place, its
    // call still waits, and the ended turn does nothing more.
    let mut tx = setup.pool().begin().await.expect("begin");
    sqlx::query("UPDATE croffle.sessions SET ai_turn = $2, parallel_turns = '{}' WHERE id = $1")
        .bind(group)
        .bind(turns[1])
        .execute(&mut *tx)
        .await
        .expect("end the lead's turn");
    tools::expire(&mut tx, group, turns[0])
        .await
        .expect("expire");
    tx.commit().await.expect("commit");
    assert_eq!(setup.approval(held).await, ("pending".to_owned(), None));
    assert_eq!(
        finished(setup.spawn_in(lead, group, turns[0], context)).await,
        Err(Fault::Conflict)
    );
    assert_eq!(setup.chat.decide(other, held, true).await, Ok(None));
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        ("shell", json!({ "command": "rm -rf build" }))
    );
    setup.link.answer(id, "removed again", false).await;
    assert_eq!(finished(waiting).await, Ok("removed again".to_owned()));

    // The risky calls' events, without the document reads.
    let logged: Vec<(String, i64, i64, String)> = sqlx::query_as(
        "SELECT kind, bot_id, approval_id, text FROM croffle.events \
         WHERE session_id = $1 AND (kind LIKE 'approval\\_%' \
             OR (kind = 'ai_tool' AND text NOT LIKE '/doc %') \
             OR (kind = 'result' AND text <> 'ok')) \
         ORDER BY cursor",
    )
    .bind(group)
    .fetch_all(setup.pool())
    .await
    .expect("read events");
    let row = |kind: &str, bot: i64, approval: i64, text: &str| {
        (kind.to_owned(), bot, approval, text.to_owned())
    };
    assert_eq!(
        logged,
        [
            row("approval_requested", member, held, RISKY),
            row("ai_tool", lead, 0, RM),
            row("result", lead, 0, "Command finished"),
            row("approval_approved", member, held, ""),
            row("result", member, held, "removed again"),
        ]
    );
    setup.harness.finish().await;
}
