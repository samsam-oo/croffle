//! The `/ws` event stream over real TCP: handshake rules, authentication,
//! malformed frames, revocation, AI turns stored as events and replayed
//! across devices, the bounded first load of a long log, replies of
//! several bots on one connection, shared approvals (none in the default
//! automatic approval mode), typed channel commands treated as chat, and
//! channel messages kept off every device.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use croffle_engine::ai::{Ai, tools};
use croffle_engine::auth::{Auth, Credentials, DeviceInfo, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::chat::Chat;
use croffle_engine::db::PgPool;
use croffle_engine::events::Events;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::nodes::Hub;
use croffle_engine::socket::PROTOCOL;
use croffle_engine::{Fault, db};
use croffle_proto::v1::envelope::Payload;
use croffle_proto::v1::{self, Envelope};
use croffle_proto::{MAX_ENVELOPE_BYTES, decode_envelope, encode_envelope};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::{
    HeaderName, ORIGIN, SEC_WEBSOCKET_PROTOCOL, USER_AGENT,
};
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::chat::{Linked, linked};
use crate::fakes::{self, Fakes, TOKEN_A, TOKEN_B};
use crate::support::{self, Harness, TestDb, TestServer, create_bot, request, request_with_body};

mod accounts;
mod friends_tools;
mod friends_turns;
mod reads;

/// Longest wait for one frame; covers the revocation poll.
const WAIT: Duration = Duration::from_secs(15);
const POLICY: u16 = 1008;
const INVALID: u16 = 1007;

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Opens `/ws` with `headers`, or returns the refused handshake's status.
async fn handshake(
    addr: SocketAddr,
    path: &str,
    headers: &[(HeaderName, &str)],
) -> Result<Ws, u16> {
    let mut request = format!("ws://{addr}{path}")
        .into_client_request()
        .expect("valid client request");
    for (name, value) in headers {
        request.headers_mut().insert(
            name.clone(),
            HeaderValue::from_str(value).expect("valid header value"),
        );
    }
    match connect_async(request).await {
        Ok((ws, _)) => Ok(ws),
        Err(WsError::Http(response)) => Err(response.status().as_u16()),
        Err(other) => panic!("handshake failed without a response: {other}"),
    }
}

async fn pair(auth: &Auth, kind: Kind, host: u8) -> Credentials {
    let token = auth.issue(kind).await.expect("issue pairing token");
    auth.redeem(&token, kind, IpAddr::from([127, 0, 0, host]))
        .await
        .expect("redeem pairing token")
}

fn authenticate(key: &str, cursor: i64) -> Payload {
    Payload::Authenticate(v1::Authenticate {
        key: key.to_owned(),
        cursor,
    })
}

fn send_chat(session_id: i64, text: &str) -> Payload {
    Payload::SendChat(v1::SendChat {
        session_id,
        text: text.to_owned(),
        model_override: None,
        image_ids: Vec::new(),
        file_ids: Vec::new(),
        reply_to: 0,
    })
}

fn encode(payload: Payload) -> Vec<u8> {
    encode_envelope(&Envelope {
        payload: Some(payload),
    })
    .expect("valid envelope")
}

struct Client(Ws);

impl Client {
    async fn open(addr: SocketAddr) -> Self {
        Self(
            handshake(addr, "/ws", &[(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)])
                .await
                .expect("upgrade accepted"),
        )
    }

    /// Authenticates and collects the replay up to `Ready`.
    async fn connect(
        addr: SocketAddr,
        key: &str,
        cursor: i64,
    ) -> (Self, Vec<v1::Event>, v1::Ready) {
        Self::open(addr).await.authenticated(key, cursor).await
    }

    /// Authenticates an opened connection and collects the replay up to
    /// `Ready`.
    async fn authenticated(mut self, key: &str, cursor: i64) -> (Self, Vec<v1::Event>, v1::Ready) {
        self.send(authenticate(key, cursor)).await;
        let mut events = Vec::new();
        loop {
            match self.next().await {
                Payload::Event(event) => events.push(event),
                Payload::Ready(ready) => return (self, events, ready),
                other => panic!("unexpected frame during replay: {other:?}"),
            }
        }
    }

    async fn send(&mut self, payload: Payload) {
        self.raw(Message::Binary(encode(payload).into())).await;
    }

    async fn raw(&mut self, message: Message) {
        self.0.send(message).await.expect("send frame");
    }

    async fn frame(&mut self) -> Option<Message> {
        tokio::time::timeout(WAIT, self.0.next())
            .await
            .expect("frame arrives in time")
            .and_then(Result::ok)
    }

    async fn next(&mut self) -> Payload {
        loop {
            match self.frame().await {
                Some(Message::Binary(bytes)) => {
                    return decode_envelope(&bytes)
                        .expect("engine sends valid envelopes")
                        .payload
                        .expect("payload set");
                }
                Some(Message::Ping(_) | Message::Pong(_)) => {}
                other => panic!("expected a binary frame, got {other:?}"),
            }
        }
    }

    /// Frames up to and including the first one `last` accepts.
    async fn until(&mut self, last: impl Fn(&Payload) -> bool) -> Vec<Payload> {
        let mut frames = Vec::new();
        loop {
            let payload = self.next().await;
            let done = last(&payload);
            frames.push(payload);
            if done {
                return frames;
            }
        }
    }

    /// Expects an `Error` with `code`, then a close frame with `close`.
    async fn refused(mut self, code: &str, close: u16) {
        assert_eq!(
            self.next().await,
            Payload::Error(v1::Error {
                code: code.to_owned()
            })
        );
        match self.frame().await {
            Some(Message::Close(Some(frame))) => assert_eq!(u16::from(frame.code), close),
            other => panic!("expected a close frame, got {other:?}"),
        }
    }

    /// Expects the engine to end the connection without another envelope.
    async fn ended(mut self) {
        match self.frame().await {
            None | Some(Message::Close(_)) => {}
            other => panic!("expected the connection to end, got {other:?}"),
        }
    }

    /// Round-trips a ping and returns every frame that arrived before it.
    async fn settle(&mut self, nonce: u64) -> Vec<Payload> {
        let pong = Payload::Ping(v1::Ping { nonce });
        self.send(pong.clone()).await;
        let mut frames = self.until(|payload| *payload == pong).await;
        frames.pop();
        frames
    }

    async fn close(mut self) {
        self.0.close(None).await.expect("close handshake");
    }
}

fn events(frames: &[Payload]) -> Vec<&v1::Event> {
    frames
        .iter()
        .filter_map(|payload| match payload {
            Payload::Event(event) => Some(event),
            _ => None,
        })
        .collect()
}

fn is_kind(kind: &'static str) -> impl Fn(&Payload) -> bool {
    move |payload| matches!(payload, Payload::Event(event) if event.kind == kind)
}

fn last_event(frames: &[Payload]) -> &v1::Event {
    events(frames).pop().expect("an event arrived")
}

/// The events of `session_id` among `frames`.
fn session_events(frames: &[Payload], session_id: i64) -> Vec<v1::Event> {
    events(frames)
        .into_iter()
        .filter(|event| event.session_id == session_id)
        .cloned()
        .collect()
}

/// Checks one AI turn of `text` in `session_id` by `actor`: `user`,
/// `ai_started`, streamed `ai_delta`s that start the reply, and the reply
/// `reply` as `assistant_part`s and the final `assistant`; returns them.
fn ai_turn(
    frames: &[Payload],
    session_id: i64,
    actor: i64,
    text: &str,
    reply: &str,
) -> Vec<v1::Event> {
    let turn = session_events(frames, session_id);
    let kinds: Vec<&str> = turn.iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(kinds[..2], ["user", "ai_started"], "{kinds:?}");
    assert_eq!(kinds.last(), Some(&"assistant"), "{kinds:?}");
    assert!(
        kinds[2..kinds.len() - 1]
            .iter()
            .all(|kind| ["ai_delta", "assistant_part"].contains(kind)),
        "{kinds:?}"
    );
    assert_eq!(turn[0].text, text);
    assert_started(&turn[0], &turn[1]);
    let text_of = |kinds: &[&str]| -> String {
        turn.iter()
            .filter(|event| kinds.contains(&event.kind.as_str()))
            .map(|event| event.text.as_str())
            .collect()
    };
    assert_eq!(text_of(&["assistant_part", "assistant"]), reply);
    let streamed = text_of(&["ai_delta"]);
    assert!(reply.starts_with(&streamed), "deltas start the reply");
    for event in &turn {
        assert_eq!(event.actor_id, actor);
        assert_eq!(event.approval_id, 0);
    }
    turn
}

/// Checks that `started` starts the turn of the message `user`: with empty
/// text, or naming `user` by its cursor when the message arrived before
/// the turn ahead of it let go of the session.
fn assert_started(user: &v1::Event, started: &v1::Event) {
    assert_eq!(
        (user.kind.as_str(), started.kind.as_str()),
        ("user", "ai_started")
    );
    assert!(
        started.text.is_empty() || started.text == user.cursor.to_string(),
        "{:?} starts the turn of {}",
        started.text,
        user.cursor
    );
}

/// Checks one turn of `text` in `session_id` by `actor` for a bot without
/// an AI: `user`, its `ai_started`, and `ai_failed` with `unauthorized`;
/// no reply.
fn unanswered(frames: &[Payload], session_id: i64, actor: i64, text: &str) {
    let turn = session_events(frames, session_id);
    let seen: Vec<(&str, &str)> = turn
        .iter()
        .map(|event| (event.kind.as_str(), event.text.as_str()))
        .collect();
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert_started(&turn[0], &turn[1]);
    assert_eq!(
        seen,
        [
            ("user", text),
            ("ai_started", seen[1].1),
            ("ai_failed", "unauthorized")
        ]
    );
    for event in &turn {
        assert_eq!(event.actor_id, actor);
        assert_eq!(event.approval_id, 0);
    }
}

/// A migrated database served with the fake vendor CLIs of
/// [`crate::fakes`] as its AI.
struct AiHarness {
    db: TestDb,
    pool: PgPool,
    fakes: Fakes,
    server: TestServer,
}

impl AiHarness {
    async fn start() -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        let fakes = Fakes::new();
        fakes.install();
        let ai = Ai::new(fakes.home()).with_bins(fakes.codex(), fakes.claude());
        let server = TestServer::serve(
            http::router(AppState::with_ai(pool.clone(), ai)),
            IngressPolicy::default(),
        )
        .await;
        Self {
            db,
            pool,
            fakes,
            server,
        }
    }

    fn addr(&self) -> SocketAddr {
        self.server.addr()
    }

    /// As the device with `key`, makes a signed-in Claude Code account
    /// holding `token` the only AI account of `bot`.
    async fn claude(&self, key: &str, bot: i64, token: &str) {
        let bearer = format!("Authorization: Bearer {key}");
        let headers = ["Content-Type: application/json", bearer.as_str()];
        let added = request_with_body(
            self.addr(),
            "POST",
            "/api/ai/accounts",
            &headers,
            &json!({"provider": "claude", "label": fakes::tag(token)}).to_string(),
        )
        .await;
        assert_eq!(added.status, 201, "{added:?}");
        let account = serde_json::from_str::<Value>(&added.body).expect("JSON")["id"]
            .as_i64()
            .expect("numeric account ID");
        let dir: String = sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1")
            .bind(account)
            .fetch_one(&self.pool)
            .await
            .expect("read account directory");
        self.fakes.sign_in("claude", &dir, token);
        let chosen = request_with_body(
            self.addr(),
            "POST",
            "/api/ai/settings",
            &headers,
            &json!({
                "bot_id": bot,
                "steps": [{"provider": "claude", "account_id": account, "model": ""}],
            })
            .to_string(),
        )
        .await;
        assert_eq!(chosen.status, 200, "{chosen:?}");
    }

    async fn finish(self) {
        self.server.stop().await;
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

#[tokio::test]
async fn handshake_requires_the_subprotocol_and_same_origin() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let protocol = || (SEC_WEBSOCKET_PROTOCOL, PROTOCOL);

    assert_eq!(handshake(addr, "/ws", &[]).await.err(), Some(400));
    assert_eq!(
        handshake(addr, "/ws", &[(SEC_WEBSOCKET_PROTOCOL, "croffle.v2")])
            .await
            .err(),
        Some(400)
    );
    assert_eq!(
        handshake(addr, "/ws?key=00", &[protocol()]).await.err(),
        Some(400)
    );
    for origin in ["http://engine.example", "null", "https://127.0.0.1"] {
        assert_eq!(
            handshake(addr, "/ws", &[protocol(), (ORIGIN, origin)])
                .await
                .err(),
            Some(403),
            "{origin}"
        );
    }
    // A plain HTTP request to the socket route is refused, not upgraded.
    let plain = crate::support::get(addr, "/ws").await;
    assert_eq!(plain.status, 400, "{plain:?}");

    let own = format!("http://{addr}");
    let same = handshake(addr, "/ws", &[protocol(), (ORIGIN, own.as_str())])
        .await
        .expect("same-origin upgrade accepted");
    Client(same).close().await;
    Client::open(addr).await.close().await;
    harness.finish().await;
}

#[tokio::test]
async fn unauthorized_credentials_are_refused() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let auth = Auth::new(harness.pool.clone());

    let mut client = Client::open(addr).await;
    client.send(authenticate(&"0".repeat(64), 0)).await;
    client.refused("unauthorized", POLICY).await;

    let node = pair(&auth, Kind::Node, 1).await;
    let mut client = Client::open(addr).await;
    client.send(authenticate(&node.key, 0)).await;
    client.refused("forbidden", POLICY).await;

    let revoked = pair(&auth, Kind::Device, 2).await;
    auth.revoke(revoked.id).await.expect("revoke device");
    let mut client = Client::open(addr).await;
    client.send(authenticate(&revoked.key, 0)).await;
    client.refused("unauthorized", POLICY).await;

    // A cursor beyond the log is refused before any replay.
    let device = pair(&auth, Kind::Device, 3).await;
    let mut client = Client::open(addr).await;
    client.send(authenticate(&device.key, i64::MAX)).await;
    client.refused("conflict", POLICY).await;

    harness.finish().await;
}

