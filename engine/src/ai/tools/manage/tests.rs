//! Slack and Discord set up by a permitted bot's turn whose changes wait for
//! an approval, from [`tools::execute`] over the engine's own
//! typed RPC server to a loopback platform: the person's device enters the
//! tokens, and the turn, the event log, and the database never get them.
//! Also what a turn in a channel conversation may ask for, and who may still
//! go on once a sign-in ended; whole channel answers are in
//! `channels/conversation/tests/app.rs`, whole sign-ins in the integration
//! tests (`mcp_oauth.rs`).
//! The other requests are in the integration tests (`manage_tools.rs`).

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use croffle_proto::v1::{self, RpcMethod};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use url::Url;

use super::dispatch::Plan;
use super::{changes, execute_channel, signed_in, starts_mcp_sign_in};
use crate::ai::tools::{self, Context, Focus};
use crate::auth::{Auth, Credentials, Kind};
use crate::channels::mocks::Loopback;
use crate::channels::registry::{self, Connection};
use crate::config::ApprovalMode;
use crate::http::{self, AppState};
use crate::ingress::IngressPolicy;
use crate::testing::Database;
use crate::{Fault, server};

const WAIT: Duration = Duration::from_secs(20);
const SLACK_BOT: &str = "U0TESTBOT";
const DISCORD_BOT: &str = "900";
/// Plain words, which no filter for credential-shaped text would catch.
const SLACK_TOKEN: &str = "xoxb-fake";
const SLACK_APP_TOKEN: &str = "xapp-fake";
const DISCORD_TOKEN: &str = "fake-discord-one";
/// Another token of the same Discord bot.
const DISCORD_NEXT: &str = "fake-discord-two";
/// A token of another Discord bot.
const DISCORD_OTHER: &str = "fake-discord-other";
const TOKENS: [&str; 5] = [
    SLACK_TOKEN,
    SLACK_APP_TOKEN,
    DISCORD_TOKEN,
    DISCORD_NEXT,
    DISCORD_OTHER,
];

/// Path and `Authorization` of each call the platforms got.
type Calls = Arc<Mutex<Vec<(String, String)>>>;

