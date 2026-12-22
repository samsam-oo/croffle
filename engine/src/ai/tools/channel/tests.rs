//! `/slack` and `/skill` calls of a bot's turn against a database of their
//! own and a loopback Slack, through [`tools::execute`] as a CLI's call
//! takes it: what a grant allows is posted once, and everything else posts
//! nothing.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Uri, header};
use axum::response::IntoResponse;
use croffle_proto::v1;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use url::Url;

use crate::ai::tools::{self, Context, Focus, skill};
use crate::channels::commands::{self, Operation};
use crate::channels::registry::{self, Connection, Secrets};
use crate::channels::slack::TEST_API;
use crate::channels::testing::Database;
use crate::channels::{Adapter, Channels, Command, Sink};
use crate::config::ApprovalMode;
use crate::http::AppState;
use crate::ingress::IngressPolicy;
use crate::{Fault, server};

const ROOM: &str = "C0TESTROOM";
const OTHER_ROOM: &str = "C0TESTELSE";
const TOKEN: &str = "xoxb-fake";
const MESSAGE: &str = "1700000000.000100";
/// The ID the mock gives every new message.
const POSTED: &str = "1700000000.000200";
/// Waits for approval in manual mode, but is no credential.
const SENSITIVE: &str = "the password is changed on Friday";
const WAIT: Duration = Duration::from_secs(20);

/// The method and body of each call the mock got.
type Calls = Arc<Mutex<Vec<(String, Value)>>>;

async fn answer(
    State(calls): State<Calls>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let bearer = format!("Bearer {TOKEN}");
    let known = headers
        .get(header::AUTHORIZATION)
        .is_some_and(|value| value == bearer.as_str());
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let reply = if known {
        json!({"ok": true, "channel": body["channel"], "ts": POSTED})
    } else {
        json!({"ok": false, "error": "invalid_auth"})
    };
    let method = uri.path().trim_start_matches("/api/").to_owned();
    calls.lock().expect("calls").push((method, body));
    let json = [(header::CONTENT_TYPE, "application/json")];
    (json, reply.to_string())
}

#[derive(Clone, Copy)]
struct Turn {
    bot: i64,
    session: i64,
    cursor: i64,
}

struct Engine {
    database: Database,
    state: AppState,
    device: i64,
    other: i64,
    api: Url,
    calls: Calls,
}

impl Engine {
    async fn start() -> Self {
        let database = Database::create().await;
        let calls = Calls::default();
        let app = Router::new().fallback(answer).with_state(calls.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let api = format!("http://{}/api/", listener.local_addr().expect("address"));
        let policy = IngressPolicy::default();
        tokio::spawn(server::serve(listener, app, policy, std::future::pending()));
        Self {
            state: AppState::new(database.pool.clone()),
            device: database.pair().await,
            other: database.pair().await,
            api: Url::parse(&api).expect("URL"),
            calls,
            database,
        }
    }

    /// A new bot in a running turn that a schedule started.
    async fn bot(&self, name: &str) -> Turn {
        let chat = &self.state.chat;
        let session = chat.create(self.device, name).await.expect("add a bot");
        let bot = chat.session_bot(self.device, session).await.expect("bot");
        let event = |kind: &str, text: String| v1::Event {
            kind: kind.to_owned(),
            bot_id: bot,
            session_id: session,
            text,
            ..v1::Event::default()
        };
        let events = &self.state.events;
        let scheduled = event("scheduled", "Greet the channel".to_owned());
        let cause = events.append(self.device, scheduled).await.expect("event");
        let started = event("ai_started", cause.cursor.to_string());
        let cursor = events.append(self.device, started).await.expect("event");
        let cursor = cursor.cursor;
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = $2, cancel_requested = false, \
             lease = nextval('croffle.session_leases'), \
             lease_expires = now() + interval '1 hour' WHERE id = $1",
        )
        .bind(session)
        .bind(cursor)
        .execute(&self.database.pool)
        .await
        .expect("start the turn");
        Turn {
            bot,
            session,
            cursor,
        }
    }