#[tokio::test]
async fn malformed_frames_end_the_connection() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let auth = Auth::new(harness.pool.clone());
    let device = pair(&auth, Kind::Device, 1).await;

    // Before authentication: garbage, text, an upper-case key that fails
    // wire validation, and any payload other than Authenticate.
    let mut key = b"\x22\x09\x0a\x07".to_vec();
    key.extend_from_slice(b"NOT-HEX");
    for first in [
        Message::Binary(vec![0xff, 0xff].into()),
        Message::Text("{}".into()),
        Message::Binary(key.into()),
        Message::Binary(encode(Payload::Ping(v1::Ping { nonce: 7 })).into()),
    ] {
        let mut client = Client::open(addr).await;
        client.raw(first).await;
        client.refused("invalid", INVALID).await;
    }

    // After authentication: pings echo, then an unknown field, a second
    // Authenticate, and engine-only payloads are refused.
    let mut noncanonical = encode(Payload::Ping(v1::Ping { nonce: 5 }));
    noncanonical.extend_from_slice(&[0x78, 0x01]);
    for bad in [
        Message::Binary(noncanonical.into()),
        Message::Binary(encode(authenticate(&device.key, 0)).into()),
        Message::Binary(
            encode(Payload::Ready(v1::Ready {
                device_id: device.id,
                cursor: 0,
                chat_account_override: true,
                chat_images: true,
                chat_files: true,
                chat_replies: true,
                chat_branches: true,
            }))
            .into(),
        ),
    ] {
        let (mut client, _, _) = Client::connect(addr, &device.key, 0).await;
        assert_eq!(client.settle(42).await, Vec::new());
        client.raw(bad).await;
        client.refused("invalid", INVALID).await;
    }

    // Oversized frames are cut off by the transport.
    let (mut client, _, _) = Client::connect(addr, &device.key, 0).await;
    client
        .raw(Message::Binary(vec![0; MAX_ENVELOPE_BYTES + 1].into()))
        .await;
    client.ended().await;

    harness.finish().await;
}

