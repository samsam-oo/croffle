//! Slack and Discord set up by a permitted bot's turn that answers a
//! message typed in the app, from [`tools::execute`] over the engine's own
//! HTTP server to a loopback platform: the person's device enters the
//! tokens, and the turn, the event log, and the database never get them.
//! Also sign-ins asked for in a channel whose server the bot loses, and who
//! may still go on once a sign-in ended; the rest of channel turns is in
//! `channels/conversation/tests/app.rs`, whole sign-ins in the integration
//! tests (`mcp_oauth.rs`).
//! The other requests are in the integration tests (`manage_tools.rs`).

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use croffle_proto::v1;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use url::Url;

use super::dispatch::Plan;
use super::{Origin, execute_channel, signed_in, starts_mcp_sign_in};
use crate::ai::tools::{self, Context, Focus};
use crate::auth::{Auth, Credentials, Kind};
use crate::channels::registry::{self, Connection};
use crate::channels::testing::{Database, Loopback};
use crate::config::ApprovalMode;
use crate::http::{self, AppState};
use crate::ingress::IngressPolicy;
use crate::{Fault, outbound, server};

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
        let (status, saved) = engine.post("/api/ai/permissions", &permit).await;
        assert_eq!(status, 200, "{saved}");
        engine
    }

    /// Moves on to a running turn of a new channel conversation of the bot.
    async fn in_channel(&mut self) {
        self.session = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
             VALUES ($1, false, 'Channel', true) RETURNING id",
        )
        .bind(self.bot)
        .fetch_one(&self.database.pool)
        .await
        .expect("add a channel conversation");
        let started = v1::Event {
            kind: "ai_started".to_owned(),
            bot_id: self.bot,
            session_id: self.session,
            ..v1::Event::default()
        };
        let started = self.state.events.append(self.device, started).await;
        self.turn = started.expect("event").cursor;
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
        let (status, listed) = self.post("/api/mcp", &add).await;
        assert_eq!(status, 200, "{listed}");
        listed["servers"][0]["id"].clone()
    }

    /// What the turn learns of the sign-in to server `id` that the person's
    /// device started and that ends as `ended` tells.
    async fn signed_in(
        &self,
        origin: Origin,
        id: &Value,
        ended: oneshot::Receiver<bool>,
    ) -> Result<String, Fault> {
        let start = json!({ "op": "change_mcp_oauth", "body": { "op": "start", "id": id } });
        let plan = Plan::parse(start).unwrap_or_else(|fault| panic!("{fault}"));
        let context = Context {
            pool: &self.state.pool,
            events: &self.state.events,
            nodes: &self.state.nodes,
            channels: &self.state.channels,
            device: self.device,
            session: self.session,
            bot: self.bot,
            turn: self.turn,
            approval_mode: ApprovalMode::Auto,
            calls: None,
        };
        let waited = signed_in(&context, origin, self.person.id, &plan, ended);
        tokio::time::timeout(WAIT, waited)
            .await
            .expect("the wait ends in time")
    }

    /// Sends the channel request `body` in the turn, under automatic
    /// approval; answers once it waits.
    async fn ask(&self, body: &Value, credentials: bool) -> Asked {
        let mut request = json!({ "op": "change_channels", "body": body });
        if credentials {
            request["credentials"] = true.into();
        }
        let state = self.state.clone();
        let (device, session, bot, turn) = (self.device, self.session, self.bot, self.turn);
        let call = tokio::spawn(async move {
            let context = Context {
                pool: &state.pool,
                events: &state.events,
                nodes: &state.nodes,
                channels: &state.channels,
                device,
                session,
                bot,
                turn,
                approval_mode: ApprovalMode::Auto,
                calls: None,
            };
            let action = format!("/manage {request}");
            tools::execute(&context, &Focus::default(), &action)
                .await
                .map(|output| output.text)
        });
        let approval = self.pending("/manage change_channels").await;
        Asked { call, approval }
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

    async fn post(&self, path: &str, body: &Value) -> (u16, Value) {
        let response = outbound::client()
            .expect("client")
            .post(format!("http://{}{path}", self.addr))
            .bearer_auth(&self.person.key)
            .json(body)
            .send()
            .await
            .expect("an answer");
        let status = response.status().as_u16();
        let text = response.text().await.expect("a body");
        (status, serde_json::from_str(&text).expect("JSON body"))
    }

    /// The request shown to the person, and the names of the fields they
    /// have to fill in, sorted.
    async fn review(&self, asked: &Asked) -> (Value, Vec<String>) {
        let body = json!({ "approval_id": asked.approval, "action": "review" });
        let (status, shown) = self.post("/api/manage", &body).await;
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
        let (status, answer) = self.post("/api/manage", &body).await;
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

#[tokio::test]
async fn a_sign_in_asked_for_in_a_channel_ends_when_the_bot_loses_the_server() {
    let mut engine = Engine::start().await;
    engine.in_channel().await;
    let id = engine.add_server().await;

    let start = json!({ "op": "change_mcp_oauth", "body": { "op": "start", "id": id } });
    let action = format!("/manage {start}");
    let state = engine.state.clone();
    let (device, session, bot, turn) = (engine.device, engine.session, engine.bot, engine.turn);
    let call = tokio::spawn(async move {
        let context = Context {
            pool: &state.pool,
            events: &state.events,
            nodes: &state.nodes,
            channels: &state.channels,
            device,
            session,
            bot,
            turn,
            approval_mode: ApprovalMode::Auto,
            calls: None,
        };
        // Not through the app's own entry; a sign-in waits whoever asks.
        let refused = tools::execute(&context, &Focus::default(), &action).await;
        assert_eq!(refused.err(), Some(Fault::Forbidden));
        execute_channel(&context, &action).await
    });
    let approval = engine.pending("/manage change_mcp_oauth").await;
    let asked = Asked { call, approval };
    assert_eq!(engine.review(&asked).await.0, start);
    let assign = json!({ "op": "assign", "id": id, "bot_ids": [] });
    assert_eq!(engine.post("/api/mcp", &assign).await.0, 200);
    let (status, heard) = engine.approve(asked, json!({})).await;
    assert_eq!((status, heard.err()), (400, Some(Fault::Invalid)));
    engine.finish().await;
}

/// The receiver of a sign-in that ended with `connected`.
fn ended(connected: bool) -> oneshot::Receiver<bool> {
    let (done, ended) = oneshot::channel();
    done.send(connected).expect("the receiver is held");
    ended
}

#[tokio::test]
async fn a_channel_turn_goes_on_only_with_a_server_the_bot_still_has() {
    let mut engine = Engine::start().await;
    engine.in_channel().await;
    let id = engine.add_server().await;
    let connected = Ok(r#"{"status":"connected"}"#.to_owned());
    let heard = engine.signed_in(Origin::Channel, &id, ended(true)).await;
    assert_eq!(heard, connected);

    let assign = json!({ "op": "assign", "id": id, "bot_ids": [] });
    assert_eq!(engine.post("/api/mcp", &assign).await.0, 200);
    let heard = engine.signed_in(Origin::Channel, &id, ended(true)).await;
    assert_eq!(heard, Err(Fault::Invalid));
    engine.finish().await;
}

#[tokio::test]
async fn a_sign_in_does_not_outlive_its_turn_or_the_device_that_started_it() {
    let engine = Engine::start().await;
    let id = json!("a");
    // The sender stays, as while the person is still at the provider.
    let (_open, waiting) = oneshot::channel();
    let revoked = async {
        let revoked = engine.state.auth.revoke(engine.person.id).await;
        revoked.expect("revoke the device");
    };
    let (heard, ()) = tokio::join!(engine.signed_in(Origin::App, &id, waiting), revoked);
    assert_eq!(heard, Err(Fault::Unauthorized));

    sqlx::query("UPDATE croffle.sessions SET cancel_requested = true WHERE id = $1")
        .bind(engine.session)
        .execute(&engine.database.pool)
        .await
        .expect("stop the turn");
    let (_open, waiting) = oneshot::channel();
    let heard = engine.signed_in(Origin::App, &id, waiting).await;
    assert_eq!(heard, Err(Fault::Conflict));
    // Nor does a success that arrives with the stop go through.
    let heard = engine.signed_in(Origin::App, &id, ended(true)).await;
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
        assert_eq!(engine.post("/api/manage", &body).await.0, 400);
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