    /// A connection to [`ROOM`] of `owner` as platform bot `identity`.
    async fn connect(&self, identity: &str, owner: i64, grants: Value) -> Connection {
        let config = json!({
            "name": identity, "provider": "slack", "owner": owner, "enabled": true,
            "rooms": [ROOM], "grants": grants,
        });
        let secrets = Secrets {
            token: TOKEN.to_owned(),
            app_token: "xapp-fake".to_owned(),
        };
        let config = serde_json::from_value(config).expect("a configuration");
        registry::insert(&self.database.pool, self.device, config, secrets, identity)
            .await
            .expect("add a connection")
    }

    /// Changes `c` as Settings does.
    async fn change(&self, c: &Connection, change: impl FnOnce(&mut registry::Config)) {
        let mut config = c.config.clone();
        change(&mut config);
        let (id, revision) = (Some(c.id.as_str()), Some(c.revision));
        registry::save(&self.database.pool, self.device, id, revision, config, None)
            .await
            .expect("change the connection");
    }

    /// Starts `action` in `turn`, whose bot has no approval policy of its
    /// own, under `mode`.
    fn spawn(&self, turn: Turn, mode: ApprovalMode, action: String) -> Call {
        let state = self.state.clone();
        let device = self.device;
        Call(tokio::spawn(TEST_API.scope(self.api.clone(), async move {
            let context = Context {
                pool: &state.pool,
                events: &state.events,
                nodes: &state.nodes,
                channels: &state.channels,
                device,
                session: turn.session,
                bot: turn.bot,
                turn: turn.cursor,
                approval_mode: mode,
                calls: None,
            };
            let output = tools::execute(&context, &Focus::default(), &action).await?;
            Ok(output.text)
        })))
    }

    async fn call(&self, turn: Turn, verb: &str, request: Value) -> Result<Value, Fault> {
        self.spawn(turn, ApprovalMode::Auto, format!("{verb} {request}"))
            .json()
            .await
    }

    async fn slack(&self, turn: Turn, request: Value) -> Result<Value, Fault> {
        self.call(turn, "/slack", request).await
    }

