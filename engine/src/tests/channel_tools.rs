//! `/slack`, `/discord` and `/skill` calls of a bot's turn against a database
//! and loopback APIs of their own, through [`tools::execute`] as a CLI's call
//! takes it: grants control posting, while the answering bot can search its
//! connection's locally retained messages.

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

use crate::ai::tools::{self, Context, Focus};
use crate::channels::commands::{self, Operation};
use crate::channels::mocks::Loopback;
use crate::channels::registry::{self, Connection, Secrets};
use crate::channels::{Adapter, Channels, Command, Sink};
use crate::config::ApprovalMode;
use crate::http::AppState;
use crate::ingress::IngressPolicy;
use crate::testing::Database;
use crate::{Fault, server};

mod directory;
mod screenshots;

const ROOM: &str = "C0TESTROOM";
const OTHER_ROOM: &str = "C0TESTELSE";
/// A direct message with someone.
const DIRECT: &str = "D0TESTDIRECT";
const TOKEN: &str = "xoxb-fake";
const MESSAGE: &str = "1700000000.000100";
/// The ID the mock gives every new message.
const POSTED: &str = "1700000000.000200";
const DISCORD_ROOM: &str = "1000000000000000001";
const DISCORD_POSTED: &str = "5000000000000000001";
/// The text of [`MESSAGE`] as Slack has it.
const OLDER: &str = "When will Release 7 ship?";
const REPLY: &str = "It ships on Friday.";
/// Waits for approval in manual mode, but is no credential.
const SENSITIVE: &str = "the password is changed on Friday";
const WAIT: Duration = Duration::from_secs(20);

/// The method and body of each call the mock got.
type Calls = Arc<Mutex<Vec<(String, Value)>>>;
type Mock = (Calls, crate::db::PgPool);

async fn answer(
    State((calls, _)): State<Mock>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let bearer = format!("Bearer {TOKEN}");
    let known = headers
        .get(header::AUTHORIZATION)
        .is_some_and(|value| value == bearer.as_str() || value == "Bot fake-discord-token");
    // Reads send a form, writes JSON.
    let body: Value = serde_json::from_slice(&body)
        .unwrap_or_else(|_| url::form_urlencoded::parse(&body).into_owned().collect());
    let path = uri.path();
    let method = path
        .strip_prefix("/api/v10/")
        .or_else(|| path.strip_prefix("/api/"))
        .unwrap_or(path)
        .to_owned();
    let reply = match method.as_str() {
        _ if !known => json!({"ok": false, "error": "invalid_auth"}),
        "users.conversations" => directory::slack(&body),
        "conversations.info" => json!({
            "ok": true,
            "channel": {"id": body["channel"], "is_im": false, "is_mpim": false},
        }),
        "conversations.history" | "conversations.replies" => {
            let mut messages = vec![json!({
                "type": "message", "user": "U0TESTUSER", "text": OLDER,
                "ts": MESSAGE, "thread_ts": MESSAGE, "reply_count": 1,
            })];
            if method == "conversations.replies" && body["ts"] == MESSAGE {
                messages.push(json!({
                    "type": "message", "user": "U0TESTBOT", "bot_id": "B0TESTBOT",
                    "text": REPLY, "ts": POSTED, "thread_ts": MESSAGE,
                }));
            }
            json!({"ok": true, "has_more": false, "messages": messages})
        }
        path if path.starts_with("channels/") && path.contains("/messages/") => {
            let mut pieces = path.split('/');
            let _ = pieces.next();
            let channel = pieces.next().unwrap_or_default();
            let _ = pieces.next();
            let message = pieces.next().unwrap_or_default();
            json!({"id": message, "channel_id": channel, "attachments": []})
        }
        path if path.starts_with("channels/") && path.ends_with("/messages") => {
            json!({"id": DISCORD_POSTED})
        }
        _ => json!({"ok": true, "channel": body["channel"], "ts": POSTED}),
    };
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
    _api: Loopback,
    calls: Calls,
}

impl Engine {
    async fn start() -> Self {
        Self::serve(Router::new().fallback(answer)).await
    }

