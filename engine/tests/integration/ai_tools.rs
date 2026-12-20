//! The `croffle` tool of AI turns against a real node link and a mock
//! linked channel: allowed actions dispatch to the node or the linked room
//! and are logged, risky ones wait for a device's decision, `/recent`
//! answers the room's messages without logging them again, refused calls
//! store and dispatch nothing, and ended turns close their pending
//! approvals. In the default automatic approval mode risky actions run
//! like allowed ones, without approval rows or events, and keep every
//! other boundary.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use croffle_engine::Fault;
use croffle_engine::ai::Ai;
use croffle_engine::ai::tools::{self, Context, EXPIRED};
use croffle_engine::auth::{Auth, Credentials, Kind};
use croffle_engine::channels::{Adapter, Channels, Command, Sink};
use croffle_engine::chat::Chat;
use croffle_engine::config::ApprovalMode;
use croffle_engine::events::Events;
use croffle_engine::http::{AppState, router};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::node_wire::{FILES, Frame, SCREEN, SHELL, decode, encode};
use croffle_engine::nodes::{self, Hub};
use croffle_proto::v1;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpStream;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::support::{Harness, TestDb, TestServer};

/// Longest wait for one frame or state change.
const WAIT: Duration = Duration::from_secs(15);
const RISKY: &str = "/run rm -rf build";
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
    hub: Hub,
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
    /// Last cursor before the turn's tool calls.
    start: i64,
}

impl Setup {
    /// A setup whose risky actions wait for a device's decision.
    async fn start() -> Self {
        Self::start_in(ApprovalMode::Manual).await
    }

    async fn start_in(mode: ApprovalMode) -> Self {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        croffle_engine::db::migrate(&pool)
            .await
            .expect("migrate test database");
        let state = AppState::new(pool.clone()).with_approval_mode(mode);
        let hub = state.nodes().clone();
        let server = TestServer::serve(router(state), IngressPolicy::default()).await;
        let harness = Harness { db, pool, server };
        let pool = harness.pool.clone();

        let events = Events::new(pool.clone());
        let ai = Ai::new(std::env::temp_dir().join("croffle-ai-unused"));
        let chat =
            Chat::new(pool.clone(), events.clone(), ai, hub.clone()).with_approval_mode(mode);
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
            hub,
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
            start: turn,
        }
    }

    fn pool(&self) -> &PgPool {
        &self.harness.pool
    }

    fn context(&self) -> Context<'_> {
        Context {
            pool: self.pool(),
            events: &self.events,
            nodes: &self.hub,
            channels: &self.channels,
            device: self.device.id,
            session: self.session,
            bot: self.bot,
            turn: self.turn,
            approval_mode: self.mode,
        }
    }

    async fn execute(&self, action: &str) -> Result<String, Fault> {
        tools::execute(&self.context(), action).await
    }

    /// Runs a tool call of turn `turn` in the background.
    fn spawn(&self, turn: i64, action: &str) -> JoinHandle<Result<String, Fault>> {
        let (pool, events, hub) = (self.pool().clone(), self.events.clone(), self.hub.clone());
        let channels = self.channels.clone();
        let (device, session, bot) = (self.device.id, self.session, self.bot);
        let approval_mode = self.mode;
        let action = action.to_owned();
        tokio::spawn(async move {
            let context = Context {
                pool: &pool,
                events: &events,
                nodes: &hub,
                channels: &channels,
                device,
                session,
                bot,
                turn,
                approval_mode,
            };
            tools::execute(&context, &action).await
        })
    }

    /// Events of the session after the turn started: kind, approval ID,
    /// actor, and text.
    async fn log(&self) -> Vec<(String, i64, i64, String)> {
        let mut log = Vec::new();
        let mut after = self.start;
        loop {
            let page = self.events.page(after).await.expect("read events");
            let Some(last) = page.last() else {
                return log;
            };
            after = last.cursor;
            log.extend(
                page.into_iter()
                    .filter(|event| event.session_id == self.session)
                    .map(|event| (event.kind, event.approval_id, event.actor_id, event.text)),
            );
        }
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

async fn pair(pool: &PgPool, kind: Kind, host: u8) -> Credentials {
    let auth = Auth::new(pool.clone());
    let token = auth.issue(kind).await.expect("issue pairing token");
    auth.redeem(&token, kind, IpAddr::from([127, 0, 0, host]))
        .await
        .expect("redeem pairing token")
}

async fn finished(task: JoinHandle<Result<String, Fault>>) -> Result<String, Fault> {
    tokio::time::timeout(WAIT, task)
        .await
        .expect("tool call ends in time")
        .expect("tool call task")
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
struct Node(Ws);

impl Node {
    async fn connect(addr: SocketAddr, key: &str) -> Self {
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
    async fn task(&mut self) -> (u64, String, Value) {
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

    async fn answer(&mut self, id: u64, text: &str, is_error: bool) {
        let reply = json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "content": [{ "type": "text", "text": text }], "isError": is_error },
        });
        self.send(Frame {
            kind: "result".to_owned(),
            id,
            text: reply.to_string(),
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
            entry("ai_tool", 0, device, "/run echo hi"),
            entry("result", 0, device, "hi\n"),
            entry("ai_tool", 0, device, &read),
            entry("result", 0, device, "error: missing"),
            entry("ai_tool", 0, device, &unknown),
            entry("error", 0, device, "invalid"),
        ]
    );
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
        for action in ["/run ls", RISKY, "/say slack hi", "/recent slack"] {
            assert_eq!(
                tools::execute(&context, action).await,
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
    setup.link.answer(id, "removed", false).await;
    assert_eq!(finished(task).await, Ok("removed".to_owned()));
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
            entry("result", approved, other, "removed"),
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
            entry("ai_tool", 0, device, RISKY),
            entry("result", 0, device, "removed"),
            entry("ai_tool", 0, device, click),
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
    assert_eq!(setup.log().await.len(), 6);
    assert_eq!(setup.slack.sent().len(), 1);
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
    let next = setup.turn + 1_000;
    setup.update(next, false, HOUR).await;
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
    setup.update(next + 1, false, HOUR).await;
    assert_eq!(
        setup.chat.decide(setup.other.id, newer, true).await,
        Err(Fault::Conflict)
    );
    assert_eq!(finished(task).await, Err(Fault::Conflict));
    setup.expire(next + 1).await;
    assert_eq!(setup.approval(newer).await.0, "denied");

    // The node never saw any of them.
    setup.update(setup.turn, false, HOUR).await;
    setup.probe().await;
    setup.harness.finish().await;
}