#[tokio::test]
async fn revoked_devices_are_disconnected() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let auth = Auth::new(harness.pool.clone());
    let device = pair(&auth, Kind::Device, 1).await;
    let other = pair(&auth, Kind::Device, 2).await;

    let (revoked, _, ready) = Client::connect(addr, &device.key, 0).await;
    assert_eq!(ready.device_id, device.id);
    let (mut kept, _, _) = Client::connect(addr, &other.key, ready.cursor).await;
    auth.revoke(device.id).await.expect("revoke device");
    revoked.refused("unauthorized", POLICY).await;

    assert_eq!(kept.settle(1).await, Vec::new(), "other devices stay");
    kept.close().await;
    harness.finish().await;
}

const FIREFOX_ON_LINUX: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0";
const SAFARI_ON_IPHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) \
    AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1";

/// Opens `/ws` with `user_agent`, if any, through the trusted proxy of
/// [`Harness::behind_proxy`] for `client`.
async fn open_from(addr: SocketAddr, client: IpAddr, user_agent: Option<&str>) -> Client {
    let forwarded = support::forwarded(client);
    let mut headers = vec![(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)];
    headers.extend(
        forwarded
            .iter()
            .map(|(name, value)| (HeaderName::from_static(name), value.as_str())),
    );
    headers.extend(user_agent.map(|agent| (USER_AGENT, agent)));
    Client(
        handshake(addr, "/ws", &headers)
            .await
            .expect("upgrade accepted"),
    )
}

/// The listed device or node `id`.
async fn listed(auth: &Auth, id: i64) -> DeviceInfo {
    auth.devices()
        .await
        .expect("list devices")
        .into_iter()
        .find(|device| device.id == id)
        .expect("the device is listed")
}

#[tokio::test]
async fn connections_record_the_latest_address_and_client() {
    let harness = Harness::behind_proxy().await;
    let addr = harness.addr();
    let auth = Auth::new(harness.pool.clone());
    let device = pair(&auth, Kind::Device, 1).await;
    let node = pair(&auth, Kind::Node, 2).await;
    let paired = auth.devices().await.expect("list devices");
    // Documentation addresses (RFC 5737, RFC 3849).
    let lan = IpAddr::from([198, 51, 100, 7]);
    let v6 = IpAddr::from([0x2001, 0xdb8, 0, 0, 0, 0, 0, 0x10]);

    // Refused credentials record nothing.
    for (key, code) in [(&node.key, "forbidden"), (&"0".repeat(64), "unauthorized")] {
        let mut client = open_from(addr, lan, Some(FIREFOX_ON_LINUX)).await;
        client.send(authenticate(key, 0)).await;
        client.refused(code, POLICY).await;
    }
    assert_eq!(auth.devices().await.expect("list devices"), paired);

    // An authenticated connection records the forwarded address, the
    // coarse client, and when, before the engine answers `Ready`.
    let before = support::database_millis(&harness.pool).await;
    let (mut first, _, ready) = open_from(addr, v6, Some(FIREFOX_ON_LINUX))
        .await
        .authenticated(&device.key, 0)
        .await;
    let after = support::database_millis(&harness.pool).await;
    let connected = listed(&auth, device.id).await;
    let at = connected.last_connected_at.expect("connection time");
    assert!((before..=after).contains(&at), "{connected:?}");
    assert_eq!(
        connected,
        DeviceInfo {
            last_ip: Some(v6),
            client: Some("Firefox on Linux".to_owned()),
            last_connected_at: Some(at),
            ..paired[0].clone()
        }
    );
    assert_eq!(listed(&auth, node.id).await, paired[1], "nodes untouched");

    // Traffic on the connection records nothing more, and access is as
    // before.
    assert_eq!(first.settle(1).await, Vec::new());
    assert_eq!(listed(&auth, device.id).await, connected);

    // The next connection replaces both; an absent client is not kept.
    let (second, _, _) = open_from(addr, lan, None)
        .await
        .authenticated(&device.key, ready.cursor)
        .await;
    let latest = listed(&auth, device.id).await;
    assert!(
        latest.last_connected_at.is_some_and(|later| later >= at),
        "{latest:?}"
    );
    assert_eq!(
        (latest.last_ip, latest.client, latest.paired_at),
        (Some(lan), None, connected.paired_at)
    );
    assert_eq!(first.settle(2).await, Vec::new(), "the first stays open");
    first.close().await;
    second.close().await;
    harness.finish().await;
}

/// Obviously fake key of a device paired before the upgrade.
const LEGACY_KEY: &str = "1111111111111111111111111111111111111111111111111111111111111111";