    /// The calls the mock got since the last look.
    fn calls(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut *self.calls.lock().expect("calls"))
    }

    /// The approval `turn` waits for: its ID and text.
    async fn approval(&self, turn: Turn) -> (i64, String) {
        let pending = async {
            loop {
                let pending: Option<(i64, String)> = sqlx::query_as(
                    "SELECT id, action FROM croffle.approvals \
                     WHERE ai_turn = $1 AND state = 'pending'",
                )
                .bind(turn.cursor)
                .fetch_optional(&self.database.pool)
                .await
                .expect("read approvals");
                if let Some(pending) = pending {
                    return pending;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(WAIT, pending)
            .await
            .expect("an approval is asked for in time")
    }

    async fn decide(&self, approval: i64, approve: bool) {
        let decided = self.state.chat.decide(self.other, approval, approve).await;
        assert_eq!(decided, Ok(None));
    }

    /// Kind and text of the session's events from the turn's start on.
    async fn log(&self, turn: Turn) -> Vec<(String, String)> {
        sqlx::query_as(
            "SELECT kind, text FROM croffle.events \
             WHERE session_id = $1 AND cursor > $2 ORDER BY cursor",
        )
        .bind(turn.session)
        .bind(turn.cursor)
        .fetch_all(&self.database.pool)
        .await
        .expect("read events")
    }

    async fn finish(self) {
        self.database.drop().await;
    }
}

/// A running tool call.
struct Call(JoinHandle<Result<String, Fault>>);

impl Call {
    async fn ended(self) -> Result<String, Fault> {
        tokio::time::timeout(WAIT, self.0)
            .await
            .expect("the call ends in time")
            .expect("the call does not panic")
    }

    async fn json(self) -> Result<Value, Fault> {
        self.ended()
            .await
            .map(|text| serde_json::from_str(&text).expect("a JSON answer"))
    }
}

fn send(text: &str) -> Value {
    json!({"op": "send", "channel": ROOM, "text": text})
}

fn event(kind: &str, text: &str) -> (String, String) {
    (kind.to_owned(), text.to_owned())
}

#[tokio::test]
async fn a_granted_bot_posts_replies_and_reacts_from_a_scheduled_turn() {
    let engine = Engine::start().await;
    let owner = engine.bot("Owner").await;
    let guest = engine.bot("Guest").await;
    let grants = json!([{"bot": guest.bot, "send": true, "react": true}]);
    let c = engine.connect("U0TESTBOT", owner.bot, grants).await;

    let listed = engine.slack(guest, json!({"op": "connections"})).await;
    let listed = listed.expect("connections");
    let shown = json!({
        "id": c.id, "name": "U0TESTBOT", "send": true, "react": true, "read": false,
    });
    assert_eq!(listed, json!({ "connections": [shown] }));
    let rooms = engine.slack(guest, json!({"op": "channels"})).await;
    let room = json!({"connection_id": c.id, "channel": ROOM});
    assert_eq!(rooms, Ok(json!({ "channels": [room] })));

    let posted = Ok(json!({ "message": POSTED }));
    assert_eq!(engine.slack(guest, send("good morning")).await, posted);
    let reply = json!({
        "op": "reply", "channel": ROOM, "message": MESSAGE, "thread": MESSAGE, "text": "done",
    });
    assert_eq!(engine.slack(guest, reply).await, posted);
    let react = json!({"op": "react", "channel": ROOM, "message": MESSAGE, "emoji": "eyes"});
    let reacted = engine.slack(guest, react).await;
    assert_eq!(reacted, Ok(json!({ "ok": true })));

    let calls = engine.calls();
    let methods: Vec<&str> = calls.iter().map(|(method, _)| method.as_str()).collect();
    assert_eq!(
        methods,
        ["chat.postMessage", "chat.postMessage", "reactions.add"]
    );
    assert!(calls.iter().all(|(_, body)| body["channel"] == ROOM));
    assert_eq!(calls[0].1["text"], "good morning");
    assert_eq!(calls[0].1["thread_ts"], Value::Null);
    assert_eq!(calls[1].1["text"], "done");
    assert_eq!(calls[1].1["thread_ts"], MESSAGE);

    // What was posted stays out of the event log.
    let expected: Vec<_> = ["connections", "channels", "send", "reply", "react"]
        .iter()
        .flat_map(|op| {
            [
                event("ai_tool", &format!("/slack {op}")),
                event("result", "ok"),
            ]
        })
        .collect();
    assert_eq!(engine.log(guest).await, expected);
    engine.finish().await;
}

#[tokio::test]
async fn nothing_is_posted_without_the_grant_for_it() {
    let engine = Engine::start().await;
    let owner = engine.bot("Owner").await;
    let reader = engine.bot("Reader").await;
    let sender = engine.bot("Sender").await;
    let grants = json!([{"bot": reader.bot, "read": true}, {"bot": sender.bot, "send": true}]);
    let c = engine.connect("U0TESTBOT", owner.bot, grants).await;
    let recent = json!({"op": "recent", "channel": ROOM});
    let react = json!({"op": "react", "channel": ROOM, "message": MESSAGE, "emoji": "eyes"});

    // Reading is not sending, and sending is neither reading nor reacting.
    assert!(engine.slack(reader, recent.clone()).await.is_ok());
    let denied = Err(Fault::Forbidden);
    assert_eq!(engine.slack(reader, send("hi")).await, denied);
    assert_eq!(engine.slack(reader, react.clone()).await, denied);
    assert_eq!(engine.slack(sender, recent.clone()).await, denied);
    assert_eq!(engine.slack(sender, react).await, denied);

    // The connection's own bot needs a grant, too, and does not see it.
    assert_eq!(engine.slack(owner, send("hi")).await, denied);
    assert_eq!(engine.slack(owner, recent).await, denied);
    let listed = engine.slack(owner, json!({"op": "connections"})).await;
    assert_eq!(listed, Ok(json!({ "connections": [] })));

    // Another channel, provider, or connection.
    let elsewhere = json!({"op": "send", "channel": OTHER_ROOM, "text": "hi"});
    assert_eq!(engine.slack(sender, elsewhere).await, denied);
    assert_eq!(engine.call(sender, "/discord", send("hi")).await, denied);
    let mut unknown = send("hi");
    unknown["connection_id"] = "0".repeat(32).into();
    assert_eq!(engine.slack(sender, unknown).await, denied);
    for malformed in [
        json!({"op": "send", "channel": ROOM, "text": "hi", "user": "U0TESTUSER"}),
        json!({"op": "send", "channel": ROOM, "text": "a".repeat(2001)}),
        json!({"op": "typing", "channel": ROOM}),
    ] {
        let refused = engine.slack(sender, malformed).await;
        assert_eq!(refused, Err(Fault::Invalid));
    }

    engine.change(&c, |config| config.enabled = false).await;
    assert_eq!(engine.slack(sender, send("hi")).await, denied);
    assert!(engine.calls().is_empty());
    engine.finish().await;
}

#[tokio::test]
async fn a_sensitive_post_waits_and_holds_only_for_the_approved_revision() {
    let engine = Engine::start().await;
    let turn = engine.bot("Owner").await;
    let grants = json!([{"bot": turn.bot, "send": true}]);
    let c = engine.connect("U0TESTBOT", turn.bot, grants).await;
    let ask = |text: &str| {
        let action = format!("/slack {}", send(text));
        engine.spawn(turn, ApprovalMode::Manual, action)
    };

    // An ordinary post does not wait, whatever the mode.
    let posted = Ok(json!({ "message": POSTED }));
    assert_eq!(ask("good morning").json().await, posted);
    assert_eq!(engine.calls().len(), 1);

    let call = ask(SENSITIVE);
    let (approval, text) = engine.approval(turn).await;
    assert!(text.starts_with("/slack send "), "{text}");
    for shown in [c.id.as_str(), ROOM, SENSITIVE] {
        assert!(text.contains(shown), "{text}");
    }
    assert!(engine.calls().is_empty());
    engine.decide(approval, true).await;
    assert_eq!(call.json().await, posted);
    let calls = engine.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1["text"], SENSITIVE);

    let call = ask(SENSITIVE);
    let (approval, _) = engine.approval(turn).await;
    engine.decide(approval, false).await;
    assert_eq!(call.json().await, Err(Fault::Forbidden));

    // The grant is withdrawn while the approval waits.
    let call = ask(SENSITIVE);
    let (approval, _) = engine.approval(turn).await;
    engine.change(&c, |config| config.grants.clear()).await;
    engine.decide(approval, true).await;
    assert_eq!(call.json().await, Err(Fault::Conflict));

    // The same holds for any caller with an older read of the connection.
    let op: Operation = serde_json::from_value(send("hi")).expect("an operation");
    let pool = &engine.database.pool;
    let stale = TEST_API.scope(engine.api.clone(), commands::deliver(pool, &c, &op));
    assert_eq!(stale.await, Err(Fault::Conflict));
    assert!(engine.calls().is_empty());
    engine.finish().await;
}

#[tokio::test]
async fn two_fitting_connections_need_a_choice() {
    let engine = Engine::start().await;
    let turn = engine.bot("Owner").await;
    let grants = json!([{"bot": turn.bot, "send": true}]);
    engine.connect("U0TESTBOT", turn.bot, grants.clone()).await;
    let second = engine.connect("U0TESTTWO", turn.bot, grants).await;

    let unclear = engine.slack(turn, send("hi")).await;
    assert_eq!(unclear, Err(Fault::Conflict));
    assert!(engine.calls().is_empty());
    let mut named = send("hi");
    named["connection_id"] = second.id.into();
    let posted = engine.slack(turn, named).await;
    assert_eq!(posted, Ok(json!({ "message": POSTED })));
    assert_eq!(engine.calls().len(), 1);
    engine.finish().await;
}

/// The one room linked by the environment.
#[derive(Default)]
struct Linked(Mutex<Vec<String>>);

#[async_trait::async_trait]
impl Adapter for Linked {
    fn platform(&self) -> &'static str {
        "slack"
    }

    fn room(&self) -> &str {
        ROOM
    }

    async fn receive(&self, _: &dyn Sink) -> Result<(), Fault> {
        Ok(())
    }

    async fn send(&self, command: Command<'_>) -> Result<(), Fault> {
        if let Command::Say(text) = command {
            self.0.lock().expect("sent").push(text.to_owned());
        }
        Ok(())
    }
}

