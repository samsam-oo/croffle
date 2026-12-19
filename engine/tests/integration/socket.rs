//! The `/ws` event stream over real TCP: handshake rules, authentication,
//! malformed frames, revocation, streamed chat replayed across devices,
//! shared approvals, and channel commands bound to their room across
//! engine restarts.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use croffle_engine::auth::{Auth, Credentials, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::socket::PROTOCOL;
use croffle_engine::{Fault, db};
use croffle_proto::v1::envelope::Payload;
use croffle_proto::v1::{self, Envelope};
use croffle_proto::{MAX_ENVELOPE_BYTES, decode_envelope, encode_envelope};
use futures_util::{SinkExt, StreamExt};
use sqlx::PgPool;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::{HeaderName, ORIGIN, SEC_WEBSOCKET_PROTOCOL};
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::chat::{Linked, linked};
use crate::support::{Harness, TestDb, TestServer};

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
        let mut client = Self::open(addr).await;
        client.send(authenticate(key, cursor)).await;
        let mut events = Vec::new();
        loop {
            match client.next().await {
                Payload::Event(event) => events.push(event),
                Payload::Ready(ready) => return (client, events, ready),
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

#[tokio::test]
async fn chat_streams_and_replays_across_devices() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let auth = Auth::new(harness.pool.clone());
    let first = pair(&auth, Kind::Device, 1).await;
    let second = pair(&auth, Kind::Device, 2).await;

    let (mut a, bootstrap, ready) = Client::connect(addr, &first.key, 0).await;
    assert_eq!(ready.device_id, first.id);
    let kinds: Vec<&str> = bootstrap.iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(kinds, ["bot", "session"]);
    assert_eq!(ready.cursor, bootstrap[1].cursor);
    let session_id = bootstrap[1].session_id;
    assert!(session_id > 0);

    // The second device sees the same, single bootstrap.
    let (mut b, replay, ready_b) = Client::connect(addr, &second.key, 0).await;
    assert_eq!(replay, bootstrap);
    assert_eq!(ready_b.device_id, second.id);

    a.send(send_chat(session_id, "hello")).await;
    let frames = a.until(is_kind("assistant")).await;
    let streamed: String = frames
        .iter()
        .filter_map(|payload| match payload {
            Payload::Delta(delta) => {
                assert_eq!(delta.session_id, session_id);
                Some(delta.text.as_str())
            }
            _ => None,
        })
        .collect();
    let chat: Vec<v1::Event> = events(&frames).into_iter().cloned().collect();
    let kinds: Vec<&str> = chat.iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(kinds, ["user", "assistant"]);
    assert_eq!(chat[0].text, "hello");
    assert_eq!(streamed, chat[1].text);
    assert!(!streamed.is_empty());
    for event in &chat {
        assert_eq!(event.actor_id, first.id);
        assert_eq!(event.session_id, session_id);
        assert!(event.cursor > ready.cursor);
    }

    // Live on the other device: the stored events only, no deltas.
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

    // Fresh connections replay everything, or resume after a cursor.
    let (c, all, ready_c) = Client::connect(addr, &second.key, 0).await;
    let mut expected = bootstrap.clone();
    expected.extend(chat.iter().cloned());
    assert_eq!(all, expected);
    assert_eq!(ready_c.cursor, chat[1].cursor);
    let (d, resumed, _) = Client::connect(addr, &first.key, ready.cursor).await;
    assert_eq!(resumed, chat);

    for client in [a, b, c, d] {
        client.close().await;
    }
    harness.finish().await;
}

#[tokio::test]
async fn approvals_are_shared_and_first_decision_wins() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let auth = Auth::new(harness.pool.clone());
    let first = pair(&auth, Kind::Device, 1).await;
    let second = pair(&auth, Kind::Device, 2).await;
    let (mut a, bootstrap, _) = Client::connect(addr, &first.key, 0).await;
    let (mut b, _, _) = Client::connect(addr, &second.key, 0).await;
    let session_id = bootstrap[1].session_id;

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

/// Serves `pool` with `channels` linked, as one engine run.
async fn serve_linked(pool: &PgPool, channels: Channels) -> TestServer {
    let mut state = AppState::new(pool.clone());
    state.channels = channels;
    TestServer::serve(http::router(state), IngressPolicy::default()).await
}

#[tokio::test]
async fn channel_commands_reach_only_the_bound_room_across_restarts() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrate(&pool).await.expect("migrate test database");
    let auth = Auth::new(pool.clone());
    let first = pair(&auth, Kind::Device, 1).await;
    let second = pair(&auth, Kind::Device, 2).await;

    // First run: Slack is linked to one room.
    let original = Linked::new("slack", "C-FIRST");
    let server = serve_linked(&pool, linked(first.id, &[&original])).await;
    let (mut a, bootstrap, _) = Client::connect(server.addr(), &first.key, 0).await;
    let session_id = bootstrap[1].session_id;

    // An ordinary reply goes out at once, without approval or AI reply.
    a.send(send_chat(session_id, "/say slack hello")).await;
    let frames = a.until(is_kind("result")).await;
    let sent = last_event(&frames);
    assert_eq!((sent.text.as_str(), sent.approval_id), ("sent", 0));
    assert!(
        events(&frames)
            .iter()
            .all(|event| !matches!(event.kind.as_str(), "assistant" | "approval_requested")),
        "{frames:?}"
    );
    assert_eq!(original.sent(), ["hello"]);

    // Malformed and unlinked commands are refused and never sent.
    for (text, code) in [
        ("/say irc hello", "invalid"),
        ("/react slack", "invalid"),
        ("/say telegram hello", "unavailable"),
    ] {
        a.send(send_chat(session_id, text)).await;
        let refused = a
            .until(|payload| matches!(payload, Payload::Error(_)))
            .await;
        assert_eq!(
            refused.last(),
            Some(&Payload::Error(v1::Error { code: code.into() })),
            "{text}"
        );
    }

    // Sensitive text waits for approval.
    let kept = "/say slack the token rotated";
    a.send(send_chat(session_id, kept)).await;
    let kept_id = last_event(&a.until(is_kind("approval_requested")).await).approval_id;
    a.close().await;
    server.stop().await;

    // Second run, same link: the approval is released to its room.
    let restarted = Linked::new("slack", "C-FIRST");
    let server = serve_linked(&pool, linked(first.id, &[&restarted])).await;
    let (mut b, _, _) = Client::connect(server.addr(), &second.key, 0).await;
    b.send(Payload::Decide(v1::Decide {
        approval_id: kept_id,
        approve: true,
    }))
    .await;
    let released = last_event(&b.until(is_kind("result")).await).clone();
    assert_eq!(
        (
            released.text.as_str(),
            released.approval_id,
            released.actor_id
        ),
        ("sent", kept_id, second.id)
    );
    assert_eq!(restarted.sent(), ["the token rotated"]);

    let moved = "/say slack secret plans";
    b.send(send_chat(session_id, moved)).await;
    let moved_id = last_event(&b.until(is_kind("approval_requested")).await).approval_id;
    b.close().await;
    server.stop().await;

    // Third run: Slack now links another room. The approval stays bound to
    // the room it was requested for and nothing is sent anywhere.
    let relinked = Linked::new("slack", "C-SECOND");
    let server = serve_linked(&pool, linked(first.id, &[&relinked])).await;
    let (mut b, _, _) = Client::connect(server.addr(), &second.key, 0).await;
    b.send(Payload::Decide(v1::Decide {
        approval_id: moved_id,
        approve: true,
    }))
    .await;
    let refused = last_event(&b.until(is_kind("error")).await).clone();
    assert_eq!(
        (refused.text.as_str(), refused.approval_id),
        (Fault::Conflict.code(), moved_id)
    );
    assert_eq!(relinked.sent(), Vec::<String>::new());
    assert_eq!(restarted.sent(), ["the token rotated"]);
    assert_eq!(original.sent(), ["hello"]);

    b.close().await;
    server.stop().await;
    pool.close().await;
    db.drop_database().await;
}