    async fn serve(routes: Router<Mock>) -> Self {
        let database = Database::create().await;
        let calls = Calls::default();
        let app = routes.with_state((calls.clone(), database.pool.clone()));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let api = format!("http://{}/api/", listener.local_addr().expect("address"));
        let api = Url::parse(&api).expect("URL");
        let policy = IngressPolicy::default();
        tokio::spawn(server::serve(listener, app, policy, std::future::pending()));
        Self {
            state: AppState::new(database.pool.clone()),
            device: database.pair().await,
            other: database.pair().await,
            _api: Loopback::set(api.clone(), api),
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

    /// A Discord connection of `owner` to [`DISCORD_ROOM`].
    async fn discord(&self, owner: i64) -> Connection {
        let config = json!({
            "name": "D0TESTBOT", "provider": "discord", "owner": owner,
            "enabled": true, "rooms": [DISCORD_ROOM], "grants": [],
        });
        let secrets = Secrets {
            token: "fake-discord-token".to_owned(),
            app_token: String::new(),
        };
        let config = serde_json::from_value(config).expect("a Discord configuration");
        let pool = &self.database.pool;
        registry::insert(pool, self.device, config, secrets, "D0TESTBOT")
            .await
            .expect("add a Discord connection")
    }

    /// Changes `c` as Settings does.
    async fn change(
        &self,
        c: &Connection,
        change: impl FnOnce(&mut registry::Config),
    ) -> Connection {
        let mut config = c.config.clone();
        change(&mut config);
        let (id, revision) = (Some(c.id.as_str()), Some(c.revision));
        registry::save(&self.database.pool, self.device, id, revision, config, None)
            .await
            .expect("change the connection")
    }

    /// Starts `action` in `turn`, whose bot has no approval policy of its
    /// own, under `mode`.
    fn spawn(&self, turn: Turn, mode: ApprovalMode, action: String) -> Call {
        self.spawn_with(Arc::default(), turn, mode, action)
    }

    /// [`Engine::spawn`] as one of the calls of a turn that share `focus`.
    fn spawn_with(
        &self,
        focus: Arc<Focus>,
        turn: Turn,
        mode: ApprovalMode,
        action: String,
    ) -> Call {
        let state = self.state.clone();
        let device = self.device;
        Call(tokio::spawn(async move {
            let context = Context {
                pool: &state.pool,
                ai: &state.ai,
                events: &state.events,
                nodes: &state.nodes,
                channels: &state.channels,
                device,
                session: turn.session,
                bot: turn.bot,
                turn: turn.cursor,
                approval_mode: mode,
                calls: None,
                question_cursor: None,
                reaction_room: None,
                call: None,
            };
            let output = tools::execute(&context, &focus, &action).await?;
            Ok(output.text)
        }))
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
        "id": c.id, "name": "U0TESTBOT", "send": true, "react": true, "answering": false,
        "history": false,
    });
    assert_eq!(listed, json!({ "connections": [shown] }));
    let rooms = engine.slack(guest, json!({"op": "channels"})).await;
    let room = json!({"connection_id": c.id, "channel": ROOM});
    let expected = json!({ "channels": [room], "all_channels": [] });
    assert_eq!(rooms, Ok(expected));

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
async fn recent_reads_page_and_search_stored_messages_without_gaps() {
    let engine = Engine::start().await;
    let owner = engine.bot("Owner").await;
    let reader = engine.bot("Reader").await;
    let c = engine.connect("U0TESTBOT", owner.bot, json!([])).await;

    for index in 0..25 {
        let text = match index {
            3 => "Élpha.+ literal",
            15 => "release ÉLPHA.+ literal",
            _ => "ordinary message",
        };
        sqlx::query(
            "INSERT INTO croffle.channel_history \
             (connection_id, room, message_id, author, bot_id, text, expires_at) \
             VALUES ($1, $2, $3, 'U0TESTBOT', $4, $5, now() + interval '1 hour')",
        )
        .bind(&c.id)
        .bind(ROOM)
        .bind(format!("1700000000.{index:06}"))
        .bind(owner.bot)
        .bind(text)
        .execute(&engine.database.pool)
        .await
        .expect("store a message");
    }

    sqlx::query(
        "INSERT INTO croffle.channel_history \
         (connection_id, room, message_id, author, bot_id, text, expires_at) \
         VALUES ($1, $2, 'expired', 'U0TESTBOT', $3, 'expired message', now() - interval '1 second')",
    )
    .bind(&c.id)
    .bind(ROOM)
    .bind(owner.bot)
    .execute(&engine.database.pool)
    .await
    .expect("store an expired message");

    let read_page = |request: Value| async {
        engine
            .slack(owner, request)
            .await
            .expect("read stored messages")["recent"]
            .as_str()
            .expect("recent text")
            .lines()
            .last()
            .and_then(|line| serde_json::from_str::<Value>(line).ok())
            .expect("recent JSON")
    };

    let default_page = read_page(json!({"op": "recent", "channel": ROOM})).await;
    assert_eq!(
        default_page["messages"].as_array().expect("messages").len(),
        20
    );
    assert!(default_page["next_cursor"].is_string());
    let max_page = read_page(json!({
        "op": "recent", "channel": ROOM, "limit": 40,
    }))
    .await;
    assert_eq!(max_page["messages"].as_array().expect("messages").len(), 25);
    assert!(max_page["next_cursor"].is_null());

    let mut cursor: Option<String> = None;
    for expected_range in [18..25, 11..18, 4..11, 0..4] {
        let mut request = json!({"op": "recent", "channel": ROOM, "limit": 7});
        if let Some(before) = cursor.take() {
            request["cursor"] = before.into();
        }
        let page = read_page(request).await;
        let ids: Vec<_> = page["messages"]
            .as_array()
            .expect("messages")
            .iter()
            .map(|message| message["id"].as_str().expect("id").to_owned())
            .collect();
        let is_last = expected_range.start == 0;
        let expected: Vec<_> = expected_range
            .map(|index| format!("1700000000.{index:06}"))
            .collect();
        assert_eq!(ids, expected);

        cursor = page["next_cursor"].as_str().map(str::to_owned);
        if is_last {
            assert!(cursor.is_none(), "last page has no older cursor");
        } else {
            assert!(cursor.is_some(), "more older matches remain");
        }
    }

    // Search is literal, case-insensitive, Unicode-aware, and performed
    // across stored history before applying the page limit.
    let denied = Err(Fault::Forbidden);
    assert_eq!(
        engine
            .slack(reader, json!({"op": "recent", "channel": ROOM}))
            .await,
        denied,
        "another bot cannot search the owner's local history",
    );
    let matched = read_page(json!({
        "op": "recent", "channel": ROOM, "limit": 1, "query": "élPHA.+",
    }))
    .await;
    let matched_ids: Vec<_> = matched["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .map(|message| message["id"].as_str().expect("id").to_owned())
        .collect();
    assert_eq!(matched_ids, ["1700000000.000015"]);
    let older = read_page(json!({
        "op": "recent", "channel": ROOM, "limit": 1,
        "query": "élPHA.+", "cursor": matched["next_cursor"],
    }))
    .await;
    assert_eq!(
        older["messages"][0]["id"], "1700000000.000003",
        "search must reach a matching message older than the first page",
    );
    assert!(older["next_cursor"].is_null());

    for index in 0..20 {
        sqlx::query(
            "INSERT INTO croffle.channel_history \
             (connection_id, room, message_id, author, bot_id, text, expires_at) \
             VALUES ($1, $2, $3, 'U0TESTBOT', $4, $5, now() + interval '1 hour')",
        )
        .bind(&c.id)
        .bind(ROOM)
        .bind(format!("large-{index:02}"))
        .bind(owner.bot)
        .bind(format!("large payload {index} {}", "x".repeat(1800)))
        .execute(&engine.database.pool)
        .await
        .expect("store a large message");
    }
    let large_first = read_page(json!({
        "op": "recent", "channel": ROOM, "limit": 20, "query": "large payload",
    }))
    .await;
    let first_large = large_first["messages"].as_array().expect("messages");
    assert!(
        first_large.len() < 20,
        "serialized byte cap must bound the page"
    );
    assert!(large_first["next_cursor"].is_string());
    let newest_ids: Vec<String> = first_large
        .iter()
        .map(|message| message["id"].as_str().expect("id").to_owned())
        .collect();
    let older_large = read_page(json!({
        "op": "recent", "channel": ROOM, "limit": 20,
        "query": "large payload", "cursor": large_first["next_cursor"],
    }))
    .await;
    let older_ids: Vec<String> = older_large["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .map(|message| message["id"].as_str().expect("id").to_owned())
        .collect();
    assert!(older_large["next_cursor"].is_null());
    assert!(newest_ids.len() < 20);
    assert_eq!(older_ids.len() + newest_ids.len(), 20);
    let all_ids: Vec<_> = older_ids.into_iter().chain(newest_ids).collect();
    assert_eq!(
        all_ids,
        (0..20)
            .map(|index| format!("large-{index:02}"))
            .collect::<Vec<_>>(),
    );

    for request in [
        json!({"op":"recent", "channel":ROOM, "limit":0}),
        json!({"op":"recent", "channel":ROOM, "limit":41}),
        json!({"op":"recent", "channel":ROOM, "limit":7, "cursor":"not-a-cursor"}),
        json!({"op":"recent", "channel":ROOM, "query":"  "}),
    ] {
        assert_eq!(engine.slack(owner, request).await, Err(Fault::Invalid));
    }
    engine.finish().await;
}

#[tokio::test]
async fn answering_owner_alone_can_search_local_history_and_ownership_switches() {
    let engine = Engine::start().await;
    let owner = engine.bot("Owner").await;
    let successor = engine.bot("Successor").await;
    let c = engine.connect("U0TESTBOT", owner.bot, json!([])).await;
    let other = engine.connect("U0TESTTWO", successor.bot, json!([])).await;
    sqlx::query(
        "INSERT INTO croffle.channel_history \
         (connection_id, room, message_id, author, bot_id, text, expires_at) \
         VALUES ($1, $2, $3, 'U0TESTBOT', $4, 'owner message', now() + interval '1 hour')",
    )
    .bind(&c.id)
    .bind(ROOM)
    .bind(MESSAGE)
    .bind(owner.bot)
    .execute(&engine.database.pool)
    .await
    .expect("store a message");

    let recent = json!({"op": "recent", "connection_id": c.id, "channel": ROOM});
    sqlx::query(
        "INSERT INTO croffle.channel_history \
         (connection_id, room, message_id, author, bot_id, text, expires_at) \
         VALUES ($1, $2, 'second-owner-message', 'U0TESTTWO', $3, 'other message', now() + interval '1 hour')",
    )
    .bind(&other.id)
    .bind(ROOM)
    .bind(successor.bot)
    .execute(&engine.database.pool)
    .await
    .expect("store the second owner's message");
    let other_recent = json!({"op": "recent", "connection_id": other.id, "channel": ROOM});
    assert_eq!(
        engine.slack(owner, other_recent.clone()).await,
        Err(Fault::Forbidden)
    );
    assert!(engine.slack(successor, other_recent).await.is_ok());
    let listed = engine.slack(owner, json!({"op": "connections"})).await;
    assert_eq!(
        listed,
        Ok(json!({"connections": [{
            "id": c.id, "name": "U0TESTBOT", "send": false, "react": false,
            "answering": true, "history": false,
        }]})),
    );
    assert!(engine.slack(owner, recent.clone()).await.is_ok());
    assert_eq!(
        engine.slack(successor, recent.clone()).await,
        Err(Fault::Forbidden)
    );
    let c = engine
        .change(&c, |config| config.owner = successor.bot)
        .await;
    assert_eq!(
        engine.slack(owner, recent.clone()).await,
        Err(Fault::Forbidden)
    );
    let transferred = engine
        .slack(successor, recent)
        .await
        .expect("transferred owner");
    let recent_text = transferred["recent"].as_str().expect("recent text");
    let latest: Value = serde_json::from_str(recent_text.lines().last().expect("recent JSON"))
        .expect("recent JSON");
    assert_eq!(
        latest["messages"],
        json!([]),
        "old owner's stored messages are deleted"
    );
    assert_eq!(c.config.owner, successor.bot);
    engine.finish().await;
}

#[tokio::test]
async fn nothing_is_posted_without_the_grant_for_it() {
    let engine = Engine::start().await;
    let owner = engine.bot("Owner").await;
    let reader = engine.bot("Reader").await;
    let sender = engine.bot("Sender").await;
    let grants = json!([{"bot": sender.bot, "send": true}]);
    let c = engine.connect("U0TESTBOT", owner.bot, grants).await;
    let recent = json!({"op": "recent", "channel": ROOM});
    let react = json!({"op": "react", "channel": ROOM, "message": MESSAGE, "emoji": "eyes"});
    let denied = Err(Fault::Forbidden);

    // Reading is not sending, and sending is neither reading nor reacting.
    assert_eq!(engine.slack(reader, recent.clone()).await, denied);
    assert_eq!(engine.slack(reader, send("hi")).await, denied);
    assert_eq!(engine.slack(reader, react.clone()).await, denied);
    assert_eq!(engine.slack(sender, recent.clone()).await, denied);
    assert_eq!(engine.slack(sender, react).await, denied);

    // Connection ownership grants local search, not posting or platform history.
    assert_eq!(engine.slack(owner, send("hi")).await, denied);
    assert!(engine.slack(owner, recent).await.is_ok());
    let listed = engine.slack(owner, json!({"op": "connections"})).await;
    assert_eq!(
        listed,
        Ok(json!({"connections": [{
            "id": c.id, "name": "U0TESTBOT", "send": false, "react": false,
            "answering": true, "history": false,
        }]})),
    );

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
async fn older_messages_need_a_grant_of_their_own_and_stay_out_of_the_log() {
    let engine = Engine::start().await;
    let owner = engine.bot("Owner").await;
    let other = engine.bot("Other").await;
    let historian = engine.bot("Historian").await;
    let grants = json!([
        {"bot": other.bot, "send": true, "react": true},
        {"bot": historian.bot, "history": true},
    ]);
    let c = engine.connect("U0TESTBOT", owner.bot, grants).await;
    let c = engine.change(&c, |config| config.all_users = true).await;
    let reads = [
        json!({"op": "history", "channel": ROOM}),
        json!({"op": "thread", "channel": ROOM, "thread": MESSAGE}),
        json!({"op": "message", "channel": ROOM, "message": MESSAGE}),
        json!({"op": "around", "channel": ROOM, "message": MESSAGE}),
        json!({"op": "search", "channel": ROOM, "query": "release 7"}),
    ];

    // Every other grant together is not this one, nor is owning the
    // connection, and this one is no other.
    let denied = Err(Fault::Forbidden);
    for request in &reads {
        for turn in [other, owner] {
            let refused = engine.slack(turn, request.clone()).await;
            assert_eq!(refused, denied, "{request}");
        }
    }
    let recent = json!({"op": "recent", "channel": ROOM});
    assert_eq!(engine.slack(historian, recent).await, denied);
    assert_eq!(engine.slack(historian, send("hi")).await, denied);

    // Another channel, a direct message, and what no read takes.
    for channel in [OTHER_ROOM, DIRECT] {
        let request = json!({"op": "history", "channel": channel});
        assert_eq!(engine.slack(historian, request).await, denied, "{channel}");
    }
    for malformed in [
        json!({"op": "history"}),
        json!({"op": "history", "channel": ROOM, "limit": 16}),
        json!({"op": "history", "channel": ROOM, "user": "U0TESTUSER"}),
        json!({"op": "history", "channel": ROOM, "cursor": "https://example.com/"}),
        json!({"op": "thread", "channel": ROOM}),
        json!({"op": "message", "channel": ROOM}),
        json!({"op": "search", "channel": ROOM}),
    ] {
        let refused = engine.slack(historian, malformed.clone()).await;
        assert_eq!(refused, Err(Fault::Invalid), "{malformed}");
    }
    assert!(engine.calls().is_empty());

    // The history grant alone shows the connection and brings the guide.
    let before = engine.log(historian).await.len();
    let listed = engine.slack(historian, json!({"op": "connections"})).await;
    let shown = json!({
        "id": c.id, "name": "U0TESTBOT", "send": false, "react": false, "answering": false,
        "history": true,
    });
    assert_eq!(listed, Ok(json!({ "connections": [shown] })));
    let guide = json!({"op": "read", "name": "slack"});
    assert!(engine.call(historian, "/skill", guide).await.is_ok());
    for request in &reads {
        let read = engine.slack(historian, request.clone()).await;
        let read = read.expect("older messages");
        assert_eq!(read["messages"][0]["id"], MESSAGE, "{request}");
        assert_eq!(read["messages"][0]["text"], OLDER, "{request}");
    }
    let calls = engine.calls();
    assert!(calls.len() >= reads.len());
    for (method, body) in &calls {
        assert!(method.starts_with("conversations."), "{method}");
        assert_eq!(body["channel"], ROOM);
    }

    // Neither what was looked for nor what was found is logged.
    let expected: Vec<_> = [
        "/slack connections",
        "/skill read",
        "/slack history",
        "/slack thread",
        "/slack message",
        "/slack around",
        "/slack search",
    ]
    .iter()
    .flat_map(|action| [event("ai_tool", action), event("result", "ok")])
    .collect();
    assert_eq!(engine.log(historian).await[before..], expected);

    engine
        .change(&c, |config| config.grants[1].history = false)
        .await;
    let [request, ..] = reads;
    assert_eq!(engine.slack(historian, request).await, denied);
    assert!(engine.calls().is_empty());
    engine.finish().await;
}

#[tokio::test]
async fn a_connection_to_all_channels_leaves_out_blocked_ones_and_direct_messages() {
    let engine = Engine::start().await;
    let owner = engine.bot("Owner").await;
    let sender = engine.bot("Sender").await;
    let reader = engine.bot("Reader").await;
    let grants = json!([
        {"bot": sender.bot, "send": true, "react": true},
        {"bot": reader.bot, "history": true},
    ]);
    let c = engine.connect("U0TESTBOT", owner.bot, grants).await;
    // The list of allowed channels stays stored, but no longer counts.
    let c = engine
        .change(&c, |config| {
            config.all_rooms = true;
            config.all_users = true;
            config.blocked_rooms = vec![OTHER_ROOM.to_owned()];
            config.rules.dm = true;
        })
        .await;

    let channels = json!({"op": "channels"});
    let open = json!([{"connection_id": c.id, "except": [OTHER_ROOM]}]);
    let expected = json!({ "channels": [], "all_channels": open });
    for turn in [sender, owner] {
        assert_eq!(
            engine
                .slack(turn, channels.clone())
                .await
                .expect("channels"),
            expected,
        );
    }

    let unlisted = "C0TESTTHIRD";
    let to = |channel: &str| json!({"op": "send", "channel": channel, "text": "hi"});
    let recent = |channel: &str| json!({"op": "recent", "channel": channel});
    let posted = Ok(json!({ "message": POSTED }));
    assert_eq!(engine.slack(sender, to(unlisted)).await, posted);
    assert_eq!(
        engine.slack(reader, recent(unlisted)).await,
        Err(Fault::Forbidden)
    );
    let calls = engine.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1["channel"], unlisted);

    // All channels are no more grants than before.
    let denied = Err(Fault::Forbidden);
    assert_eq!(engine.slack(owner, to(unlisted)).await, denied);
    assert_eq!(engine.slack(reader, to(unlisted)).await, denied);
    assert_eq!(engine.slack(sender, recent(unlisted)).await, denied);
    for channel in [OTHER_ROOM, DIRECT, "U0TESTUSER", "all"] {
        let reply = json!({
            "op": "reply", "channel": channel, "message": MESSAGE, "text": "hi",
        });
        let react = json!({
            "op": "react", "channel": channel, "message": MESSAGE, "emoji": "eyes",
        });
        for request in [to(channel), reply, react] {
            let refused = engine.slack(sender, request.clone()).await;
            assert_eq!(refused, denied, "{request}");
        }
        let history = json!({"op": "history", "channel": channel});
        for request in [recent(channel), history.clone()] {
            let refused = engine.slack(reader, request.clone()).await;
            assert_eq!(refused, denied, "{request}");
        }
        assert_eq!(engine.slack(owner, history).await, denied);
    }
    assert!(engine.calls().is_empty());

    // A channel with rules of its own is one the user named.
    engine
        .change(&c, |config| {
            let rules = config.rules.clone();
            config.overrides.insert(ROOM.to_owned(), rules);
        })
        .await;
    let room = json!({"connection_id": c.id, "channel": ROOM});
    let expected = json!({ "channels": [room], "all_channels": open });
    assert_eq!(engine.slack(sender, channels).await, Ok(expected));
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
    let stale = commands::deliver(pool, &c, &op).await;
    assert_eq!(stale, Err(Fault::Conflict));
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

#[tokio::test]
async fn a_connection_that_leaves_a_channel_out_does_not_compete_for_it() {
    let engine = Engine::start().await;
    let turn = engine.bot("Owner").await;
    let grants = json!([{"bot": turn.bot, "send": true}]);
    engine.connect("U0TESTBOT", turn.bot, grants.clone()).await;
    let open = engine.connect("U0TESTTWO", turn.bot, grants).await;
    let open = engine.change(&open, |config| config.all_rooms = true).await;
    let elsewhere = json!({"op": "send", "channel": OTHER_ROOM, "text": "hi"});
    let posted = Ok(json!({ "message": POSTED }));

    // Both reach the first channel, only one the other.
    let unclear = engine.slack(turn, send("hi")).await;
    assert_eq!(unclear, Err(Fault::Conflict));
    assert!(engine.calls().is_empty());
    assert_eq!(engine.slack(turn, elsewhere).await, posted);

    let blocked = vec![ROOM.to_owned()];
    engine
        .change(&open, |config| config.blocked_rooms = blocked)
        .await;
    assert_eq!(engine.slack(turn, send("hi")).await, posted);
    let mut named = send("hi");
    named["connection_id"] = open.id.into();
    assert_eq!(engine.slack(turn, named).await, Err(Fault::Forbidden));
    assert_eq!(engine.calls().len(), 2);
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
async fn a_linked_room_is_no_way_into_a_blocked_channel() {
    let mut engine = Engine::start().await;
    let turn = engine.bot("Owner").await;
    let linked = Arc::new(Linked::default());
    engine.state.channels =
        Channels::new(engine.device, vec![linked.clone()]).expect("a linked room");
    let c = engine.connect("U0TESTBOT", turn.bot, json!([])).await;
    let say = || {
        let action = "/say slack hi".to_owned();
        engine.spawn(turn, ApprovalMode::Auto, action).ended()
    };

    let c = engine
        .change(&c, |config| {
            config.all_rooms = true;
            config.rooms.clear();
        })
        .await;
    assert_eq!(say().await, Err(Fault::Forbidden));
    let blocked = vec![ROOM.to_owned()];
    let c = engine
        .change(&c, |config| config.blocked_rooms = blocked)
        .await;
    assert_eq!(say().await, Err(Fault::Forbidden));
    assert!(linked.0.lock().expect("sent").is_empty());

    // Back to chosen channels, the linked room is none of them.
    engine.change(&c, |config| config.all_rooms = false).await;
    assert_eq!(say().await.as_deref(), Ok("sent"));
    engine.finish().await;
}

#[tokio::test]
async fn a_grant_brings_the_built_in_guide() {
    let engine = Engine::start().await;
    let owner = engine.bot("Owner").await;
    let guest = engine.bot("Guest").await;
    let outsider = engine.bot("Outsider").await;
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
    let index = crate::ai::skills(pool, guest.bot).await.expect("the index");
    let index: Value = serde_json::from_str(&index).expect("a JSON index");
    assert_eq!(index[0]["name"], "slack");

    // The owner and the send-granted guest can use Slack; an unrelated bot cannot.
    let refused = Err(Fault::Invalid);
    let discord = json!({"op": "read", "name": "discord"});
    assert_eq!(engine.call(guest, "/skill", discord).await, refused);
    assert!(engine.call(owner, "/skill", read.clone()).await.is_ok());
    assert_eq!(engine.call(outsider, "/skill", read.clone()).await, refused,);
    let owner_index = crate::ai::skills(pool, owner.bot)
        .await
        .expect("owner index");
    let owner_index: Value = serde_json::from_str(&owner_index).expect("a JSON index");
    assert_eq!(owner_index[0]["name"], "slack");
    assert_eq!(
        crate::ai::skills(pool, outsider.bot).await.as_deref(),
        Ok("")
    );
    // The guide on `/manage` needs no grant or approval, and no list has it.
    let manage = json!({"op": "read", "name": "manage"});
    let manage = engine.call(outsider, "/skill", manage).await;
    assert_eq!(manage.expect("the guide")["name"], "manage");
    let listed = engine.call(outsider, "/skill", json!({"op": "list"})).await;
    assert_eq!(listed.expect("a list").get("builtin"), None);
    assert_eq!(
        crate::ai::skills(pool, outsider.bot).await.as_deref(),
        Ok("")
    );
    engine.change(&c, |config| config.enabled = false).await;
    assert_eq!(engine.call(guest, "/skill", read).await, refused);
    assert_eq!(crate::ai::skills(pool, guest.bot).await.as_deref(), Ok(""));
    engine.finish().await;
}

#[tokio::test]
async fn the_rich_example_of_each_guide_can_be_posted_as_it_is() {
    let engine = Engine::start().await;
    let turn = engine.bot("Owner").await;
    engine.connect("U0TESTBOT", turn.bot, json!([])).await;
    engine.discord(turn.bot).await;
    for (name, room, part) in [
        ("slack", ROOM, "blocks"),
        ("discord", DISCORD_ROOM, "components"),
    ] {
        let read = json!({"op": "read", "name": name});
        let guide = engine.call(turn, "/skill", read).await.expect("the guide");
        let content = guide["content"].as_str().expect("content");
        assert_eq!(guide.get("content_next"), None, "whole in one answer");
        let example = content
            .split('`')
            .find(|code| code.starts_with(&format!("/{name} {{\"op\":\"rich\"")))
            .expect("an example");
        let action = example.replace("<id>", room);
        let posted = engine.spawn(turn, ApprovalMode::Auto, action).json().await;
        assert!(posted.expect("posted")["message"].is_string());
        let (_, body) = engine.calls().pop().expect("a call");
        assert!(body[part].is_array(), "{body}");
    }
    engine.finish().await;
}

#[tokio::test]
async fn raw_api_defaults_to_owner_access_and_follows_manual_approval_and_revocation() {
    let engine = Engine::start().await;
    let turn = engine.bot("Owner").await;
    let c = engine.connect("U0TESTBOT", turn.bot, json!([])).await;
    let c = engine.change(&c, |config| config.all_rooms = true).await;
    let request = json!({
        "op": "api", "connection_id": c.id, "payload": {"method": "auth.test"},
    });

    // The answering bot gets the full provider scope by default, but only
    // after explicitly choosing every room and leaving none blocked.
    assert!(engine.slack(turn, request.clone()).await.is_ok());
    let calls = engine.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "auth.test");

    // An explicit false overrides the default owner grant.
    let c = engine
        .change(&c, |config| {
            config
                .permissions
                .insert(turn.bot, [("api.*".to_owned(), false)].into());
        })
        .await;
    assert_eq!(
        engine.slack(turn, request.clone()).await,
        Err(Fault::Forbidden)
    );
    assert!(engine.calls().is_empty());

    // A manually configured channel mode asks before the explicitly allowed
    // raw call, disclosing its full token scope and alternatives.
    let c = engine
        .change(&c, |config| {
            config
                .permissions
                .insert(turn.bot, [("api.auth.test".to_owned(), true)].into());
        })
        .await;
    let action = format!("/slack {request}");
    let call = engine.spawn(turn, ApprovalMode::Manual, action.clone());
    let (approval, disclosure) = engine.approval(turn).await;
    assert!(
        disclosure.to_lowercase().contains("full bot-token scope")
            && disclosure.to_lowercase().contains("non-channel reads")
            && disclosure
                .to_lowercase()
                .contains("whoever the connection answers")
            && disclosure.to_lowercase().contains("moderator")
            && disclosure.contains("auth.test"),
        "{disclosure}",
    );
    assert!(engine.calls().is_empty());
    engine.decide(approval, true).await;
    assert!(call.json().await.is_ok());
    assert_eq!(engine.calls().len(), 1);

    // Revoking the exact permission while the approval waits invalidates the
    // captured revision; the stale request never reaches Slack.
    let call = engine.spawn(turn, ApprovalMode::Manual, action);
    let (approval, _) = engine.approval(turn).await;
    engine
        .change(&c, |config| {
            config
                .permissions
                .insert(turn.bot, [("api.auth.test".to_owned(), false)].into());
        })
        .await;
    engine.decide(approval, true).await;
    assert_eq!(call.json().await, Err(Fault::Conflict));
    assert!(engine.calls().is_empty());

    let log = engine.log(turn).await;
    assert!(log.iter().all(|(_, text)| !text.contains("xoxb-fake")));
    assert!(
        log.iter()
            .filter(|(kind, _)| kind == "ai_tool" || kind == "result")
            .all(|(_, text)| !text.contains("auth.test")),
        "tool events disclose only the operation name",
    );
    engine.finish().await;
}

#[tokio::test]
async fn generated_uploads_and_file_reads_obey_explicit_permission_overrides() {
    const DISCORD_MESSAGE: &str = "3000000000000000001";
    const FILE_ID: &str = "4000000000000000001";
    let engine = Engine::start().await;
    let turn = engine.bot("Owner").await;
    let c = engine.discord(turn.bot).await;
    let connection_id = c.id.clone();
    let upload = |files: Value| {
        json!({
            "op": "upload", "connection_id": connection_id, "channel": DISCORD_ROOM, "files": files,
        })
    };
    let text = "generated text attachment";
    let files = json!([
        {"name": "note.txt", "text": text},
        {"name": "bytes.bin", "base64": "AP8BgA=="},
    ]);

    let c = engine
        .change(&c, |config| {
            config
                .permissions
                .insert(turn.bot, [("files.upload".to_owned(), false)].into());
        })
        .await;
    assert_eq!(
        engine.call(turn, "/discord", upload(files.clone())).await,
        Err(Fault::Forbidden)
    );
    assert!(engine.calls().is_empty());

    let c = engine
        .change(&c, |config| {
            config.permissions.insert(
                turn.bot,
                [
                    ("files.upload".to_owned(), true),
                    ("files.source.inline".to_owned(), false),
                ]
                .into(),
            );
        })
        .await;
    assert_eq!(
        engine.call(turn, "/discord", upload(files.clone())).await,
        Err(Fault::Forbidden)
    );
    assert!(engine.calls().is_empty());

    let c = engine
        .change(&c, |config| {
            config.permissions.insert(
                turn.bot,
                [
                    ("files.upload".to_owned(), true),
                    ("files.source.inline".to_owned(), true),
                    ("files.read".to_owned(), false),
                ]
                .into(),
            );
        })
        .await;
    let uploaded = engine
        .call(turn, "/discord", upload(files))
        .await
        .expect("upload generated text and binary");
    assert_eq!(uploaded, json!({"message": DISCORD_POSTED}));
    let calls = engine.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, format!("channels/{DISCORD_ROOM}/messages"));

    let read = json!({
        "op": "read_file", "connection_id": c.id, "channel": DISCORD_ROOM,
        "message": DISCORD_MESSAGE, "payload": FILE_ID,
    });
    assert_eq!(
        engine.call(turn, "/discord", read.clone()).await,
        Err(Fault::Forbidden)
    );
    assert!(engine.calls().is_empty());

    engine
        .change(&c, |config| {
            config
                .permissions
                .insert(turn.bot, [("files.read".to_owned(), true)].into());
        })
        .await;
    assert_eq!(
        engine.call(turn, "/discord", read).await,
        Err(Fault::Forbidden)
    );
    let calls = engine.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].0,
        format!("channels/{DISCORD_ROOM}/messages/{DISCORD_MESSAGE}")
    );

    let log = engine.log(turn).await;
    assert!(log.iter().all(|(_, entry)| !entry.contains(text)));
    assert!(log.iter().all(|(_, entry)| !entry.contains("AP8BgA==")));
    assert!(log.iter().all(|(_, entry)| !entry.contains("255")));
    engine.finish().await;
}