#[tokio::test]
async fn a_linked_room_is_no_way_around_the_grants() {
    let mut engine = Engine::start().await;
    let turn = engine.bot("Owner").await;
    let linked = Arc::new(Linked::default());
    engine.state.channels =
        Channels::new(engine.device, vec![linked.clone()]).expect("a linked room");
    let say = |mode, text: &str| engine.spawn(turn, mode, format!("/say slack {text}"));

    assert_eq!(
        say(ApprovalMode::Auto, "before").ended().await.as_deref(),
        Ok("sent")
    );
    // Settings takes the room over, also while an approval waits.
    let call = say(ApprovalMode::Manual, SENSITIVE);
    let (approval, _) = engine.approval(turn).await;
    engine.connect("U0TESTBOT", turn.bot, json!([])).await;
    engine.decide(approval, true).await;
    assert_eq!(call.ended().await, Err(Fault::Forbidden));
    let denied = Err(Fault::Forbidden);
    assert_eq!(say(ApprovalMode::Auto, "after").ended().await, denied);
    let recent = "/recent slack".to_owned();
    let recent = engine.spawn(turn, ApprovalMode::Auto, recent);
    assert_eq!(recent.ended().await, denied);
    assert_eq!(*linked.0.lock().expect("sent"), ["before"]);
    engine.finish().await;
}