/// Slack below `/api/` and Discord below `/discord/`, which know only the
/// tokens above.
async fn platform(
    State(calls): State<Calls>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> (StatusCode, String) {
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let host = headers[header::HOST].to_str().expect("host");
    let (scheme, token) = auth.split_once(' ').unwrap_or_default();
    let bot = |id: &str| (StatusCode::OK, json!({ "id": id, "bot": true }));
    let (status, body) = match (method, uri.path(), scheme, token) {
        (Method::POST, "/api/auth.test", "Bearer", SLACK_TOKEN) => (
            StatusCode::OK,
            json!({ "ok": true, "user_id": SLACK_BOT, "bot_id": "B0TESTBOT" }),
        ),
        (Method::POST, "/api/apps.connections.open", "Bearer", SLACK_APP_TOKEN) => (
            StatusCode::OK,
            json!({ "ok": true, "url": format!("ws://{host}/link") }),
        ),
        (Method::GET, "/discord/users/@me", "Bot", DISCORD_TOKEN | DISCORD_NEXT) => {
            bot(DISCORD_BOT)
        }
        (Method::GET, "/discord/users/@me", "Bot", DISCORD_OTHER) => bot("901"),
        (_, path, ..) if path.starts_with("/api/") => (
            StatusCode::OK,
            json!({ "ok": false, "error": "invalid_auth" }),
        ),
        _ => (StatusCode::UNAUTHORIZED, json!({ "message": "401" })),
    };
    calls
        .lock()
        .expect("calls")
        .push((uri.path().to_owned(), auth));
    (status, body.to_string())
}

async fn serve(app: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("address");
    let policy = IngressPolicy::default();
    tokio::spawn(server::serve(listener, app, policy, std::future::pending()));
    addr
}

/// An engine served with a bot in a running turn, and the device of the
/// person who decides.
struct Engine {
    database: Database,
    state: AppState,
    addr: SocketAddr,
    calls: Calls,
    /// The device whose message started the turn.
    device: i64,
    person: Credentials,
    bot: i64,
    session: i64,
    turn: i64,
    _platforms: Loopback,
}

/// A request the turn waits on.
struct Asked {
    call: JoinHandle<Result<String, Fault>>,
    approval: i64,
}

impl Engine {
    async fn start() -> Self {
        let database = Database::create().await;
        let calls = Calls::default();
        let platforms = serve(Router::new().fallback(platform).with_state(calls.clone())).await;
        let url = |path| Url::parse(&format!("http://{platforms}{path}")).expect("URL");
        let loopback = Loopback::set(url("/api/"), url("/discord"));
        let state = AppState::new(database.pool.clone());
        let addr = serve(http::router(state.clone())).await;

        let device = database.pair().await;
        let auth = Auth::new(database.pool.clone());
        let token = auth.issue(Kind::Device).await.expect("issue a token");
        let person = auth
            .redeem(&token, Kind::Device, IpAddr::from([127, 0, 0, 2]))
            .await
            .expect("pair a device");

        let chat = &state.chat;
        let session = chat.create(device, "Helper").await.expect("add a bot");
        let bot = chat.session_bot(device, session).await.expect("bot");
        let event = |kind: &str, text: String| v1::Event {
            kind: kind.to_owned(),
            bot_id: bot,
            session_id: session,
            text,
            ..v1::Event::default()
        };
        let asked = event("user", "Connect my channel.".to_owned());
        let asked = state.events.append(device, asked).await.expect("event");
        let started = event("ai_started", asked.cursor.to_string());
        let started = state.events.append(device, started).await.expect("event");
        let turn = started.cursor;
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = $2, cancel_requested = false, \
             lease = nextval('croffle.session_leases'), \
             lease_expires = now() + interval '1 hour' WHERE id = $1",
        )
        .bind(session)
        .bind(turn)
        .execute(&database.pool)
        .await
        .expect("start the turn");
        let engine = Self {
            database,
            state,
            addr,
            calls,
            device,
            person,
            bot,
            session,
            turn,
            _platforms: loopback,
        };
        let permit = json!({ "bot_id": bot, "permissions": { "manage": true } });
        let (status, saved) = engine.post(RpcMethod::AiPermissionsSet, &permit).await;
        assert_eq!(status, 200, "{saved}");
        engine.approve_kinds(&["manage"]).await;
        engine
    }

    /// Sets the approvals of the bot: `manual` waits, the rest is automatic.
    async fn approve_kinds(&self, manual: &[&str]) {
        let mut approvals = json!({
            "commands": "auto", "computer": "auto", "channels": "auto", "soul": "auto",
            "skills": "auto", "schedules": "auto", "bots": "auto", "mcp": "auto",
            "mcp_setup": "auto", "manage": "auto",
        });
        for kind in manual {
            approvals[*kind] = "manual".into();
        }
        let approvals = json!({ "bot_id": self.bot, "approvals": approvals });
        let (status, saved) = self.post(RpcMethod::AiApprovalsSet, &approvals).await;
        assert_eq!(status, 200, "{saved}");
    }

    /// The steps of the turn and how each ended.
    async fn steps(&self) -> Vec<(String, String)> {
        sqlx::query_as(
            "SELECT kind, text FROM croffle.events WHERE session_id = $1 AND cursor > $2 \
             ORDER BY cursor",
        )
        .bind(self.session)
        .bind(self.turn)
        .fetch_all(&self.database.pool)
        .await
        .expect("read the log")
    }

    /// Moves on to a running turn that answers a person in a new channel
    /// conversation of the bot.
    async fn in_channel(&mut self) {
        self.session = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
             VALUES ($1, false, 'Channel', true) RETURNING id",
        )
        .bind(self.bot)
        .fetch_one(&self.database.pool)
        .await
        .expect("add a channel conversation");
        self.start_turn(None).await;
    }

    /// Moves on to a running turn of the conversation, started by a new
    /// event of the kind `cause`, or without one, as an answer in a channel is,
    /// by a message received there.
    async fn start_turn(&mut self, cause: Option<&str>) {
        let append = async |kind: &str, text: String| {
            let event = v1::Event {
                kind: kind.to_owned(),
                bot_id: self.bot,
                session_id: self.session,
                text,
                ..v1::Event::default()
            };
            let stored = self.state.events.append(self.device, event).await;
            stored.expect("event").cursor
        };
        let caused = match cause {
            Some(kind) => append(kind, "Do it.".to_owned()).await.to_string(),
            None => {
                append("channel", "discord 600 in 7\nDo it.".to_owned()).await;
                String::new()
            }
        };
        self.turn = append("ai_started", caused).await;
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = $2, \
             lease = nextval('croffle.session_leases'), \
             lease_expires = now() + interval '1 hour' WHERE id = $1",
        )
        .bind(self.session)
        .bind(self.turn)
        .execute(&self.database.pool)
        .await
        .expect("start the turn");
    }

    /// Registers an MCP server for the bot and answers its ID.
    async fn add_server(&self) -> Value {
        let add = json!({
            "op": "add", "name": "Notes", "url": "https://mcp.example.com/mcp",
            "bot_ids": [self.bot],
        });
        let (status, listed) = self.post(RpcMethod::McpChange, &add).await;
        assert_eq!(status, 200, "{listed}");
        listed["servers"][0]["id"].clone()
    }

    /// The registered MCP servers.
    async fn servers(&self) -> Value {
        let mut tx = self.database.pool.begin().await.expect("begin");
        let servers = crate::mcp::registered(&mut tx).await.expect("servers");
        serde_json::to_value(servers).expect("JSON")["servers"].take()
    }

    /// Rows of the event log, and the approvals anyone was asked for.
    async fn stored_rows(&self) -> (i64, i64) {
        sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE kind = 'approval_requested') \
             FROM croffle.events",
        )
        .fetch_one(&self.database.pool)
        .await
        .expect("count")
    }

    /// Sends `request` in the turn as a channel answer does, under automatic
    /// approval.
    fn channel_call(&self, request: &Value) -> JoinHandle<Result<String, Fault>> {
        let state = self.state.clone();
        let (device, session, bot, turn) = (self.device, self.session, self.bot, self.turn);
        let action = format!("/manage {request}");
        tokio::spawn(async move {
            let context = Context {
                pool: &state.pool,
                ai: &state.ai,
                events: &state.events,
                nodes: &state.nodes,
                channels: &state.channels,
                device,
                session,
                bot,
                turn,
                approval_mode: ApprovalMode::Auto,
                calls: None,
                question_cursor: None,
                reaction_room: None,
                call: None,
            };
            execute_channel(&context, &action).await
        })
    }

    /// What `request` ends with in a channel answer, which must ask nobody.
    async fn channel_unasked(&self, request: &Value) -> Result<Value, Fault> {
        let before = self.stored_rows().await.1;
        let ended = tokio::time::timeout(WAIT, self.channel_call(request))
            .await
            .expect("it waits for nobody")
            .expect("the call does not panic");
        assert_eq!(self.stored_rows().await.1, before, "{request}");
        ended.map(|text| serde_json::from_str(&text).expect("JSON answer"))
    }

    /// `request` of a channel answer, once it waits for an approval.
    async fn channel_asks(&self, request: &Value) -> Asked {
        let call = self.channel_call(request);
        let op = request["op"].as_str().expect("op");
        let approval = self.pending(&format!("/manage {op}")).await;
        Asked { call, approval }
    }

    /// What the turn learns of the sign-in that the person's device started
    /// and that ends as `ended` tells.
    async fn signed_in(&self, ended: oneshot::Receiver<bool>) -> Result<String, Fault> {
        let context = Context {
            pool: &self.state.pool,
            ai: &self.state.ai,
            events: &self.state.events,
            nodes: &self.state.nodes,
            channels: &self.state.channels,
            device: self.device,
            session: self.session,
            bot: self.bot,
            turn: self.turn,
            approval_mode: ApprovalMode::Auto,
            calls: None,
            question_cursor: None,
            reaction_room: None,
            call: None,
        };
        let waited = signed_in(&context, self.person.id, ended);
        tokio::time::timeout(WAIT, waited)
            .await
            .expect("the wait ends in time")
    }

    /// Sends `request` in the turn as an app chat does, under automatic
    /// approval.
    fn app_call(&self, request: &Value) -> JoinHandle<Result<String, Fault>> {
        let state = self.state.clone();
        let (device, session, bot, turn) = (self.device, self.session, self.bot, self.turn);
        let action = format!("/manage {request}");
        tokio::spawn(async move {
            let context = Context {
                pool: &state.pool,
                ai: &state.ai,
                events: &state.events,
                nodes: &state.nodes,
                channels: &state.channels,
                device,
                session,
                bot,
                turn,
                approval_mode: ApprovalMode::Auto,
                calls: None,
                question_cursor: None,
                reaction_room: None,
                call: None,
            };
            tools::execute(&context, &Focus::default(), &action)
                .await
                .map(|output| output.text)
        })
    }

    /// Sends the channel request `body` in the turn, under automatic
    /// approval; answers once it waits.
    async fn ask(&self, body: &Value, credentials: bool) -> Asked {
        let mut request = json!({ "op": "change_channels", "body": body });
        if credentials {
            request["credentials"] = true.into();
        }
        let call = self.app_call(&request);
        let approval = self.pending("/manage change_channels").await;
        Asked { call, approval }
    }

    /// Asks for the AI accounts in an app turn and, once the engine has
    /// checked the bot and reads them, does `meanwhile` before they are read.
    async fn accounts_during(
        &self,
        meanwhile: impl Future<Output = ()>,
    ) -> JoinHandle<Result<String, Fault>> {
        let mut held = self.database.pool.begin().await.expect("begin");
        sqlx::query("LOCK TABLE croffle.ai_accounts IN ACCESS EXCLUSIVE MODE")
            .execute(&mut *held)
            .await
            .expect("hold the accounts");
        let call = self.app_call(&json!({ "op": "ai" }));
        let reading = async {
            loop {
                let waits: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM pg_locks WHERE NOT granted \
                     AND relation = 'croffle.ai_accounts'::regclass \
                     AND database = (SELECT oid FROM pg_database \
                         WHERE datname = current_database()))",
                )
                .fetch_one(&self.database.pool)
                .await
                .expect("read the locks");
                if waits {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(WAIT, reading)
            .await
            .expect("it reads in time");
        meanwhile.await;
        held.rollback().await.expect("let go of the accounts");
        call
    }

    /// The approval the turn waits for once it asked for `expected`.
    async fn pending(&self, expected: &str) -> i64 {
        let pending = async {
            loop {
                let pending: Option<(i64, String)> = sqlx::query_as(
                    "SELECT id, action FROM croffle.approvals \
                     WHERE ai_turn = $1 AND state = 'pending'",
                )
                .bind(self.turn)
                .fetch_optional(&self.database.pool)
                .await
                .expect("read approvals");
                if let Some(pending) = pending {
                    return pending;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let (approval, action) = tokio::time::timeout(WAIT, pending)
            .await
            .expect("an approval is asked for in time");
        assert_eq!(action, expected);
        approval
    }

    async fn post(&self, method: RpcMethod, body: &Value) -> (u16, Value) {
        let reply =
            crate::rpc::testing::invoke(self.addr, &self.person.key, method, Some(body)).await;
        (reply.status, reply.body)
    }

    /// The request shown to the person, and the names of the fields they
    /// have to fill in, sorted.
    async fn review(&self, asked: &Asked) -> (Value, Vec<String>) {
        let body = json!({ "approval_id": asked.approval, "action": "review" });
        let (status, shown) = self.post(RpcMethod::Manage, &body).await;
        assert_eq!(status, 200, "{shown}");
        let mut fields: Vec<String> =
            serde_json::from_value(shown["fields"].clone()).expect("field names");
        fields.sort_unstable();
        (shown["request"].clone(), fields)
    }

    /// Approves with `values`; answers the status the person's device gets
    /// and what the turn does.
    async fn approve(&self, asked: Asked, values: Value) -> (u16, Result<Value, Fault>) {
        let body = json!({ "approval_id": asked.approval, "action": "approve", "values": values });
        let (status, answer) = self.post(RpcMethod::Manage, &body).await;
        let heard = tokio::time::timeout(WAIT, asked.call)
            .await
            .expect("the call ends in time")
            .expect("the call does not panic");
        for token in TOKENS {
            assert!(!answer.to_string().contains(token), "{answer}");
            assert!(!heard.as_ref().is_ok_and(|text| text.contains(token)));
        }
        let heard = heard.map(|text| serde_json::from_str(&text).expect("JSON answer"));
        (status, heard)
    }

    /// The only connection.
    async fn stored(&self) -> Connection {
        let mut stored = registry::list(&self.database.pool).await.expect("list");
        assert_eq!(stored.len(), 1);
        stored.remove(0)
    }

    fn calls(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *self.calls.lock().expect("calls"))
    }

    /// Checks that no token is anywhere in PostgreSQL that this can reach.
    async fn assert_no_token_stored(&self) {
        for token in TOKENS {
            let kept: i64 = sqlx::query_scalar(
                "SELECT (SELECT count(*) FROM croffle.events t WHERE strpos(t::text, $1) > 0) \
                 + (SELECT count(*) FROM croffle.approvals t WHERE strpos(t::text, $1) > 0) \
                 + (SELECT count(*) FROM croffle.channel_connections t \
                    WHERE strpos(t::text, $1) > 0)",
            )
            .bind(token)
            .fetch_one(&self.database.pool)
            .await
            .expect("search");
            assert_eq!(kept, 0, "{token}");
        }
    }

    async fn finish(self) {
        self.assert_no_token_stored().await;
        self.database.drop().await;
    }

    fn discord(&self) -> Value {
        json!({
            "name": "Home", "provider": "discord", "owner": self.bot, "enabled": true,
            "rooms": ["100"], "users": ["7"], "roles": ["70"], "rate": 9,
            "grants": [{ "bot": self.bot, "send": true, "react": false }],
            "rules": { "dm": true, "context": 3 },
        })
    }

    /// Adds [`Engine::discord`] with [`DISCORD_TOKEN`].
    async fn add_discord(&self) -> Connection {
        let body = json!({ "op": "save", "config": self.discord() });
        let asked = self.ask(&body, false).await;
        let (status, heard) = self.approve(asked, json!({ "token": DISCORD_TOKEN })).await;
        assert_eq!(status, 200);
        assert!(heard.is_ok(), "{heard:?}");
        self.calls();
        self.stored().await
    }
}

fn call(path: &str, auth: &str) -> (String, String) {
    (path.to_owned(), auth.to_owned())
}

fn config(connection: &Connection) -> Value {
    serde_json::to_value(&connection.config).expect("a configuration")
}

fn token(engine: &Engine, connection: &Connection) -> String {
    registry::secrets(&engine.database.pool, connection)
        .expect("the sealed secrets")
        .token
        .clone()
}

#[test]
fn the_native_callback_is_for_mcp_sign_ins_alone() {
    let start = json!({ "op": "start", "id": "a" });
    for (request, starts) in [
        (json!({ "op": "change_mcp_oauth", "body": start }), true),
        (
            json!({ "op": "change_mcp_oauth", "body": { "op": "cancel", "id": "a" } }),
            false,
        ),
        (
            json!({ "op": "change_mcp_oauth", "body": { "op": "disconnect", "id": "a" } }),
            false,
        ),
        (json!({ "op": "change_integrations", "body": start }), false),
        (json!({ "op": "mcp_oauth" }), false),
        (json!({ "op": "revoke_device", "id": 1 }), false),
    ] {
        let review = Plan::parse(request.clone()).map(|plan| plan.review());
        let review = review.expect("a known request");
        assert_eq!(starts_mcp_sign_in(&review), starts, "{request}");
    }
}

#[test]
fn only_what_can_change_something_counts_as_a_change() {
    let channels = json!({ "op": "test", "id": "a", "revision": 1, "message": {} });
    for (request, expected) in [
        (json!({ "op": "bots" }), false),
        (
            json!({ "op": "mcp", "body": { "page": { "offset": 1 } } }),
            false,
        ),
        (
            json!({ "op": "models", "body": { "account_id": 1 } }),
            false,
        ),
        (
            json!({ "op": "login", "body": { "account_id": 1, "action": "poll" } }),
            false,
        ),
        (
            json!({ "op": "login", "body": { "account_id": 1, "action": "start" } }),
            true,
        ),
        (
            json!({ "op": "change_integrations", "body": { "op": "poll", "attempt": "a" } }),
            false,
        ),
        (
            json!({ "op": "change_integrations", "body": { "op": "finish", "attempt": "a" } }),
            true,
        ),
        (json!({ "op": "change_channels", "body": channels }), false),
        (
            json!({ "op": "change_mcp", "body": { "op": "remove", "id": "a" } }),
            true,
        ),
        // Without the bots a channel answer fills in.
        (
            json!({ "op": "change_mcp", "body": {
                "op": "add", "name": "Notes", "url": "https://mcp.example.com/mcp",
            } }),
            true,
        ),
        (
            json!({ "op": "change_mcp_oauth", "body": { "op": "start", "id": "a" } }),
            true,
        ),
        (json!({ "op": "pair_node" }), true),
        (json!({ "op": "delete_bot", "body": { "bot_id": 1 } }), true),
        (json!({ "op": "unknown" }), false),
    ] {
        assert_eq!(
            changes(&format!("/manage {request}")),
            expected,
            "{request}"
        );
    }
    assert!(!changes("/manage"));
    assert!(!changes(r#"/mcp {"op":"list"}"#));
}

#[tokio::test]
async fn a_lookup_goes_on_only_if_the_bot_still_has_the_permission_once_read() {
    let engine = Engine::start().await;
    // Its two events, in the transaction that hands the answer over.
    let logged = async || engine.stored_rows().await.0;

    let before = logged().await;
    let call = engine.accounts_during(async {}).await;
    let answer = call.await.expect("the call does not panic");
    assert_eq!(answer.map(|text| text.contains("accounts")), Ok(true));
    assert_eq!(logged().await, before + 2);

    let approvals = engine.stored_rows().await.1;
    let permissions = json!({ "bot_id": engine.bot, "permissions": { "manage": false } });
    let revoke = async {
        let (status, saved) = engine.post(RpcMethod::AiPermissionsSet, &permissions).await;
        assert_eq!(status, 200, "{saved}");
    };
    let call = engine.accounts_during(revoke).await;
    let ended = call.await.expect("the call does not panic");
    assert_eq!(ended, Err(Fault::Forbidden));
    assert_eq!(engine.stored_rows().await.1, approvals);
    engine.finish().await;
}

#[tokio::test]
async fn a_channel_answer_manages_croffle_by_the_rules_of_the_app() {
    let mut engine = Engine::start().await;
    engine.in_channel().await;
    let bots = engine.channel_unasked(&json!({ "op": "bots" })).await;
    assert_eq!(bots.expect("the bot list")["bots"][0]["id"], engine.bot);

    let add =
        |name: &str| json!({ "op": "add", "name": name, "url": "https://mcp.example.com/mcp" });
    let change = |body: Value| json!({ "op": "change_mcp", "body": body });
    let added = engine.channel_unasked(&change(add("Notes"))).await;
    let id = added.expect("an added server")["id"].clone();
    let servers = engine.servers().await;
    assert_eq!(servers[0]["id"], id);
    assert_eq!(servers[0]["bot_ids"], json!([engine.bot]));
    // What names its bots is not narrowed.
    let mut shared = add("Shared");
    shared["bot_ids"] = Value::Null;
    let added = engine.channel_unasked(&change(shared)).await;
    assert!(added.is_ok(), "{added:?}");
    let listed = engine.channel_unasked(&json!({ "op": "mcp" })).await;
    let listed = listed.expect("the servers");
    assert_eq!(listed["servers"], engine.servers().await);
    assert_eq!(listed["servers"][1]["bot_ids"], Value::Null);

    // An edit waits for a card with the settings on Manual, runs once
    // approved, and keeps the bots.
    let moved = "https://notes.example.com/mcp";
    let update = change(json!({ "op": "update", "id": id, "name": "Moved", "url": moved }));
    let asked = engine.channel_asks(&update).await;
    assert_eq!(engine.review(&asked).await, (update, Vec::new()));
    assert_eq!(engine.servers().await, listed["servers"]);
    let (status, heard) = engine.approve(asked, json!({})).await;
    assert_eq!((status, heard), (200, Ok(json!({ "ok": true }))));
    assert_eq!(
        engine.servers().await[0],
        json!({ "id": id, "name": "Moved", "url": moved, "bot_ids": [engine.bot] })
    );

    // So does a removal.
    let remove = change(json!({ "op": "remove", "id": id }));
    let asked = engine.channel_asks(&remove).await;
    assert_eq!(engine.review(&asked).await, (remove, Vec::new()));
    assert_eq!(engine.servers().await.as_array().map(Vec::len), Some(2));
    let (status, heard) = engine.approve(asked, json!({})).await;
    assert_eq!((status, heard), (200, Ok(json!({ "ok": true }))));
    assert_eq!(engine.servers().await.as_array().map(Vec::len), Some(1));

    // With MCP setup on Manual a look at the servers waits, too.
    engine.approve_kinds(&["mcp_setup", "manage"]).await;
    let bots = engine.channel_unasked(&json!({ "op": "bots" })).await;
    assert!(bots.is_ok(), "{bots:?}");
    let asked = engine.channel_asks(&json!({ "op": "mcp" })).await;
    let (status, heard) = engine.approve(asked, json!({})).await;
    assert_eq!(status, 200);
    assert_eq!(
        heard.expect("the servers")["servers"],
        engine.servers().await
    );
    // The card names the bot that gets a server.
    let asked = engine.channel_asks(&change(add("Later"))).await;
    let (request, _) = engine.review(&asked).await;
    assert_eq!(request["body"]["bot_ids"], json!([engine.bot]));
    asked.call.abort();
    engine.finish().await;
}

/// Whatever the approvals say, a channel answer reads the channel settings
/// at once, without their secrets. A change of them waits for a card on
/// Manual and runs at once on Auto, with what it changed in the log.
#[tokio::test]
async fn a_channel_answer_reads_the_channel_settings_without_a_card() {
    let mut engine = Engine::start().await;
    let stored = engine.add_discord().await;
    engine.in_channel().await;
    engine
        .approve_kinds(&[
            "commands",
            "computer",
            "channels",
            "soul",
            "skills",
            "schedules",
            "bots",
            "mcp",
            "mcp_setup",
            "manage",
        ])
        .await;

    let listed = engine.channel_unasked(&json!({ "op": "channels" })).await;
    let listed = listed.expect("the channel settings");
    assert_eq!(listed["connections"][0]["id"], stored.id);
    assert_eq!(listed["connections"][0]["config"], config(&stored));
    for token in TOKENS {
        assert!(!listed.to_string().contains(token), "{listed}");
    }
    assert_eq!(
        engine.steps().await,
        [call("ai_tool", "/manage channels"), call("result", "ok")]
    );

    let message = json!({ "room": "100", "sender": "7", "text": "Hi", "dm": true });
    let test = json!({ "op": "change_channels", "body": {
        "op": "test", "id": stored.id, "revision": stored.revision, "message": message,
    } });
    let decided = engine.channel_unasked(&test).await;
    assert!(decided.is_ok_and(|decided| decided["action"].is_string()));

    let patch = json!({ "op": "change_channels", "body": {
        "op": "patch", "id": stored.id, "revision": stored.revision, "config": { "rate": 3 },
    } });
    let asked = engine.channel_asks(&patch).await;
    assert_eq!(engine.review(&asked).await, (patch, Vec::new()));
    assert_eq!(engine.stored().await.revision, stored.revision);
    let (status, _) = engine.approve(asked, json!({})).await;
    assert_eq!(status, 200);
    let changed = engine.stored().await;
    assert_eq!(changed.config.rate, 3);

    engine.approve_kinds(&[]).await;
    engine.start_turn(None).await;
    let config = json!({ "rate": 4, "instructions": "Be brief with Dana." });
    let body = json!({
        "op": "patch", "id": stored.id, "revision": changed.revision, "config": config,
    });
    let request = json!({ "op": "change_channels", "body": body });
    let receipt = engine.channel_unasked(&request).await.expect("the change");
    assert_eq!(receipt["revision"], changed.revision + 1);
    let config = engine.stored().await.config;
    assert_eq!(
        (config.rate, &*config.instructions),
        (4, "Be brief with Dana.")
    );
    let mut logged = body;
    logged["config"]["instructions"] = "…".into();
    assert_eq!(
        engine.steps().await,
        [
            call("ai_tool", &format!("/manage change_channels {logged}")),
            call("result", "ok")
        ]
    );
    // A stale change fails as it does for the app.
    let stale = engine.channel_unasked(&request).await;
    assert_eq!(stale, Err(Fault::Conflict));
    engine.finish().await;
}

#[tokio::test]
async fn a_token_asked_for_in_a_channel_is_entered_on_the_card_alone() {
    let mut engine = Engine::start().await;
    engine.in_channel().await;
    let body = json!({ "op": "save", "config": engine.discord() });
    let request = json!({ "op": "change_channels", "body": body });
    let asked = engine.channel_asks(&request).await;
    assert_eq!(engine.review(&asked).await.1, ["token"]);
    let (status, heard) = engine
        .approve(asked, json!({ "token": DISCORD_TOKEN }))
        .await;
    assert_eq!((status, heard.is_ok()), (200, true));
    let stored = engine.stored().await;
    assert_eq!(token(&engine, &stored), DISCORD_TOKEN);
    engine.finish().await;
}

#[tokio::test]
async fn a_page_carries_out_what_a_channel_asked_of_the_app() {
    let mut engine = Engine::start().await;
    engine.in_channel().await;
    let theme = json!({ "op": "theme", "theme": "dark" });
    let asked = engine
        .channel_asks(&json!({ "op": "local", "body": theme }))
        .await;
    let approval = asked.approval;
    let approve = json!({ "approval_id": approval, "action": "approve", "values": {} });
    let (status, answer) = engine.post(RpcMethod::Manage, &approve).await;
    assert_eq!((status, &answer["local"]), (200, &theme));
    let applied = json!({ "approval_id": approval, "action": "complete", "applied": true });
    assert_eq!(engine.post(RpcMethod::Manage, &applied).await.0, 200);
    let heard = asked.call.await.expect("the call does not panic");
    assert_eq!(heard, Ok(json!({ "applied": true }).to_string()));
    engine.finish().await;
}

#[tokio::test]
async fn a_channel_turn_needs_the_permission_whatever_started_it() {
    let mut engine = Engine::start().await;
    engine.in_channel().await;
    let requests = [
        json!({ "op": "bots" }),
        json!({ "op": "mcp" }),
        json!({ "op": "devices" }),
        json!({ "op": "channels" }),
        json!({ "op": "change_mcp", "body": {
            "op": "add", "name": "Notes", "url": "https://mcp.example.com/mcp",
        } }),
        json!({ "op": "change_mcp", "body": { "op": "remove", "id": "a" } }),
    ];
    let causes = [
        None,
        Some("scheduled"),
        Some("check_back"),
        Some("bot_message"),
        Some("assignment"),
        Some("report"),
    ];
    for cause in causes {
        engine.start_turn(cause).await;
        let bots = engine.channel_unasked(&requests[0]).await;
        assert!(bots.is_ok(), "{cause:?}: {bots:?}");
    }

    engine.approve_kinds(&[]).await;
    let permissions = json!({ "bot_id": engine.bot, "permissions": { "manage": false } });
    let (status, saved) = engine.post(RpcMethod::AiPermissionsSet, &permissions).await;
    assert_eq!(status, 200, "{saved}");
    for cause in causes {
        engine.start_turn(cause).await;
        let before = engine.stored_rows().await;
        for request in &requests {
            let ended = engine.channel_unasked(request).await;
            assert_eq!(ended, Err(Fault::Forbidden), "{cause:?}: {request}");
        }
        assert_eq!(engine.stored_rows().await, before, "{cause:?}");
        assert_eq!(engine.servers().await, json!([]), "{cause:?}");
    }
    engine.finish().await;
}

/// The receiver of a sign-in that ended with `connected`.
fn ended(connected: bool) -> oneshot::Receiver<bool> {
    let (done, ended) = oneshot::channel();
    done.send(connected).expect("the receiver is held");
    ended
}

#[tokio::test]
async fn a_sign_in_asked_for_in_a_channel_waits_for_the_person_and_its_end() {
    let mut engine = Engine::start().await;
    engine.in_channel().await;
    let id = engine.add_server().await;
    let start = json!({ "op": "change_mcp_oauth", "body": { "op": "start", "id": id } });
    engine.approve_kinds(&[]).await;
    let asked = engine.channel_asks(&start).await;
    assert_eq!(engine.review(&asked).await, (start, Vec::new()));
    let denied = engine
        .state
        .chat
        .decide(engine.person.id, asked.approval, false)
        .await;
    denied.expect("deny the sign-in");
    let heard = asked.call.await.expect("the call does not panic");
    assert_eq!(heard, Err(Fault::Forbidden));

    let (done, ended) = oneshot::channel();
    let person = async {
        // Longer than the turn's checks while it waits.
        tokio::time::sleep(Duration::from_millis(600)).await;
        done.send(true).expect("the turn still waits");
    };
    let (heard, ()) = tokio::join!(engine.signed_in(ended), person);
    assert_eq!(heard, Ok(json!({ "status": "connected" }).to_string()));
    engine.finish().await;
}

#[tokio::test]
async fn a_sign_in_does_not_outlive_its_turn_or_the_device_that_started_it() {
    let engine = Engine::start().await;
    // The sender stays, as while the person is still at the provider.
    let (_open, waiting) = oneshot::channel();
    let revoked = async {
        let revoked = engine.state.auth.revoke(engine.person.id).await;
        revoked.expect("revoke the device");
    };
    let (heard, ()) = tokio::join!(engine.signed_in(waiting), revoked);
    assert_eq!(heard, Err(Fault::Unauthorized));

    sqlx::query("UPDATE croffle.sessions SET cancel_requested = true WHERE id = $1")
        .bind(engine.session)
        .execute(&engine.database.pool)
        .await
        .expect("stop the turn");
    let (_open, waiting) = oneshot::channel();
    let heard = engine.signed_in(waiting).await;
    assert_eq!(heard, Err(Fault::Conflict));
    // Nor does a success that arrives with the stop go through.
    let heard = engine.signed_in(ended(true)).await;
    assert_eq!(heard, Err(Fault::Conflict));
    engine.finish().await;
}

#[tokio::test]
async fn slack_is_connected_with_tokens_only_the_person_enters() {
    let engine = Engine::start().await;
    let body = json!({ "op": "save", "config": {
        "name": "Team", "provider": "slack", "owner": engine.bot, "enabled": true,
        "rooms": ["C0TESTROOM"], "users": ["U0TESTUSER"], "rules": { "mention": true },
    } });
    let asked = engine.ask(&body, false).await;
    let (request, fields) = engine.review(&asked).await;
    let mut normalized = body.clone();
    registry::open_answer_defaults(&mut normalized["config"]);
    assert_eq!(request["op"], "change_channels");
    assert_eq!(request["body"], normalized);
    assert_eq!(request["credentials"], true);
    assert_eq!(fields, ["app_token", "token"]);
    assert!(engine.calls().is_empty(), "a review contacts nobody");
    // A form that is not filled in as shown leaves the request open.
    for values in [
        json!({}),
        json!({ "token": SLACK_TOKEN }),
        json!({ "token": SLACK_TOKEN, "app_token": " " }),
        json!({ "token": SLACK_TOKEN, "app_token": SLACK_APP_TOKEN, "code": "1" }),
    ] {
        let body = json!({ "approval_id": asked.approval, "action": "approve", "values": values });
        assert_eq!(engine.post(RpcMethod::Manage, &body).await.0, 400);
    }
    assert!(engine.calls().is_empty() && !asked.call.is_finished());

    let values = json!({ "token": SLACK_TOKEN, "app_token": SLACK_APP_TOKEN });
    let (status, heard) = engine.approve(asked, values).await;
    assert_eq!(status, 200);
    assert_eq!(
        engine.calls(),
        [
            call("/api/auth.test", "Bearer xoxb-fake"),
            call("/api/apps.connections.open", "Bearer xapp-fake"),
        ]
    );
    let stored = engine.stored().await;
    assert_eq!(stored.identity, SLACK_BOT);
    assert_eq!(
        stored.sponsor, engine.person.id,
        "it acts for who approved it"
    );
    assert_eq!(stored.config.name, "Team");
    assert_eq!(stored.config.rooms, ["C0TESTROOM"]);
    assert_eq!(
        config(&stored)["grants"],
        json!([{ "bot": engine.bot, "send": true, "react": true, "history": true }]),
        "the answering bot's, as reviewed"
    );
    let secrets = registry::secrets(&engine.database.pool, &stored).expect("the sealed secrets");
    assert_eq!(
        [&*secrets.token, &*secrets.app_token],
        [SLACK_TOKEN, SLACK_APP_TOKEN]
    );
    // The turn learns what it needs for the next change.
    let expected = json!({ "ok": true, "id": stored.id, "revision": stored.revision });
    assert_eq!(heard, Ok(expected));
    engine.finish().await;
}

#[tokio::test]
async fn a_discord_change_keeps_the_token_and_every_other_setting() {
    let engine = Engine::start().await;
    let first = engine.add_discord().await;
    assert_eq!(first.identity, DISCORD_BOT);
    assert_eq!(token(&engine, &first), DISCORD_TOKEN);

    let rooms = json!(["100", "101"]);
    let mut changed = config(&first);
    changed["rooms"] = rooms.clone();
    let body = json!({
        "op": "patch", "id": first.id, "revision": first.revision, "config": { "rooms": rooms },
    });
    let asked = engine.ask(&body, false).await;
    let (_, fields) = engine.review(&asked).await;
    assert!(fields.is_empty(), "{fields:?}");
    let (status, heard) = engine.approve(asked, json!({})).await;
    assert_eq!((status, heard.is_ok()), (200, true));
    let second = engine.stored().await;
    assert_eq!(config(&second), changed);
    assert_eq!(second.id, first.id);
    assert_eq!(second.revision, first.revision + 1);
    assert_eq!(second.generation, first.generation);
    assert_eq!(token(&engine, &second), DISCORD_TOKEN);
    assert!(engine.calls().is_empty(), "no token to check");

    // A new token of the same bot, asked for by name.
    let body = json!({
        "op": "save", "id": second.id, "revision": second.revision, "config": changed,
    });
    let asked = engine.ask(&body, true).await;
    let (_, fields) = engine.review(&asked).await;
    assert_eq!(fields, ["token"]);
    let (status, _) = engine
        .approve(asked, json!({ "token": DISCORD_NEXT }))
        .await;
    assert_eq!(status, 200);
    let third = engine.stored().await;
    assert_eq!(token(&engine, &third), DISCORD_NEXT);
    assert_eq!(config(&third), changed);
    assert_eq!(
        engine.calls(),
        [call("/discord/users/@me", "Bot fake-discord-two")]
    );
    engine.finish().await;
}

#[tokio::test]
async fn a_change_of_an_outdated_connection_applies_nothing() {
    let engine = Engine::start().await;
    let read = engine.add_discord().await;
    let body = json!({
        "op": "patch", "id": read.id, "revision": read.revision, "config": { "all_users": true },
    });
    let asked = engine.ask(&body, false).await;

    // Someone changes it in Settings while the request waits.
    let mut settings = read.config.clone();
    settings.rate = 5;
    let (id, revision) = (Some(read.id.as_str()), Some(read.revision));
    let pool = &engine.database.pool;
    let meanwhile = registry::save(pool, engine.person.id, id, revision, settings, None)
        .await
        .expect("change the connection");

    let (status, heard) = engine.approve(asked, json!({})).await;
    assert_eq!(status, 409);
    assert_eq!(heard.err(), Some(Fault::Conflict));
    let stored = engine.stored().await;
    assert_eq!(stored.revision, meanwhile.revision);
    assert_eq!(config(&stored), config(&meanwhile));
    engine.finish().await;
}

#[tokio::test]
async fn refused_tokens_connect_nothing_and_replace_nothing() {
    let engine = Engine::start().await;
    let body = json!({ "op": "save", "config": engine.discord() });
    let asked = engine.ask(&body, false).await;
    let (status, heard) = engine
        .approve(asked, json!({ "token": "fake-unknown" }))
        .await;
    assert_eq!((status, heard.err()), (400, Some(Fault::Invalid)));
    let none = registry::list(&engine.database.pool).await.expect("list");
    assert!(none.is_empty());

    // A token of another bot cannot take the connection over.
    let first = engine.add_discord().await;
    let body = json!({
        "op": "save", "id": first.id, "revision": first.revision, "config": config(&first),
    });
    let asked = engine.ask(&body, true).await;
    let (status, heard) = engine
        .approve(asked, json!({ "token": DISCORD_OTHER }))
        .await;
    assert_eq!((status, heard.err()), (409, Some(Fault::Conflict)));
    let kept = engine.stored().await;
    assert_eq!(kept.revision, first.revision);
    assert_eq!(token(&engine, &kept), DISCORD_TOKEN);
    engine.finish().await;
}