#[tokio::test]
async fn devices_paired_before_the_upgrade_gain_details_when_they_connect() {
    let test_db = TestDb::create().await;
    let pool = test_db.pool().await;
    // The last migration without device details.
    db::migrator()
        .run_to(21, pool.raw())
        .await
        .expect("migrate to before the device details");
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash, created_at) \
         VALUES ('device', sha256(decode($1, 'hex')), timestamptz '2026-01-02 03:04:05.678+00') \
         RETURNING id",
    )
    .bind(LEGACY_KEY)
    .fetch_one(&pool)
    .await
    .expect("insert a legacy device");
    db::migrate(&pool).await.expect("upgrade the database");
    let server = TestServer::start(pool.clone()).await;
    let harness = Harness {
        db: test_db,
        pool,
        server,
    };
    let addr = harness.addr();
    let bearer = format!("Authorization: Bearer {LEGACY_KEY}");
    let listing = || async {
        let response = request(addr, "GET", "/api/devices", &[&bearer]).await;
        assert_eq!(response.status, 200, "{response:?}");
        let mut devices: Vec<Value> = serde_json::from_str(&response.body).expect("JSON list");
        assert_eq!(devices.len(), 1, "{devices:?}");
        devices.remove(0)
    };

    // Its pairing time survives; what was never recorded is unknown.
    let legacy = listing().await;
    assert_eq!(legacy["id"], id, "{legacy}");
    assert_eq!(legacy["paired_at"], 1_767_323_045_678_i64, "{legacy}");
    for field in ["last_ip", "client", "last_connected_at"] {
        assert_eq!(legacy[field], Value::Null, "{field}: {legacy}");
    }

    // Its key still works, and connecting fills in the details.
    let mut client = Client(
        handshake(
            addr,
            "/ws",
            &[
                (SEC_WEBSOCKET_PROTOCOL, PROTOCOL),
                (USER_AGENT, SAFARI_ON_IPHONE),
            ],
        )
        .await
        .expect("upgrade accepted"),
    );
    let ready;
    (client, _, ready) = client.authenticated(LEGACY_KEY, 0).await;
    assert_eq!(ready.device_id, id);
    let connected = listing().await;
    assert_eq!(connected["paired_at"], legacy["paired_at"], "{connected}");
    assert_eq!(connected["last_ip"], "127.0.0.1", "{connected}");
    assert_eq!(connected["client"], "Safari on iPhone", "{connected}");
    assert!(connected["last_connected_at"].is_i64(), "{connected}");
    client.close().await;
    harness.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn chat_streams_and_replays_across_devices() {
    let harness = AiHarness::start().await;
    let addr = harness.addr();
    let auth = Auth::new(harness.pool.clone());
    let first = pair(&auth, Kind::Device, 1).await;
    let second = pair(&auth, Kind::Device, 2).await;

    let (empty, history, ready) = Client::connect(addr, &first.key, 0).await;
    assert!(history.is_empty(), "{history:?}");
    assert_eq!(ready.cursor, 0);
    empty.close().await;

    let (mut a, history, ready) = Client::connect(addr, &first.key, ready.cursor).await;
    assert!(history.is_empty(), "{history:?}");
    assert_eq!(ready.cursor, 0);
    assert_eq!(ready.device_id, first.id);
    // The engine takes a conversation's account choice; clients may offer it.
    assert!(ready.chat_account_override, "{ready:?}");
    // So may images, files and replies.
    assert!(
        ready.chat_images && ready.chat_files && ready.chat_replies,
        "{ready:?}"
    );
    // Only the explicit creation reaches the live socket and the next replay.
    let session_id = create_bot(addr, &first.key, "Atlas").await;
    assert!(session_id > 0);
    let live = a.until(is_kind("session")).await;
    let [Payload::Event(bot), Payload::Event(session)] = &live[..] else {
        panic!("expected only bot and session: {live:?}");
    };
    assert_eq!(bot.kind, "bot");
    assert_eq!(bot.text, "Atlas");
    assert_eq!(bot.actor_id, first.id);
    assert_eq!(session.bot_id, bot.bot_id);
    assert_eq!(session.session_id, session_id);
    let (mut b, replay, ready_b) = Client::connect(addr, &second.key, 0).await;
    assert_eq!(replay.len(), 2);
    assert_eq!(&replay[0], bot);
    assert_eq!(&replay[1], session);
    assert_eq!(ready_b.device_id, second.id);
    assert_eq!(ready_b.cursor, session.cursor);

    // Choosing the bot's AI is one stored change, live on every device.
    harness.claude(&first.key, bot.bot_id, TOKEN_A).await;
    let changed = a.until(is_kind("settings_changed")).await;
    let [Payload::Event(chosen)] = &changed[..] else {
        panic!("only the settings change: {changed:?}");
    };
    let chosen = chosen.clone();
    assert!(chosen.cursor > ready_b.cursor);
    assert_eq!(
        (chosen.bot_id, chosen.session_id, chosen.actor_id),
        (bot.bot_id, 0, first.id)
    );
    assert_eq!(
        b.until(is_kind("settings_changed")).await,
        [Payload::Event(chosen.clone())]
    );

    a.send(send_chat(session_id, "hello there world")).await;
    let frames = a.until(is_kind("assistant")).await;
    assert!(
        frames
            .iter()
            .all(|payload| matches!(payload, Payload::Event(_))),
        "only stored events reach the sender: {frames:?}"
    );
    let chat = ai_turn(
        &frames,
        session_id,
        first.id,
        "hello there world",
        "Hello from alpha",
    );
    assert!(chat.iter().all(|event| event.cursor > chosen.cursor));
    assert!(
        harness
            .fakes
            .record("turn-claude-alpha")
            .contains("hello there world"),
        "the CLI got the message"
    );
    let turn: Option<i64> =
        sqlx::query_scalar("SELECT ai_turn FROM croffle.sessions WHERE id = $1")
            .bind(session_id)
            .fetch_one(&harness.pool)
            .await
            .expect("read turn");
    assert_eq!(turn, None, "the ended turn is cleared");

    // Live on the other device: the very same events.
    let live = b.until(is_kind("assistant")).await;
    assert_eq!(
        live,
        chat.iter().cloned().map(Payload::Event).collect::<Vec<_>>()
    );

    // Errors are reported without ending the connection.
    a.send(send_chat(i64::MAX, "hello")).await;
    assert_eq!(
        a.next().await,
        Payload::Error(v1::Error {
            code: "invalid".to_owned()
        })
    );
    assert_eq!(a.settle(9).await, Vec::new());

    // Fresh connections load the recent tail, here the whole short log, or
    // resume after a cursor.
    let (c, all, ready_c) = Client::connect(addr, &second.key, 0).await;
    let mut since = vec![chosen];
    since.extend(chat.iter().cloned());
    let mut expected = replay;
    expected.extend(since.iter().cloned());
    assert_eq!(all, expected);
    assert_eq!(ready_c.cursor, chat[chat.len() - 1].cursor);
    let (d, resumed, _) = Client::connect(addr, &first.key, ready_b.cursor).await;
    assert_eq!(resumed, since);

    for client in [a, b, c, d] {
        client.close().await;
    }
    harness.finish().await;
}

#[tokio::test]
async fn approvals_are_shared_and_first_decision_wins() {
    let harness = Harness::manual().await;
    let addr = harness.addr();
    let auth = Auth::new(harness.pool.clone());
    let first = pair(&auth, Kind::Device, 1).await;
    let second = pair(&auth, Kind::Device, 2).await;
    let session_id = create_bot(addr, &first.key, "Atlas").await;
    let (mut a, _, _) = Client::connect(addr, &first.key, 0).await;
    let (mut b, _, _) = Client::connect(addr, &second.key, 0).await;

    // An ordinary action is released at once; without a connected node it
    // ends with an `unavailable` error event.
    a.send(send_chat(session_id, "/run pwd")).await;
    let result = last_event(&a.until(is_kind("error")).await).clone();
    assert_eq!(result.text, Fault::Unavailable.code());
    assert_eq!(result.approval_id, 0);
    assert_eq!(result.actor_id, first.id);

    // A risky action waits for any device's approval.
    let risky = "/run rm -rf /tmp/croffle-socket-test";
    a.send(send_chat(session_id, risky)).await;
    let requested = last_event(&a.until(is_kind("approval_requested")).await).clone();
    assert!(requested.approval_id > 0);
    assert_eq!(requested.text, risky);
    let seen = b.until(is_kind("approval_requested")).await;
    assert_eq!(last_event(&seen), &requested);

    b.send(Payload::Decide(v1::Decide {
        approval_id: requested.approval_id,
        approve: true,
    }))
    .await;
    let decided = b.until(is_kind("error")).await;
    let decided: Vec<&v1::Event> = events(&decided);
    let tail = &decided[decided.len() - 2..];
    assert_eq!(tail[0].kind, "approval_approved");
    assert_eq!(tail[0].actor_id, second.id);
    assert_eq!(tail[1].text, Fault::Unavailable.code());
    assert_eq!(tail[1].approval_id, requested.approval_id);
    assert_eq!(tail[1].actor_id, second.id);

    // The second answer loses.
    a.send(Payload::Decide(v1::Decide {
        approval_id: requested.approval_id,
        approve: false,
    }))
    .await;
    let late = a
        .until(|payload| matches!(payload, Payload::Error(_)))
        .await;
    assert_eq!(
        late.last(),
        Some(&Payload::Error(v1::Error {
            code: "conflict".to_owned()
        }))
    );

    // A denial releases nothing.
    a.send(send_chat(
        session_id,
        "/run rm -rf /tmp/croffle-socket-denied",
    ))
    .await;
    let denied = last_event(&a.until(is_kind("approval_requested")).await).clone();
    b.send(Payload::Decide(v1::Decide {
        approval_id: denied.approval_id,
        approve: false,
    }))
    .await;
    let after = b.until(is_kind("approval_denied")).await;
    assert_eq!(last_event(&after).actor_id, second.id);
    let rest = b.settle(3).await;
    assert!(
        events(&rest)
            .iter()
            .all(|event| !matches!(event.kind.as_str(), "result" | "error")),
        "{rest:?}"
    );

    a.close().await;
    b.close().await;
    harness.finish().await;
}