#[tokio::test]
async fn a_grant_brings_the_built_in_guide() {
    let engine = Engine::start().await;
    let owner = engine.bot("Owner").await;
    let guest = engine.bot("Guest").await;
    let grants = json!([{"bot": guest.bot, "send": true}]);
    let c = engine.connect("U0TESTBOT", owner.bot, grants).await;
    let read = json!({"op": "read", "name": "slack"});

    let guide = engine.call(guest, "/skill", read.clone()).await;
    let guide = guide.expect("the guide");
    let content = guide["content"].as_str().expect("content");
    assert!(content.contains("/slack {\"op\":\"send\""), "{content}");
    let listed = engine.call(guest, "/skill", json!({"op": "list"})).await;
    let listed = listed.expect("a list");
    assert_eq!(listed["builtin"][0]["name"], "slack");
    assert_eq!(listed["builtin"][1], Value::Null);
    let pool = &engine.database.pool;
    let index = skill::index(pool, guest.bot).await.expect("the index");
    let index: Value = serde_json::from_str(&index).expect("a JSON index");
    assert_eq!(index[0]["name"], "slack");

    // Only for the bot that has the grant, and as long as it can use it.
    let refused = Err(Fault::Invalid);
    let discord = json!({"op": "read", "name": "discord"});
    assert_eq!(engine.call(guest, "/skill", discord).await, refused);
    assert_eq!(engine.call(owner, "/skill", read.clone()).await, refused);
    assert_eq!(skill::index(pool, owner.bot).await.as_deref(), Ok(""));
    engine.change(&c, |config| config.enabled = false).await;
    assert_eq!(engine.call(guest, "/skill", read).await, refused);
    assert_eq!(skill::index(pool, guest.bot).await.as_deref(), Ok(""));
    engine.finish().await;
}