#[tokio::test]
async fn automatic_mode_releases_risky_actions_at_once() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let auth = Auth::new(harness.pool.clone());
    let first = pair(&auth, Kind::Device, 1).await;
    let second = pair(&auth, Kind::Device, 2).await;
    let session_id = create_bot(addr, &first.key, "Atlas").await;
    let (mut a, _, _) = Client::connect(addr, &first.key, 0).await;
    let (mut b, _, _) = Client::connect(addr, &second.key, 0).await;

    // Released like an ordinary action; without a connected node it ends
    // with an `unavailable` error event, and no device is asked.
    let risky = "/run rm -rf /tmp/croffle-socket-auto";
    a.send(send_chat(session_id, risky)).await;
    let frames = a.until(is_kind("error")).await;
    let sent = events(&frames);
    let tail: Vec<_> = sent
        .iter()
        .filter(|event| event.session_id == session_id)
        .skip_while(|event| event.text != risky)
        .map(|event| (event.kind.as_str(), event.approval_id, event.actor_id))
        .collect();
    assert_eq!(
        tail,
        [("user", 0, first.id), ("error", 0, first.id)],
        "{sent:?}"
    );
    assert_eq!(last_event(&frames).text, Fault::Unavailable.code());
    let seen = b.until(is_kind("error")).await;
    assert!(
        events(&seen)
            .iter()
            .all(|event| !event.kind.starts_with("approval_")),
        "{seen:?}"
    );
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(&harness.pool)
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0);

    a.close().await;
    b.close().await;
    harness.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn replies_of_several_bots_share_one_connection() {
    let harness = AiHarness::start().await;
    let addr = harness.addr();
    let auth = Auth::new(harness.pool.clone());
    let device = pair(&auth, Kind::Device, 1).await;
    let first = create_bot(addr, &device.key, "first").await;
    let (mut a, replay, _) = Client::connect(addr, &device.key, 0).await;
    let roster = Chat::new(
        harness.pool.clone(),
        Events::new(harness.pool.clone()),
        Ai::new(unused_ai_root()),
        Hub::default(),
    );
    let second = roster.create(device.id, "second").await.expect("create");
    // The new bot and its session arrive first, by the database poll.
    let created = a.until(is_kind("session")).await;
    let created = last_event(&created);
    assert_eq!(created.session_id, second);
    harness.claude(&device.key, replay[0].bot_id, TOKEN_A).await;
    harness.claude(&device.key, created.bot_id, TOKEN_B).await;

    // Both messages leave before either reply is read; each session gets
    // its own complete turn.
    a.send(send_chat(first, "one for the first")).await;
    a.send(send_chat(second, "one for the second")).await;
    let mut frames = Vec::new();
    while events(&frames)
        .iter()
        .filter(|event| event.kind == "assistant")
        .count()
        < 2
    {
        frames.push(a.next().await);
    }
    ai_turn(
        &frames,
        first,
        device.id,
        "one for the first",
        "Hello from alpha",
    );
    ai_turn(
        &frames,
        second,
        device.id,
        "one for the second",
        "Hello from bravo",
    );
    assert_eq!(a.settle(5).await.len(), 0, "no error frames");

    a.close().await;
    harness.finish().await;
}

/// A bot without an AI answers no message, whatever account, model,
/// effort, or Fast mode the conversation picked; neither is an error frame.
#[tokio::test]
async fn bots_without_an_ai_fail_unanswered() {
    let harness = Harness::start().await;
    let auth = Auth::new(harness.pool.clone());
    let device = pair(&auth, Kind::Device, 1).await;
    let session_id = create_bot(harness.addr(), &device.key, "Atlas").await;
    let (mut a, _, _) = Client::connect(harness.addr(), &device.key, 0).await;

    let chosen = |provider: &str, model: &str| v1::ChatModel {
        provider: provider.to_owned(),
        model: model.to_owned(),
        effort: None,
        use_saved_model: false,
        fast: None,
        account_id: None,
    };
    for (text, model) in [
        ("hello", None),
        ("pick codex", Some(chosen("codex", "fake-codex-1"))),
        ("pick auto", Some(chosen("claude", ""))),
        (
            "pick an effort",
            Some(v1::ChatModel {
                effort: Some("x2_deep-think".to_owned()),
                use_saved_model: true,
                ..chosen("codex", "")
            }),
        ),
        (
            "pick fast",
            Some(v1::ChatModel {
                effort: Some(String::new()),
                fast: Some(true),
                ..chosen("claude", "fake-claude-swift")
            }),
        ),
        (
            "pick an account",
            Some(v1::ChatModel {
                account_id: Some(1),
                ..chosen("codex", "fake-codex-1")
            }),
        ),
    ] {
        a.send(Payload::SendChat(v1::SendChat {
            session_id,
            text: text.to_owned(),
            model_override: model,
            image_ids: Vec::new(),
            file_ids: Vec::new(),
            reply_to: 0,
        }))
        .await;
        let frames = a.until(is_kind("ai_failed")).await;
        unanswered(&frames, session_id, device.id, text);
        // The turn frees the session just after its ending is delivered;
        // waiting for that keeps each message a turn of its own.
        released(&harness.pool, session_id).await;
    }
    assert_eq!(a.settle(4).await.len(), 0, "no error frames");

    a.close().await;
    harness.finish().await;
}

/// Waits until no turn holds the lease of `session`.
async fn released(pool: &PgPool, session: i64) {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let leased: bool =
            sqlx::query_scalar("SELECT lease IS NOT NULL FROM croffle.sessions WHERE id = $1")
                .bind(session)
                .fetch_one(pool)
                .await
                .expect("read session lease");
        if !leased {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "session {session} still leased"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Serves `pool` with `channels` linked, as one engine run.
async fn serve_linked(pool: &PgPool, channels: Channels) -> TestServer {
    let mut state = AppState::new(pool.clone());
    state.channels = channels;
    TestServer::serve(http::router(state), IngressPolicy::default()).await
}

/// An AI root no test chat reaches.
fn unused_ai_root() -> std::path::PathBuf {
    std::path::PathBuf::from("/nonexistent/croffle-ai")
}

/// Typed channel commands go to the bot as chat; this bot has no AI, so
/// each turn fails unanswered.
#[tokio::test]
async fn typed_channel_commands_are_chat_for_the_ai() {
    let db = TestDb::migrated().await;
    let pool = db.pool().await;
    let auth = Auth::new(pool.clone());
    let device = pair(&auth, Kind::Device, 1).await;
    let room = Linked::new("slack", "C-FIRST");
    let server = serve_linked(&pool, linked(device.id, &[&room])).await;
    let session_id = create_bot(server.addr(), &device.key, "Atlas").await;
    let (mut a, _, _) = Client::connect(server.addr(), &device.key, 0).await;

    // Well-formed, sensitive, malformed, or unlinked: each is a message to
    // the bot, never sent, approved, or refused.
    for text in [
        "/say slack hello",
        "/say slack the token rotated",
        "/react slack",
        "/say irc hello",
        "/say telegram hello",
    ] {
        a.send(send_chat(session_id, text)).await;
        let frames = a.until(is_kind("ai_failed")).await;
        unanswered(&frames, session_id, device.id, text);
    }
    assert_eq!(a.settle(8).await.len(), 0, "no error frames");
    assert_eq!(room.sent(), Vec::<String>::new());
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(&pool)
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0);

    a.close().await;
    server.stop().await;
    pool.close().await;
    db.drop_database().await;
}

/// A fresh connection loads only the newest events of a long log, plus the
/// older `ai_started` of a turn still running so it can be stopped; a
/// resume still replays everything after its cursor; new events stream
/// live after either.
#[tokio::test]
async fn fresh_connections_load_only_the_recent_tail() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let auth = Auth::new(harness.pool.clone());
    let device = pair(&auth, Kind::Device, 1).await;
    let session_id = create_bot(addr, &device.key, "Atlas").await;
    let (first, replay, ready) = Client::connect(addr, &device.key, 0).await;
    first.close().await;
    let bot_id = replay[0].bot_id;
    let log = Events::new(harness.pool.clone());
    let append = |kind: &'static str, text: String| {
        let log = log.clone();
        async move {
            log.append(
                device.id,
                v1::Event {
                    cursor: 0,
                    kind: kind.to_owned(),
                    bot_id,
                    session_id,
                    text,
                    approval_id: 0,
                    actor_id: 0,
                    created_at_ms: 0,
                    image_count: 0,
                    call_id: 0,
                    file_count: 0,
                    reply_to: 0,
                },
            )
            .await
            .expect("append event")
        }
    };

    // An ended turn, then one still running, then more than a page of
    // newer events.
    let mut stored = vec![
        append("ai_started", String::new()).await,
        append("ai_failed", "unavailable".to_owned()).await,
    ];
    let assignment = append("assignment", "delegated work".to_owned()).await;
    let running = append("ai_started", assignment.cursor.to_string()).await;
    sqlx::query("UPDATE croffle.sessions SET ai_turn = $2 WHERE id = $1")
        .bind(session_id)
        .bind(running.cursor)
        .execute(&harness.pool)
        .await
        .expect("open the turn");
    stored.push(assignment.clone());
    stored.push(running.clone());
    let mut newer = Vec::new();
    for n in 0..120 {
        newer.push(append("user", format!("message {n}")).await);
    }
    stored.extend(newer.iter().cloned());

    // The running turn and the assignment it answers must stay together
    // even when both have fallen out of the newest 100 events.
    let (mut fresh, tail, ready_fresh) = Client::connect(addr, &device.key, 0).await;
    let mut expected = vec![assignment, running];
    expected.extend(newer[newer.len() - 100..].iter().cloned());
    assert_eq!(tail, expected);
    assert_eq!(ready_fresh.cursor, newer[newer.len() - 1].cursor);

    // A resume replays every event after its cursor, across pages.
    let (mut resumed, replay, ready_resumed) =
        Client::connect(addr, &device.key, ready.cursor).await;
    assert_eq!(replay, stored);
    assert_eq!(ready_resumed.cursor, ready_fresh.cursor);

    // Both stream what follows, once.
    let live = append("user", "after the tail".to_owned()).await;
    for client in [&mut fresh, &mut resumed] {
        assert_eq!(
            client.until(is_kind("user")).await,
            [Payload::Event(live.clone())]
        );
    }

    fresh.close().await;
    resumed.close().await;
    harness.finish().await;
}

/// A fresh connection keeps the `ai_started` of every live turn of a
/// concurrent group batch, `ai_turn` and `parallel_turns` alike, and the
/// pending approvals of the turns still running after one sibling ended:
/// ending a turn expires its own approvals and stale ones of ended turns,
/// never those of a sibling that still runs.
#[tokio::test]
async fn fresh_connections_keep_every_running_turn_of_a_batch() {
    let harness = Harness::start().await;
    let pool = harness.pool.clone();
    let auth = Auth::new(pool.clone());
    let device = pair(&auth, Kind::Device, 1).await;
    let actor = device.id;
    let mut bots = Vec::new();
    for name in ["lead", "second", "third"] {
        let bot: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
        )
        .bind(name)
        .bind(actor)
        .fetch_one(&pool)
        .await
        .expect("add bot");
        bots.push(bot);
    }
    let group: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, members, is_primary, title) \
         VALUES ($1, $2, false, 'Room') RETURNING id",
    )
    .bind(bots[0])
    .bind(&bots)
    .fetch_one(&pool)
    .await
    .expect("add group");
    let log = Events::new(pool.clone());
    let append = move |kind: &str, bot: i64, approval: i64, text: String| {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id: bot,
            session_id: group,
            approval_id: approval,
            text,
            image_count: u32::from(kind == "assistant_images"),
            ..Default::default()
        };
        let log = log.clone();
        async move { log.append(actor, event).await.expect("append event") }
    };
    // Asks for an approval bound to `turn` of `bot`.
    let ask = |bot: i64, turn: i64, action: &'static str| {
        let pool = pool.clone();
        let append = &append;
        async move {
            let approval: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.approvals (session_id, requested_by, action, ai_turn) \
                 VALUES ($1, $2, $3, $4) RETURNING id",
            )
            .bind(group)
            .bind(actor)
            .bind(action)
            .bind(turn)
            .fetch_one(&pool)
            .await
            .expect("add approval");
            append("approval_requested", bot, approval, action.to_owned()).await
        }
    };

    // An earlier turn that ended without closing its approval.
    let stale = append("ai_started", bots[1], 0, String::new()).await;
    let stale_request = ask(bots[1], stale.cursor, "/run stale").await;
    append("ai_failed", bots[1], 0, "unavailable".to_owned()).await;
    // One batch of three concurrent turns, each with a pending approval.
    let asked = append("user", bots[0], 0, "@all go".to_owned()).await;
    let mut started = Vec::new();
    for &bot in &bots {
        started.push(append("ai_started", bot, 0, asked.cursor.to_string()).await);
    }
    let mut requests = Vec::new();
    for (bot, turn) in bots.iter().zip(&started) {
        requests.push(ask(*bot, turn.cursor, "/run make").await);
    }
    sqlx::query("UPDATE croffle.sessions SET ai_turn = $2, parallel_turns = $3 WHERE id = $1")
        .bind(group)
        .bind(started[0].cursor)
        .bind(vec![started[1].cursor, started[2].cursor])
        .execute(&pool)
        .await
        .expect("open the batch");

    // The second member ends first: it leaves the batch, then its own and
    // the stale approval expire in the same transaction.
    let mut tx = pool.begin().await.expect("begin");
    sqlx::query("UPDATE croffle.sessions SET parallel_turns = $2 WHERE id = $1")
        .bind(group)
        .bind(vec![started[2].cursor])
        .execute(&mut *tx)
        .await
        .expect("end the second turn");
    tools::expire(&mut tx, group, started[1].cursor)
        .await
        .expect("expire");
    tx.commit().await.expect("commit");
    let states: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, state FROM croffle.approvals WHERE session_id = $1 ORDER BY id")
            .bind(group)
            .fetch_all(&pool)
            .await
            .expect("read approvals");
    let state = |state: &str| state.to_owned();
    assert_eq!(
        states,
        [
            (stale_request.approval_id, state("denied")),
            (requests[0].approval_id, state("pending")),
            (requests[1].approval_id, state("denied")),
            (requests[2].approval_id, state("pending")),
        ]
    );
    let expired: Vec<(i64, i64, String)> = sqlx::query_as(
        "SELECT approval_id, bot_id, text FROM croffle.events \
         WHERE session_id = $1 AND kind = 'approval_denied' ORDER BY approval_id",
    )
    .bind(group)
    .fetch_all(&pool)
    .await
    .expect("read expiries");
    let denied = |approval: i64| (approval, bots[1], tools::EXPIRED.to_owned());
    assert_eq!(
        expired,
        [
            denied(stale_request.approval_id),
            denied(requests[1].approval_id)
        ]
    );

    // Only the latest gallery of a running turn is needed to recognize
    // an image-only reply that finishes after reconnecting.
    append("assistant_images", bots[0], 0, String::new()).await;
    let gallery = append("assistant_images", bots[0], 0, String::new()).await;
    // More than a window of newer events: the running turns' markers and
    // their pending approvals stay before it, the ended sibling's do not.
    let mut newer = Vec::new();
    for n in 0..120 {
        newer.push(append("user", bots[0], 0, format!("message {n}")).await);
    }
    let mut expected = vec![
        started[0].clone(),
        started[2].clone(),
        requests[0].clone(),
        requests[2].clone(),
        gallery,
    ];
    expected.extend(newer[newer.len() - 100..].iter().cloned());
    let (fresh, tail, _) = Client::connect(harness.addr(), &device.key, 0).await;
    assert_eq!(tail, expected);

    fresh.close().await;
    harness.finish().await;
}

/// The page of chat history toward `body`'s cursor, as event cursors, and
/// whether more follow; the answer never holds [`CHANNEL_TEXT`].
async fn history(addr: SocketAddr, key: &str, body: &Value) -> (Vec<i64>, bool) {
    let bearer = format!("Authorization: Bearer {key}");
    let headers = ["Content-Type: application/json", bearer.as_str()];
    let answer = request_with_body(
        addr,
        "POST",
        "/api/chat/history",
        &headers,
        &body.to_string(),
    )
    .await;
    assert_eq!(answer.status, 200, "{body}: {answer:?}");
    assert!(!answer.body.contains(CHANNEL_TEXT), "{body}: {answer:?}");
    let page: Value = serde_json::from_str(&answer.body).expect("JSON");
    let cursors = page["events"]
        .as_array()
        .expect("events")
        .iter()
        .map(|event| event["cursor"].as_i64().expect("a cursor"))
        .collect();
    (cursors, page["more"].as_bool().expect("more"))
}

/// Text only people in a channel wrote.
const CHANNEL_TEXT: &str = "written-in-the-channel";

/// No device ever receives a channel message or non-approval event of a chat
/// that only a channel uses: not on a fresh load, a resume, or live, nor in
/// chat history. Hidden events use up no window or page, and a run of them
/// longer than a page neither stalls the cursor nor promises more history.
/// The engine's own log keeps them.
#[tokio::test]
async fn channel_messages_never_reach_a_device() {
    let harness = Harness::start().await;
    let (addr, pool) = (harness.addr(), &harness.pool);
    let auth = Auth::new(pool.clone());
    let device = pair(&auth, Kind::Device, 1).await;
    let mixed = create_bot(addr, &device.key, "Atlas").await;
    let (first, created, ready) = Client::connect(addr, &device.key, 0).await;
    first.close().await;
    let bot_id = created[0].bot_id;
    let private: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
         VALUES ($1, false, 'Channel 1', true) RETURNING id",
    )
    .bind(bot_id)
    .fetch_one(pool)
    .await
    .expect("add a channel-only chat");
    let log = Events::new(pool.clone());
    let append = |kind: &str, session_id: i64, text: String| {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id,
            session_id,
            text,
            ..v1::Event::default()
        };
        let log = log.clone();
        async move { log.append(device.id, event).await.expect("append event") }
    };
    // More hidden events than any page or window holds; returns the newest.
    let flood = || async move {
        sqlx::query_scalar::<_, i64>(
            "WITH stored AS ( \
                 INSERT INTO croffle.events \
                     (actor_id, kind, bot_id, session_id, approval_id, text) \
                 SELECT $1, 'channel', $2, CASE n % 2 WHEN 0 THEN $3 ELSE $4 END, 0, $5 \
                 FROM generate_series(1, 250) n RETURNING cursor \
             ) SELECT max(cursor) FROM stored",
        )
        .bind(device.id)
        .bind(bot_id)
        .bind(mixed)
        .bind(private)
        .bind(CHANNEL_TEXT)
        .fetch_one(pool)
        .await
        .expect("store channel messages")
    };

    // A turn still running in the channel-only chat, then 119 messages of
    // the mixed chat with channel messages before, between, and after them.
    let turn = append("ai_started", private, String::new()).await;
    sqlx::query("UPDATE croffle.sessions SET ai_turn = $2 WHERE id = $1")
        .bind(private)
        .bind(turn.cursor)
        .execute(pool)
        .await
        .expect("open the turn");
    append("user", private, CHANNEL_TEXT.to_owned()).await;
    flood().await;
    let mut shown = Vec::new();
    for n in 0..119 {
        if n % 10 == 0 {
            append("channel", mixed, CHANNEL_TEXT.to_owned()).await;
            append("channel", private, CHANNEL_TEXT.to_owned()).await;
        }
        shown.push(append("user", mixed, format!("message {n}")).await);
    }
    let last_shown = shown[shown.len() - 1].cursor;
    let newest = flood().await;

    // The window is 100 visible events, and `Ready` is past the hidden end.
    let (mut fresh, tail, reached) = Client::connect(addr, &device.key, 0).await;
    assert_eq!(tail, shown[shown.len() - 100..]);
    assert_eq!(reached.cursor, newest);
    // A resume from before all of it, and one from among the hidden end.
    let (mut resumed, replay, reached) = Client::connect(addr, &device.key, ready.cursor).await;
    assert_eq!(replay, shown);
    assert_eq!(reached.cursor, newest);
    let (mut late, replay, reached) = Client::connect(addr, &device.key, last_shown + 5).await;
    assert_eq!(replay.len(), 0, "{replay:?}");
    assert_eq!(reached.cursor, newest);

    // The mixed chat is its `session` event and the messages: exactly three
    // pages each way, with only hidden events beyond the last.
    let mut chat = vec![created[1].cursor];
    chat.extend(shown.iter().map(|event| event.cursor));
    let (mut before, mut after) = (i64::MAX, 0);
    for page in 0..3 {
        let older = history(
            addr,
            &device.key,
            &json!({"session_id": mixed, "before": before}),
        )
        .await;
        let newer = history(
            addr,
            &device.key,
            &json!({"session_id": mixed, "after": after}),
        )
        .await;
        let end = chat.len() - 40 * page;
        assert_eq!(older, (chat[end - 40..end].to_vec(), page < 2));
        assert_eq!(newer, (chat[40 * page..40 * (page + 1)].to_vec(), page < 2));
        (before, after) = (older.0[0], newer.0[39]);
    }
    // The channel-only chat is answered like one that does not exist.
    let bearer = format!("Authorization: Bearer {}", device.key);
    for body in [
        json!({"session_id": private, "before": i64::MAX}),
        json!({"session_id": private, "after": 0}),
    ] {
        request_with_body(
            addr,
            "POST",
            "/api/chat/history",
            &["Content-Type: application/json", bearer.as_str()],
            &body.to_string(),
        )
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    }

    // Live, only what follows the channel messages arrives, on every
    // connection.
    flood().await;
    append("channel", mixed, CHANNEL_TEXT.to_owned()).await;
    append("user", private, CHANNEL_TEXT.to_owned()).await;
    let live = append("user", mixed, "after the channel".to_owned()).await;
    for client in [&mut fresh, &mut resumed, &mut late] {
        assert_eq!(
            client.until(is_kind("user")).await,
            [Payload::Event(live.clone())]
        );
        assert_eq!(client.settle(1).await.len(), 0, "nothing else arrives");
    }

    let kept = log.page(last_shown).await.expect("read the log");
    assert_eq!(kept.len(), 100);
    assert!(
        kept.iter()
            .all(|event| event.kind == "channel" && event.text == CHANNEL_TEXT)
    );

    for client in [fresh, resumed, late] {
        client.close().await;
    }
    harness.finish().await;
}

/// Channel-only approval events are visible to paired devices without
/// exposing the hidden session ID or any channel transcript.
#[tokio::test]
async fn channel_approvals_are_visible_but_channel_chat_is_not() {
    let harness = Harness::start().await;
    let auth = Auth::new(harness.pool.clone());
    let device = pair(&auth, Kind::Device, 1).await;
    create_bot(harness.addr(), &device.key, "Atlas").await;
    let (mut client, created, _) = Client::connect(harness.addr(), &device.key, 0).await;
    let bot_id = created[0].bot_id;
    let session: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
         VALUES ($1, false, 'Approval test', true) RETURNING id",
    )
    .bind(bot_id)
    .fetch_one(&harness.pool)
    .await
    .expect("channel-only session");
    let approval: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.approvals (session_id, requested_by, action, ai_turn) \
         VALUES ($1, $2, 'deploy', 1) RETURNING id",
    )
    .bind(session)
    .bind(device.id)
    .fetch_one(&harness.pool)
    .await
    .expect("pending approval");
    let events = Events::new(harness.pool.clone());
    let request = events
        .append(
            device.id,
            v1::Event {
                kind: "approval_requested".into(),
                bot_id,
                session_id: session,
                approval_id: approval,
                text: "deploy".into(),
                ..v1::Event::default()
            },
        )
        .await
        .expect("approval request");
    let replayed = client.until(is_kind("approval_requested")).await;
    let Payload::Event(requested) = &replayed[0] else {
        panic!("approval request event");
    };
    assert_eq!(requested.approval_id, approval);
    assert_eq!(requested.bot_id, bot_id);
    assert_eq!(requested.session_id, 0);
    assert_eq!(request.session_id, session, "projection is read-only");

    let approved = events
        .append(
            device.id,
            v1::Event {
                kind: "approval_approved".into(),
                bot_id,
                session_id: session,
                approval_id: approval,
                ..v1::Event::default()
            },
        )
        .await
        .expect("approval decision");
    let denied = events
        .append(
            device.id,
            v1::Event {
                kind: "approval_denied".into(),
                bot_id,
                session_id: session,
                approval_id: approval + 1,
                ..v1::Event::default()
            },
        )
        .await
        .expect("denied approval");
    let visible = client.until(is_kind("approval_denied")).await;
    assert_eq!(visible.len(), 2);
    for (wire, stored) in visible.iter().zip([approved, denied]) {
        let Payload::Event(wire) = wire else {
            panic!("approval event");
        };
        assert_eq!(wire.kind, stored.kind);
        assert_eq!(wire.approval_id, stored.approval_id);
        assert_eq!(wire.session_id, 0);
    }

    events
        .append(
            device.id,
            v1::Event {
                kind: "user".into(),
                bot_id,
                session_id: session,
                text: CHANNEL_TEXT.into(),
                ..v1::Event::default()
            },
        )
        .await
        .expect("hidden channel message");
    assert!(client.settle(1).await.is_empty());
    client.close().await;
    harness.finish().await;
}

/// Question cards of a channel-only chat reach devices without its ID, and
/// open ones stay in a fresh replay however much came after them.
#[tokio::test]
async fn open_questions_precede_the_window_also_of_a_channel_chat() {
    let harness = Harness::start().await;
    let (addr, pool) = (harness.addr(), &harness.pool);
    let auth = Auth::new(pool.clone());
    let device = pair(&auth, Kind::Device, 1).await;
    let chat = create_bot(addr, &device.key, "Atlas").await;
    let (mut client, created, _) = Client::connect(addr, &device.key, 0).await;
    let bot_id = created[0].bot_id;
    let hidden: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
         VALUES ($1, false, 'Question test', true) RETURNING id",
    )
    .bind(bot_id)
    .fetch_one(pool)
    .await
    .expect("channel-only session");
    let log = Events::new(pool.clone());
    let append = |kind: &str, session_id: i64, text: &str| {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id,
            session_id,
            text: text.to_owned(),
            ..v1::Event::default()
        };
        let log = log.clone();
        async move { log.append(device.id, event).await.expect("append event") }
    };
    let mut open = Vec::new();
    for (digit, session, status) in [
        ('a', chat, "pending"),
        ('b', hidden, "pending"),
        ('c', hidden, "cancelled"),
    ] {
        let turn = append("ai_started", session, "").await.cursor;
        let id = digit.to_string().repeat(32);
        sqlx::query(
            "INSERT INTO croffle.asking (request_id, session_id, bot_id, turn, requested_by, \
                 title, prompt, status, expires_at, closed_at) \
             VALUES ($1, $2, $3, $4, $5, 'Title', '{}', $6, now() + interval '1 hour', \
                 CASE WHEN $6 <> 'pending' THEN now() END)",
        )
        .bind(&id)
        .bind(session)
        .bind(bot_id)
        .bind(turn)
        .bind(device.id)
        .bind(status)
        .execute(pool)
        .await
        .expect("store a question");
        let mut asked = append("ask_requested", session, &id).await;
        if session == hidden {
            asked.session_id = 0;
        }
        if status == "pending" {
            open.push(asked);
        }
    }
    append("ask_resolved", hidden, "{}").await;
    let live = client.until(is_kind("ask_resolved")).await;
    let hidden_kinds: Vec<(&str, i64)> = live
        .iter()
        .filter_map(|payload| match payload {
            Payload::Event(event) if event.session_id != chat => {
                Some((event.kind.as_str(), event.session_id))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        hidden_kinds,
        [
            ("ask_requested", 0),
            ("ask_requested", 0),
            ("ask_resolved", 0)
        ]
    );

    for n in 0..100 {
        append("user", chat, &format!("message {n}")).await;
    }
    let (fresh, replay, _) = Client::connect(addr, &device.key, 0).await;
    assert_eq!(replay.len(), 102);
    assert_eq!(replay[..2], open);
    for client in [client, fresh] {
        client.close().await;
    }
    harness.finish().await;
}

/// A typed action, and one approved later, runs as the bot of its chat. The
/// node is offline, so a bot that may use it gets `unavailable`.
#[tokio::test]
async fn typed_actions_need_a_node_that_allows_the_bot_of_the_chat() {
    let harness = Harness::manual().await;
    let addr = harness.addr();
    let auth = Auth::new(harness.pool.clone());
    let device = pair(&auth, Kind::Device, 1).await;
    let node = pair(&auth, Kind::Node, 2).await.id;
    let first = create_bot(addr, &device.key, "first").await;
    let (mut a, created, _) = Client::connect(addr, &device.key, 0).await;
    let first_bot = created[0].bot_id;
    let roster = Chat::new(
        harness.pool.clone(),
        Events::new(harness.pool.clone()),
        Ai::new(unused_ai_root()),
        Hub::default(),
    );
    let second = roster.create(device.id, "second").await.expect("create");
    let second_bot = last_event(&a.until(is_kind("session")).await).bot_id;
    let assign = async |bot: i64| {
        let response = request_with_body(
            addr,
            "POST",
            &format!("/api/nodes/{node}/scopes"),
            &[
                &format!("Authorization: Bearer {}", device.key),
                "Content-Type: application/json",
                "X-Croffle-Scopes: 31",
            ],
            &json!({ "scopes": 1, "bot_ids": [bot] }).to_string(),
        )
        .await;
        assert_eq!(response.status, 200, "{}", response.body);
    };

    assign(second_bot).await;
    for (session, fault) in [(first, Fault::Forbidden), (second, Fault::Unavailable)] {
        a.send(send_chat(session, &format!("/run@{node} pwd")))
            .await;
        let failed = last_event(&a.until(is_kind("error")).await).clone();
        assert_eq!(
            (failed.session_id, failed.text.as_str()),
            (session, fault.code())
        );
    }

    // Asked for while its bot had the node, approved after it lost it.
    let risky = format!("/run@{node} rm -rf /tmp/croffle-socket-bots");
    a.send(send_chat(second, &risky)).await;
    let requested = last_event(&a.until(is_kind("approval_requested")).await).clone();
    assign(first_bot).await;
    a.send(Payload::Decide(v1::Decide {
        approval_id: requested.approval_id,
        approve: true,
    }))
    .await;
    let failed = last_event(&a.until(is_kind("error")).await).clone();
    assert_eq!(
        (failed.approval_id, failed.text.as_str()),
        (requested.approval_id, Fault::Forbidden.code())
    );

    a.close().await;
    harness.finish().await;
}
