//! Typed RPC over the real loopback listener and PostgreSQL: authentication,
//! bounded concurrent calls, resumable live events, and durable file uploads.

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::time::Duration;

use croffle_engine::ai::Ai;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::db::PgPool;
use croffle_engine::events::Events;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::rpc::PROTOCOL;
use croffle_proto::v1::rpc_frame::Payload;
use croffle_proto::v1::rpc_value::Kind as ValueKind;
use croffle_proto::v1::{self, RpcFrame, envelope};
use croffle_proto::{
    MAX_RPC_BYTES, RPC_CHUNK_BYTES, decode_rpc, decode_value, encode_rpc, encode_value,
};
use futures_util::{SinkExt, StreamExt};
use prost::Message as _;
use serde_json::json;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::support::accounts::{self, ACCOUNTS, Device};
use crate::support::mcp::pair;
use crate::support::{self, Harness, TestDb, TestServer};

const WAIT: Duration = Duration::from_secs(15);
const CALL_MS: u32 = 10_000;
// The aggregate upload permit limit is process-wide. Serialize only the tests
// that consume those permits, so an exact limit assertion cannot race a peer.
static UPLOAD_TESTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static ARGUMENT_TESTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

mod acp;
mod drain;
mod node_update;
mod reactions;

struct Env {
    harness: Harness,
    events: Events,
    services: croffle_engine_services::services::Services,
}

impl Env {
    async fn start() -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        let state = AppState::new(pool.clone());
        let events = state.events().clone();
        let services = (*state).clone();
        let server = TestServer::serve(http::router(state), IngressPolicy::default()).await;
        Self {
            harness: Harness { db, pool, server },
            events,
            services,
        }
    }

    async fn chat(&self, device: &Device, name: &str) -> (i64, i64) {
        let session = device.bot(name).await["session_id"]
            .as_i64()
            .expect("chat ID");
        let bot = sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&self.harness.pool)
            .await
            .expect("chat's bot");
        (session, bot)
    }

    async fn append(&self, device: &Device, chat: (i64, i64), text: &str) -> v1::Event {
        self.events
            .append(
                device.number,
                v1::Event {
                    kind: "assistant".to_owned(),
                    session_id: chat.0,
                    bot_id: chat.1,
                    text: text.to_owned(),
                    ..Default::default()
                },
            )
            .await
            .expect("append message")
    }

    async fn finish(self) {
        self.harness.finish().await;
    }
}

async fn handshake(addr: SocketAddr, path: &str, headers: &[(&str, &str)]) -> Result<Ws, u16> {
    let mut request = format!("ws://{addr}{path}")
        .into_client_request()
        .expect("client request");
    for (name, value) in headers {
        request.headers_mut().insert(
            tokio_tungstenite::tungstenite::http::HeaderName::from_bytes(name.as_bytes())
                .expect("header name"),
            HeaderValue::from_str(value).expect("header value"),
        );
    }
    match connect_async(request).await {
        Ok((ws, response)) => {
            assert_eq!(
                response
                    .headers()
                    .get("sec-websocket-protocol")
                    .map(|v| v.to_str().expect("protocol")),
                headers
                    .iter()
                    .find(|(name, _)| *name == "sec-websocket-protocol")
                    .map(|(_, value)| *value)
            );
            Ok(ws)
        }
        Err(WsError::Http(response)) => Err(response.status().as_u16()),
        Err(error) => panic!("handshake failed without HTTP response: {error}"),
    }
}

fn frame(id: u32, timeout_ms: u32, payload: Payload) -> RpcFrame {
    RpcFrame {
        id,
        timeout_ms,
        payload: Some(payload),
    }
}

fn auth(key: &str) -> Payload {
    Payload::Authenticate(v1::Authenticate {
        key: key.to_owned(),
        cursor: 0,
    })
}

fn mark(chat: i64, cursor: i64) -> Payload {
    Payload::MarkRead(v1::RpcMarkRead {
        chat,
        cursor,
        ..Default::default()
    })
}

fn list(cursor: i64) -> Payload {
    Payload::ListFiles(v1::RpcListFiles { cursor })
}

fn download(cursor: i64, index: u32, offset: u32) -> Payload {
    Payload::Download(v1::RpcDownload {
        cursor,
        index,
        offset,
    })
}

fn upload(token: u8, name: &str, kind: &str, size: usize, text_size: usize) -> v1::RpcUpload {
    v1::RpcUpload {
        token: vec![token; 16],
        name: name.to_owned(),
        kind: kind.to_owned(),
        size: u32::try_from(size).expect("small original"),
        text_size: u32::try_from(text_size).expect("small text"),
        truncated: false,
    }
}

struct Client(Ws);

impl Client {
    async fn open(addr: SocketAddr) -> Self {
        Self(
            handshake(addr, "/rpc", &[("sec-websocket-protocol", PROTOCOL)])
                .await
                .expect("RPC upgrade"),
        )
    }

    async fn connect(device: &Device) -> Self {
        let mut client = Self::open(device.addr).await;
        client.send(0, 0, auth(&device.key)).await;
        assert_eq!(
            client.next().await,
            frame(
                0,
                0,
                Payload::Ready(v1::RpcReady {
                    device_id: device.number
                })
            )
        );
        client
    }

    async fn send(&mut self, id: u32, timeout_ms: u32, payload: Payload) {
        self.raw(Message::Binary(
            encode_rpc(&frame(id, timeout_ms, payload))
                .expect("RPC frame")
                .into(),
        ))
        .await;
    }

    /// Exercise server-side rejection without the client codec rejecting first.
    async fn unchecked(&mut self, frame: RpcFrame) {
        self.raw(Message::Binary(frame.encode_to_vec().into()))
            .await;
    }

    async fn raw(&mut self, message: Message) {
        self.0.send(message).await.expect("send frame");
    }

    async fn next(&mut self) -> RpcFrame {
        loop {
            let response = self.wire_next().await;
            if !matches!(response.payload, Some(Payload::Changed(_))) {
                return response;
            }
        }
    }

    async fn wire_next(&mut self) -> RpcFrame {
        loop {
            match tokio::time::timeout(WAIT, self.0.next())
                .await
                .expect("frame in time")
                .expect("socket open")
                .expect("valid WebSocket")
            {
                Message::Binary(bytes) => {
                    return decode_rpc(&bytes).expect("canonical RPC response");
                }
                Message::Ping(bytes) => self.raw(Message::Pong(bytes)).await,
                Message::Pong(_) => {}
                other => panic!("unexpected WebSocket frame: {other:?}"),
            }
        }
    }

    async fn error(&mut self, id: u32, code: &str) {
        assert_eq!(
            self.next().await,
            frame(
                id,
                0,
                Payload::Error(v1::Error {
                    code: code.to_owned()
                })
            )
        );
    }

    async fn terminal(mut self, code: &str) {
        self.error(0, code).await;
        loop {
            match tokio::time::timeout(WAIT, self.0.next())
                .await
                .expect("terminal close in time")
            {
                None | Some(Ok(Message::Close(_))) => break,
                Some(Ok(Message::Ping(bytes))) => self.raw(Message::Pong(bytes)).await,
                other => panic!("terminal error must close the socket: {other:?}"),
            }
        }
    }

    async fn barrier(&mut self, nonce: u64) {
        let ping = Payload::Ping(v1::Ping { nonce });
        self.send(0, 0, ping.clone()).await;
        assert_eq!(self.next().await, frame(0, 0, ping));
    }

    async fn cancel(&mut self, id: u32) {
        self.send(id, 0, Payload::Cancel(v1::RpcCancel {})).await;
    }

    async fn snapshot(&mut self, id: u32) -> (Vec<v1::Event>, v1::RpcSubscribed) {
        let mut events = Vec::new();
        loop {
            let response = self.wire_next().await;
            assert_eq!((response.id, response.timeout_ms), (id, 0));
            match response.payload.expect("payload") {
                Payload::Event(event) => events.push(event),
                Payload::Subscribed(subscribed) => {
                    let ready = subscribed
                        .ready
                        .as_ref()
                        .expect("subscription capabilities");
                    assert_eq!(ready.cursor, subscribed.through);
                    assert!(ready.device_id > 0);
                    assert!(
                        ready.chat_account_override
                            && ready.chat_images
                            && ready.chat_files
                            && ready.chat_replies
                            && ready.chat_branches
                    );
                    return (events, subscribed);
                }
                _ => panic!("unexpected subscription response"),
            }
        }
    }

    async fn subscribed(&mut self, id: u32) -> (Vec<v1::Event>, i64) {
        let (events, subscribed) = self.snapshot(id).await;
        (events, subscribed.through)
    }

    async fn event(&mut self, id: u32) -> v1::Event {
        let response = self.next().await;
        assert_eq!((response.id, response.timeout_ms), (id, 0));
        match response.payload.expect("payload") {
            Payload::Event(event) => event,
            _ => panic!("event expected"),
        }
    }

    /// Sends the final chunk without reading its reply, for lost-reply tests.
    async fn chunks(&mut self, id: u32, bytes: &[u8]) {
        for (index, chunk) in bytes.chunks(RPC_CHUNK_BYTES).enumerate() {
            let offset = u32::try_from(index * RPC_CHUNK_BYTES).expect("offset");
            assert_eq!(
                self.next().await,
                frame(id, 0, Payload::Credit(v1::RpcCredit { offset }))
            );
            self.send(
                id,
                0,
                Payload::Chunk(v1::RpcChunk {
                    offset,
                    data: chunk.to_vec(),
                }),
            )
            .await;
        }
    }

    async fn upload(&mut self, id: u32, meta: v1::RpcUpload, bytes: &[u8]) -> String {
        self.send(id, CALL_MS, Payload::Upload(meta)).await;
        self.chunks(id, bytes).await;
        let response = self.next().await;
        assert_eq!((response.id, response.timeout_ms), (id, 0));
        match response.payload.expect("payload") {
            Payload::Uploaded(uploaded) => uploaded.id,
            _ => panic!("uploaded expected"),
        }
    }

    async fn invoke(
        &mut self,
        id: u32,
        method: v1::RpcMethod,
        body: Option<&serde_json::Value>,
    ) -> v1::RpcReply {
        let mut data = body.map_or_else(Vec::new, |body| {
            encode_value(body.to_string().as_bytes()).expect("structured arguments")
        });
        let size = u32::try_from(data.len()).expect("argument length");
        let inline = data.len() <= RPC_CHUNK_BYTES;
        self.send(
            id,
            CALL_MS,
            Payload::Invoke(v1::RpcInvoke {
                method: method as i32,
                size,
                data: if inline {
                    std::mem::take(&mut data)
                } else {
                    Vec::new()
                },
                ..Default::default()
            }),
        )
        .await;
        if !inline {
            self.chunks(id, &data).await;
        }
        self.reply(id).await
    }

    async fn reply(&mut self, id: u32) -> v1::RpcReply {
        let first = self.wire_next().await;
        assert_eq!((first.id, first.timeout_ms), (id, 0));
        let Some(Payload::Reply(mut reply)) = first.payload else {
            panic!("expected domain reply: {first:?}");
        };
        assert_eq!(reply.offset, 0);
        let size = reply.size as usize;
        assert_eq!(reply.data.len(), size.min(RPC_CHUNK_BYTES));
        while reply.data.len() < size {
            let frame = self.wire_next().await;
            assert_eq!((frame.id, frame.timeout_ms), (id, 0));
            let Some(Payload::Reply(part)) = frame.payload else {
                panic!("expected continuation: {frame:?}");
            };
            assert_eq!(part.offset as usize, reply.data.len());
            assert_eq!(part.size, reply.size);
            assert_eq!(
                (
                    &part.status,
                    &part.etag,
                    &part.browser,
                    &part.mime,
                    &part.cookie
                ),
                (
                    &reply.status,
                    &reply.etag,
                    &reply.browser,
                    &reply.mime,
                    &reply.cookie
                )
            );
            assert_eq!(
                part.data.len(),
                (size - reply.data.len()).min(RPC_CHUNK_BYTES)
            );
            reply.data.extend(part.data);
        }
        reply
    }

    async fn close(mut self) {
        self.0.close(None).await.expect("close socket");
    }
}

/// Attach through the typed chat action, not by manufacturing file rows.
async fn attach(
    device: &Device,
    session: i64,
    text: &str,
    files: &[String],
    expected_error: Option<&str>,
) -> Option<i64> {
    let (mut log, _, _) = support::log::Client::connect(device.addr, &device.key, 0).await;
    log.send(envelope::Payload::SendChat(v1::SendChat {
        session_id: session,
        text: text.to_owned(),
        file_ids: files.to_vec(),
        ..Default::default()
    }))
    .await;
    let cursor = loop {
        match log.next().await {
            envelope::Payload::Event(event) if event.kind == "user" && event.text == text => {
                assert_eq!(expected_error, None, "attachment unexpectedly accepted");
                assert_eq!(
                    event.file_count,
                    u32::try_from(files.len()).expect("file count")
                );
                break Some(event.cursor);
            }
            envelope::Payload::Error(error) => {
                assert_eq!(Some(error.code.as_str()), expected_error);
                break None;
            }
            envelope::Payload::Event(_) => {}
            other => panic!("chat response: {other:?}"),
        }
    };
    log.close().await;
    cursor
}

fn value(reply: &v1::RpcReply) -> serde_json::Value {
    serde_json::from_slice(&decode_value(&reply.data).expect("structured result"))
        .expect("result JSON")
}

#[tokio::test]
async fn rpc_one_workspace_cannot_hold_every_chunked_argument_slot() {
    let _arguments = ARGUMENT_TESTS.lock().await;
    let (harness, _home) = accounts::start().await;
    let owner = Device::owner(&harness).await;
    let member = owner.invite("member").await;
    let mut idle = Client::connect(&member).await;
    for id in 1..=2 {
        idle.send(
            id,
            CALL_MS,
            Payload::Invoke(v1::RpcInvoke {
                method: v1::RpcMethod::BotImport as i32,
                size: 64 * 1024 * 1024,
                ..Default::default()
            }),
        )
        .await;
        if id == 1 {
            assert_eq!(
                idle.next().await,
                frame(id, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
            );
        } else {
            idle.error(id, "limited").await;
        }
    }
    let mut other = Client::connect(&owner).await;
    assert_eq!(
        other
            .invoke(1, v1::RpcMethod::NodeInvite, Some(&json!({})))
            .await
            .status,
        200
    );
    let body = json!({"unused":"x".repeat(RPC_CHUNK_BYTES)});
    assert_eq!(
        other
            .invoke(2, v1::RpcMethod::BotImport, Some(&body))
            .await
            .status,
        400
    );
    idle.cancel(1).await;
    idle.barrier(1).await;
    idle.close().await;
    other.close().await;
    accounts::finish(harness).await;
}

#[tokio::test]
async fn rpc_argument_reservations_release_after_refusal_cancel_and_timeout() {
    let _arguments = ARGUMENT_TESTS.lock().await;
    let (harness, _home) = accounts::start().await;
    let owner = Device::owner(&harness).await;
    let first = owner.invite("first").await;
    let second = owner.invite("second").await;
    let mut a = Client::connect(&owner).await;
    let mut b = Client::connect(&first).await;
    let mut c = Client::connect(&second).await;
    let arguments = || {
        Payload::Invoke(v1::RpcInvoke {
            method: v1::RpcMethod::BotImport as i32,
            size: 64 * 1024 * 1024,
            ..Default::default()
        })
    };
    for client in [&mut a, &mut b] {
        client.send(1, CALL_MS, arguments()).await;
        assert_eq!(
            client.next().await,
            frame(1, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
        );
    }
    c.send(1, CALL_MS, arguments()).await;
    c.error(1, "limited").await;
    a.cancel(1).await;
    a.barrier(1).await;
    c.send(2, CALL_MS, arguments()).await;
    assert_eq!(
        c.next().await,
        frame(2, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
    );
    c.cancel(2).await;
    c.barrier(1).await;
    a.send(2, 100, arguments()).await;
    assert_eq!(
        a.next().await,
        frame(2, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
    );
    a.error(2, "timeout").await;
    a.send(3, CALL_MS, arguments()).await;
    assert_eq!(
        a.next().await,
        frame(3, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
    );
    a.cancel(3).await;
    a.barrier(2).await;
    b.cancel(1).await;
    b.barrier(1).await;
    a.close().await;
    b.close().await;
    c.close().await;
    accounts::finish(harness).await;
}

#[tokio::test]
async fn rpc_inline_arguments_work_when_the_chunk_budget_is_full() {
    let _arguments = ARGUMENT_TESTS.lock().await;
    let (harness, _home) = accounts::start().await;
    let owner = Device::owner(&harness).await;
    let member = owner.invite("member").await;
    let mut a = Client::connect(&owner).await;
    let mut b = Client::connect(&member).await;
    for client in [&mut a, &mut b] {
        client
            .send(
                1,
                CALL_MS,
                Payload::Invoke(v1::RpcInvoke {
                    method: v1::RpcMethod::BotImport as i32,
                    size: 64 * 1024 * 1024,
                    ..Default::default()
                }),
            )
            .await;
        assert_eq!(
            client.next().await,
            frame(1, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
        );
    }
    assert_eq!(
        a.invoke(2, v1::RpcMethod::NodeInvite, Some(&json!({})))
            .await
            .status,
        200
    );
    for client in [&mut a, &mut b] {
        client.cancel(1).await;
        client.barrier(1).await;
    }
    a.close().await;
    b.close().await;
    accounts::finish(harness).await;
}

#[tokio::test]
async fn rpc_one_account_cannot_hold_every_upload_slot() {
    let _uploads = UPLOAD_TESTS.lock().await;
    let (harness, _home) = accounts::start().await;
    let owner = Device::owner(&harness).await;
    let member = owner.invite("member").await;
    let mut idle = Client::connect(&member).await;
    for id in 1..=6 {
        idle.send(
            id,
            CALL_MS,
            Payload::Upload(upload(id as u8, "pending.txt", "text", 1, 0)),
        )
        .await;
        assert_eq!(
            idle.next().await,
            frame(id, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
        );
    }
    let mut same = Client::connect(&member).await;
    same.send(
        1,
        CALL_MS,
        Payload::Upload(upload(20, "pending.txt", "text", 1, 0)),
    )
    .await;
    same.error(1, "limited").await;
    let mut other = Client::connect(&owner).await;
    other
        .upload(1, upload(30, "note.txt", "text", 1, 0), b"x")
        .await;
    for id in 1..=6 {
        idle.cancel(id).await;
    }
    idle.barrier(1).await;
    idle.close().await;
    same.close().await;
    other.close().await;
    accounts::finish(harness).await;
}

#[tokio::test]
async fn rpc_domain_invokes_keep_workspace_authority_and_validate_structured_arguments() {
    let (harness, _home) = accounts::start().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    alice.bot("Alice private bot").await;
    bob.bot("Bob private bot").await;
    // Upgrade headers are not a second source of workspace authority.
    let bearer = format!("Bearer {}", alice.key);
    let ws = handshake(
        bob.addr,
        "/rpc",
        &[
            ("sec-websocket-protocol", PROTOCOL),
            ("authorization", &bearer),
        ],
    )
    .await
    .expect("upgrade");
    let mut client = Client(ws);
    client.send(0, 0, auth(&bob.key)).await;
    assert_eq!(
        client.next().await,
        frame(
            0,
            0,
            Payload::Ready(v1::RpcReady {
                device_id: bob.number
            })
        )
    );
    let listed = client.invoke(1, v1::RpcMethod::BotsList, None).await;
    assert_eq!(listed.status, 200);
    let listed = value(&listed).to_string();
    assert!(listed.contains("Bob private bot"));
    assert!(!listed.contains("Alice private bot"));

    // Valid protobuf values still need the domain's closed request schema.
    for (id, body) in [
        (2, json!([])),
        (3, json!({"name":7})),
        (
            4,
            json!({"name":"No extra authority", "device":alice.number}),
        ),
    ] {
        let reply = client
            .invoke(id, v1::RpcMethod::BotCreate, Some(&body))
            .await;
        assert_eq!(reply.status, 400);
        assert_eq!(value(&reply), json!({"error":"invalid"}));
    }
    // Canonical frames cannot make invalid structured values valid arguments.
    let field = v1::RpcField {
        name: "name".to_owned(),
        value: Some(v1::RpcValue {
            kind: Some(ValueKind::Text("Duplicate".to_owned())),
        }),
    };
    let mut unknown = encode_value(br#"{"name":"Unknown wire field"}"#).expect("arguments");
    unknown.extend_from_slice(&[0xf8, 0x07, 0]);
    let mut deep = v1::RpcValue {
        kind: Some(ValueKind::NullValue(true)),
    };
    for _ in 0..70 {
        deep = v1::RpcValue {
            kind: Some(ValueKind::Array(v1::RpcArray { items: vec![deep] })),
        };
    }
    let mut id = 5;
    for data in [
        vec![0],
        v1::RpcValue {
            kind: Some(ValueKind::NullValue(false)),
        }
        .encode_to_vec(),
        v1::RpcValue {
            kind: Some(ValueKind::Integer(0)),
        }
        .encode_to_vec(),
        v1::RpcValue {
            kind: Some(ValueKind::Real(f64::INFINITY)),
        }
        .encode_to_vec(),
        v1::RpcValue {
            kind: Some(ValueKind::Object(v1::RpcObject {
                fields: vec![field.clone(), field],
            })),
        }
        .encode_to_vec(),
        deep.encode_to_vec(),
        unknown,
    ] {
        client
            .send(
                id,
                CALL_MS,
                Payload::Invoke(v1::RpcInvoke {
                    method: v1::RpcMethod::BotCreate as i32,
                    size: u32::try_from(data.len()).expect("argument length"),
                    data,
                    ..Default::default()
                }),
            )
            .await;
        client.error(id, "invalid").await;
        id += 1;
    }
    // Query-bearing methods take only their allowlisted string-valued record.
    for body in [
        json!({"session_id":1}),
        json!({"path":"/api/bots"}),
        json!("session_id=1"),
    ] {
        let data = encode_value(body.to_string().as_bytes()).expect("query arguments");
        client
            .send(
                id,
                CALL_MS,
                Payload::Invoke(v1::RpcInvoke {
                    method: v1::RpcMethod::JobsList as i32,
                    size: u32::try_from(data.len()).expect("query length"),
                    data,
                    ..Default::default()
                }),
            )
            .await;
        client.error(id, "invalid").await;
        id += 1;
    }
    for meta in [
        v1::RpcInvoke {
            method: v1::RpcMethod::BotsList as i32,
            target: 1,
            ..Default::default()
        },
        v1::RpcInvoke {
            method: v1::RpcMethod::TelemetryGet as i32,
            scopes: 31,
            ..Default::default()
        },
        v1::RpcInvoke {
            method: v1::RpcMethod::BotsList as i32,
            size: 2,
            data: vec![8, 1],
            ..Default::default()
        },
    ] {
        client.send(id, CALL_MS, Payload::Invoke(meta)).await;
        client.error(id, "invalid").await;
        id += 1;
    }
    let unchanged = client.invoke(id, v1::RpcMethod::BotsList, None).await;
    assert_eq!(unchanged.status, 200);
    assert_eq!(value(&unchanged).to_string(), listed);
    id += 1;
    let created = client
        .invoke(
            id,
            v1::RpcMethod::BotCreate,
            Some(&json!({"name":"Created by authenticated Bob"})),
        )
        .await;
    assert_eq!(created.status, 201);
    let session = value(&created)["session_id"]
        .as_i64()
        .expect("created chat");
    let creator: i64 = sqlx::query_scalar(
        "SELECT b.created_by FROM croffle.bots b JOIN croffle.sessions s ON s.bot_id = b.id WHERE s.id = $1",
    ).bind(session).fetch_one(&harness.pool.workspace(&bob.user)).await.expect("acting device");
    assert_eq!(creator, bob.number);
    id += 1;
    let inbox = client.invoke(id, v1::RpcMethod::InboxGet, None).await;
    assert_eq!(inbox.status, 200);
    assert!(!inbox.etag.is_empty());
    id += 1;
    client
        .send(
            id,
            CALL_MS,
            Payload::Invoke(v1::RpcInvoke {
                method: v1::RpcMethod::InboxGet as i32,
                etag: inbox.etag.clone(),
                ..Default::default()
            }),
        )
        .await;
    let unchanged = client.reply(id).await;
    assert_eq!(unchanged.status, 304);
    assert_eq!(unchanged.etag, inbox.etag);
    assert_eq!(unchanged.size, 0);
    assert!(unchanged.data.is_empty());
    client.close().await;
    accounts::finish(harness).await;
}

#[tokio::test]
async fn rpc_domain_large_arguments_and_replies_obey_credit_offsets_and_metadata() {
    let env = Env::start().await;
    let device = Device::owner(&env.harness).await;
    let (_, bot) = env.chat(&device, "Large documents").await;
    let mut client = Client::connect(&device).await;
    let content = "document line\n".repeat(4500);
    let metadata = json!({
        "signed":i64::MIN, "unsigned":u64::MAX, "above_safe":9_007_199_254_740_993_u64,
        "nested":[null, true, -1, "한글"]
    });
    let body = json!({"bot_id":bot, "op":"create", "title":"Credited document", "content":content, "metadata":metadata});
    let encoded = encode_value(body.to_string().as_bytes()).expect("arguments");
    assert!(encoded.len() > RPC_CHUNK_BYTES);
    let reply = client
        .invoke(1, v1::RpcMethod::Documents, Some(&body))
        .await;
    assert_eq!(reply.status, 200);
    assert!(reply.size as usize > RPC_CHUNK_BYTES);
    let created = value(&reply);
    assert_eq!(created["content"], content);
    assert_eq!(created["metadata"], metadata);
    let read = client
        .invoke(
            2,
            v1::RpcMethod::Documents,
            Some(&json!({"bot_id":bot,"op":"read","id":created["id"]})),
        )
        .await;
    assert_eq!(read.status, 200);
    assert_eq!(value(&read)["content"], content);
    assert_eq!(value(&read)["metadata"], metadata);

    // Credit permits exactly the requested offset and length, including the final range.
    for (id, offset, length) in [
        (3, 1, RPC_CHUNK_BYTES),
        (4, 0, RPC_CHUNK_BYTES - 1),
        (5, 0, RPC_CHUNK_BYTES + 1),
    ] {
        client
            .send(
                id,
                CALL_MS,
                Payload::Invoke(v1::RpcInvoke {
                    method: v1::RpcMethod::Documents as i32,
                    size: u32::try_from(encoded.len()).expect("size"),
                    ..Default::default()
                }),
            )
            .await;
        assert_eq!(
            client.next().await,
            frame(id, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
        );
        client
            .send(
                id,
                0,
                Payload::Chunk(v1::RpcChunk {
                    offset,
                    data: encoded[..length].to_vec(),
                }),
            )
            .await;
        client.error(id, "invalid").await;
    }
    for id in 6..=7 {
        client
            .send(
                id,
                CALL_MS,
                Payload::Invoke(v1::RpcInvoke {
                    method: v1::RpcMethod::Documents as i32,
                    size: u32::try_from(encoded.len()).expect("size"),
                    ..Default::default()
                }),
            )
            .await;
        assert_eq!(
            client.next().await,
            frame(id, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
        );
        client
            .send(
                id,
                0,
                Payload::Chunk(v1::RpcChunk {
                    offset: 0,
                    data: encoded[..RPC_CHUNK_BYTES].to_vec(),
                }),
            )
            .await;
        assert_eq!(
            client.next().await,
            frame(
                id,
                0,
                Payload::Credit(v1::RpcCredit {
                    offset: u32::try_from(RPC_CHUNK_BYTES).expect("offset"),
                })
            )
        );
        if id == 6 {
            client
                .send(
                    id,
                    0,
                    Payload::Chunk(v1::RpcChunk {
                        offset: u32::try_from(RPC_CHUNK_BYTES).expect("offset"),
                        data: encoded[RPC_CHUNK_BYTES..encoded.len() - 1].to_vec(),
                    }),
                )
                .await;
            client.error(id, "invalid").await;
        } else {
            client.cancel(id).await;
            client.barrier(40).await;
        }
    }
    client
        .send(
            8,
            100,
            Payload::Invoke(v1::RpcInvoke {
                method: v1::RpcMethod::Documents as i32,
                size: u32::try_from(encoded.len()).expect("size"),
                ..Default::default()
            }),
        )
        .await;
    assert_eq!(
        client.next().await,
        frame(8, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
    );
    client.error(8, "timeout").await;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.documents WHERE title = 'Credited document'",
    )
    .fetch_one(&env.harness.pool)
    .await
    .expect("document count");
    assert_eq!(count, 1, "incomplete invokes never create a document");
    client.close().await;
    env.finish().await;
}

#[tokio::test]
async fn rpc_watch_invalidations_are_subscription_scoped_and_do_not_cross_workspaces() {
    let (harness, _home) = accounts::start().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    let mut a = Client::connect(&alice).await;
    let mut b = Client::connect(&bob).await;
    let mut writer = Client::connect(&alice).await;
    for client in [&mut a, &mut b] {
        client
            .send(
                1,
                CALL_MS,
                Payload::Subscribe(v1::RpcSubscribe {
                    after: 0,
                    recent: true,
                    rooms: false,
                }),
            )
            .await;
        client.subscribed(1).await;
    }
    // Refreshing a resource must not invalidate it and start a refresh loop.
    let listed = writer.invoke(1, v1::RpcMethod::BotsList, None).await;
    assert_eq!(listed.status, 200);
    assert_eq!(value(&listed), json!([]));
    for client in [&mut a, &mut b] {
        client
            .send(0, 0, Payload::Ping(v1::Ping { nonce: 53 }))
            .await;
        assert_eq!(
            client.wire_next().await,
            frame(0, 0, Payload::Ping(v1::Ping { nonce: 53 }))
        );
    }
    // A mutation returns its own correlated reply; invalidations only use the live subscription ID.
    let created = writer
        .invoke(
            2,
            v1::RpcMethod::BotCreate,
            Some(&json!({"name":"Only Alice sees this"})),
        )
        .await;
    assert_eq!(created.status, 201);
    writer
        .send(0, 0, Payload::Ping(v1::Ping { nonce: 54 }))
        .await;
    assert_eq!(
        writer.wire_next().await,
        frame(0, 0, Payload::Ping(v1::Ping { nonce: 54 }))
    );
    loop {
        let frame = a.wire_next().await;
        assert_eq!(frame.id, 1);
        match frame.payload.expect("payload") {
            Payload::Changed(changed)
                if changed.methods.contains(&(v1::RpcMethod::BotsList as i32)) =>
            {
                assert!(!changed.methods.contains(&(v1::RpcMethod::BotCreate as i32)));
                break;
            }
            Payload::Changed(_) | Payload::Event(_) => {}
            other => panic!("unexpected subscription payload: {other:?}"),
        }
    }
    b.send(0, 0, Payload::Ping(v1::Ping { nonce: 55 })).await;
    assert_eq!(
        b.wire_next().await,
        frame(0, 0, Payload::Ping(v1::Ping { nonce: 55 }))
    );
    a.cancel(1).await;
    a.send(0, 0, Payload::Ping(v1::Ping { nonce: 56 })).await;
    loop {
        let pending = a.wire_next().await;
        match pending.payload.as_ref().expect("payload") {
            Payload::Event(_) | Payload::Changed(_) if pending.id == 1 => {}
            Payload::Ping(v1::Ping { nonce: 56 }) => {
                assert_eq!(pending.id, 0);
                break;
            }
            other => panic!("unexpected cancellation barrier: {other:?}"),
        }
    }
    let created = writer
        .invoke(
            3,
            v1::RpcMethod::BotCreate,
            Some(&json!({"name":"No cancelled watcher"})),
        )
        .await;
    assert_eq!(created.status, 201);
    a.send(0, 0, Payload::Ping(v1::Ping { nonce: 57 })).await;
    assert_eq!(
        a.wire_next().await,
        frame(0, 0, Payload::Ping(v1::Ping { nonce: 57 }))
    );
    let listed = a.invoke(2, v1::RpcMethod::BotsList, None).await;
    assert_eq!(listed.status, 200);
    assert!(value(&listed).to_string().contains("No cancelled watcher"));
    a.close().await;
    b.close().await;
    writer.close().await;
    accounts::finish(harness).await;
}

#[tokio::test]
async fn managers_refresh_active_invites_on_issue_and_cancel() {
    use v1::RpcMethod::LinksList;
    let (harness, _home) = accounts::start().await;
    let owner = Device::owner(&harness).await;
    let admin = owner.invite("manager").await;
    owner
        .post(
            ACCOUNTS,
            &json!({"op":"role","user":admin.user,"role":"admin"}),
        )
        .await;
    let mut watcher = Client::connect(&admin).await;
    watcher
        .send(
            1,
            CALL_MS,
            Payload::Subscribe(v1::RpcSubscribe {
                recent: true,
                ..Default::default()
            }),
        )
        .await;
    watcher.subscribed(1).await;
    let issued = owner.invitation().await;
    for id in [2, 3] {
        if id == 3 {
            owner
                .post(
                    ACCOUNTS,
                    &json!({"op":"cancel_link","kind":"invite","id":issued["link"]["id"]}),
                )
                .await;
        }
        loop {
            let frame = watcher.wire_next().await;
            if let Some(Payload::Changed(changed)) = frame.payload
                && changed.methods.contains(&(LinksList as i32))
            {
                break;
            }
        }
        let listed = value(&watcher.invoke(id, LinksList, None).await);
        if id == 2 {
            assert_eq!(listed["links"], json!([issued["link"]]));
        } else {
            assert_eq!(listed["links"], json!([]));
        }
    }
    watcher.close().await;
    accounts::finish(harness).await;
}

#[tokio::test]
async fn another_device_refreshes_remembered_answers_after_each_deletion() {
    use v1::RpcMethod::{AiAskingAnswerDelete, AiAskingAnswersList, AiAskingSet};
    let env = Env::start().await;
    let phone = Device::owner(&env.harness).await;
    let mac = Device::owner(&env.harness).await;
    let (_, bot) = env.chat(&phone, "Preferences").await;
    sqlx::query(
        "INSERT INTO croffle.asking_preferences (bot_id, key, topic, question, answer) \
         SELECT $1, decode(repeat(c, 64), 'hex'), 'Report', c, 'true'::jsonb \
         FROM (VALUES ('a'), ('b')) AS choices(c)",
    )
    .bind(bot)
    .execute(&env.harness.pool)
    .await
    .expect("two preferences");
    let mut watcher = Client::connect(&phone).await;
    let mut writer = Client::connect(&mac).await;
    watcher
        .send(
            1,
            CALL_MS,
            Payload::Subscribe(v1::RpcSubscribe {
                after: 0,
                recent: true,
                rooms: false,
            }),
        )
        .await;
    watcher.subscribed(1).await;
    let query = json!({"bot_id":bot});
    let first = value(&writer.invoke(1, AiAskingAnswersList, Some(&query)).await);
    assert_eq!(first["total"], 2);
    for (id, method, body, left) in [
        (
            2,
            AiAskingAnswerDelete,
            json!({"bot_id":bot,"id":first["answers"][0]["id"]}),
            1,
        ),
        (3, AiAskingSet, json!({"bot_id":bot,"forget":true}), 0),
    ] {
        assert_eq!(writer.invoke(id, method, Some(&body)).await.status, 200);
        loop {
            let change = watcher.wire_next().await;
            assert_eq!(change.id, 1);
            if let Some(Payload::Changed(changed)) = change.payload
                && changed.methods.contains(&(AiAskingAnswersList as i32))
            {
                break;
            }
        }
        let page = watcher.invoke(id, AiAskingAnswersList, Some(&query)).await;
        assert_eq!(value(&page)["total"], left);
    }
    watcher.close().await;
    writer.close().await;
    env.finish().await;
}

#[tokio::test]
async fn rpc_default_browser_availability_pushes_nodes_list_changes() {
    let db = TestDb::migrated().await;
    let pool = db.pool().await;
    let browser = support::BrowserHome::default();
    let home = tempfile::tempdir().expect("AI home");
    let state = AppState::with_nodes(
        pool.clone(),
        Ai::new(home.path().to_path_buf()),
        browser.hub(),
    );
    let server = TestServer::serve(http::router(state), IngressPolicy::default()).await;
    let harness = Harness { db, pool, server };
    let device = Device::owner(&harness).await;
    let mut subscriber = Client::connect(&device).await;
    let mut reader = Client::connect(&device).await;
    subscriber
        .send(
            1,
            CALL_MS,
            Payload::Subscribe(v1::RpcSubscribe {
                after: 0,
                recent: true,
                rooms: false,
            }),
        )
        .await;
    subscriber.subscribed(1).await;
    let unavailable = reader.invoke(1, v1::RpcMethod::NodesList, None).await;
    assert_eq!(unavailable.status, 200);
    assert!(!unavailable.browser);
    assert_eq!(value(&unavailable), json!([]));

    let mut service = Some(browser.serve());
    for (id, available) in [(2, true), (3, false)] {
        if !available {
            drop(service.take());
        }
        loop {
            let changed = subscriber.wire_next().await;
            assert_eq!((changed.id, changed.timeout_ms), (1, 0));
            match changed.payload.expect("subscription payload") {
                Payload::Changed(changed)
                    if changed.methods.contains(&(v1::RpcMethod::NodesList as i32)) =>
                {
                    break;
                }
                Payload::Changed(_) => {}
                other => panic!("unexpected browser availability payload: {other:?}"),
            }
        }
        let nodes = reader.invoke(id, v1::RpcMethod::NodesList, None).await;
        assert_eq!(nodes.status, 200);
        assert_eq!(nodes.browser, available);
        assert_eq!(
            value(&nodes),
            json!([]),
            "the default browser is not a paired node"
        );
    }
    subscriber.close().await;
    reader.close().await;
    harness.finish().await;
}

#[tokio::test]
async fn rpc_chat_and_decision_actions_return_correlated_results_without_replaying() {
    let harness = Harness::manual().await;
    let device = Device::owner(&harness).await;
    let session = device.bot("Action results").await["session_id"]
        .as_i64()
        .expect("chat");
    let mut client = Client::connect(&device).await;
    client
        .send(
            1,
            CALL_MS,
            Payload::SendChat(v1::SendChat {
                session_id: session,
                text: "/run rm -rf /tmp/croffle-rpc-denied".to_owned(),
                ..Default::default()
            }),
        )
        .await;
    assert_eq!(
        client.wire_next().await,
        frame(1, 0, Payload::Ok(v1::RpcOk {}))
    );
    let approval: i64 = sqlx::query_scalar(
        "SELECT id FROM croffle.approvals WHERE session_id = $1 AND state = 'pending'",
    )
    .bind(session)
    .fetch_one(&harness.pool)
    .await
    .expect("committed request");
    client
        .send(
            2,
            CALL_MS,
            Payload::Decide(v1::Decide {
                approval_id: approval,
                approve: false,
            }),
        )
        .await;
    assert_eq!(
        client.wire_next().await,
        frame(2, 0, Payload::Ok(v1::RpcOk {}))
    );
    client
        .send(
            3,
            CALL_MS,
            Payload::Decide(v1::Decide {
                approval_id: approval,
                approve: false,
            }),
        )
        .await;
    client.error(3, "conflict").await;
    client
        .send(
            4,
            CALL_MS,
            Payload::SendChat(v1::SendChat {
                session_id: i64::MAX,
                text: "No such chat".to_owned(),
                ..Default::default()
            }),
        )
        .await;
    client.error(4, "invalid").await;
    let missing = Payload::Decide(v1::Decide {
        approval_id: i64::MAX,
        approve: false,
    });
    client.send(5, CALL_MS, missing.clone()).await;
    client.error(5, "invalid").await;
    client.send(5, CALL_MS, missing).await;
    client.terminal("invalid").await;

    // Reconnection alone replays neither a sent chat nor its completed decision.
    let mut reconnected = Client::connect(&device).await;
    let history = reconnected
        .invoke(
            1,
            v1::RpcMethod::ChatHistory,
            Some(&json!({
                "session_id":session, "after":0,
            })),
        )
        .await;
    assert_eq!(history.status, 200);
    let history = value(&history);
    let events = history["events"].as_array().expect("history events");
    assert_eq!(
        events
            .iter()
            .filter(|event| event["kind"] == "user")
            .count(),
        1
    );
    let decisions: Vec<_> = events
        .iter()
        .filter(|event| event["kind"] == "approval_denied")
        .collect();
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0]["actor_id"], device.number);
    assert_eq!(decisions[0]["approval_id"], approval);
    let state: (String, i64) =
        sqlx::query_as("SELECT state, decided_by FROM croffle.approvals WHERE id = $1")
            .bind(approval)
            .fetch_one(&harness.pool)
            .await
            .expect("durable decision");
    assert_eq!(state, ("denied".to_owned(), device.number));
    reconnected.close().await;
    harness.finish().await;
}

#[tokio::test]
async fn rpc_recent_snapshot_keeps_pending_hidden_approvals_and_resumes_exclusively() {
    let env = Env::start().await;
    let device = Device::owner(&env.harness).await;
    let chat = env.chat(&device, "Recent visible history").await;
    env.append(&device, chat, "Older than the recent window")
        .await;
    let hidden: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
         VALUES ($1, false, 'Hidden approval', true) RETURNING id",
    )
    .bind(chat.1)
    .fetch_one(&env.harness.pool)
    .await
    .expect("hidden chat");
    let approval: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.approvals (session_id, requested_by, action, ai_turn) \
         VALUES ($1, $2, 'deploy', 1) RETURNING id",
    )
    .bind(hidden)
    .bind(device.number)
    .fetch_one(&env.harness.pool)
    .await
    .expect("pending approval");
    let mut requested = env
        .events
        .append(
            device.number,
            v1::Event {
                kind: "approval_requested".to_owned(),
                session_id: hidden,
                bot_id: chat.1,
                approval_id: approval,
                text: "deploy".to_owned(),
                ..Default::default()
            },
        )
        .await
        .expect("approval event");
    requested.session_id = 0;
    let mut messages = Vec::new();
    for index in 0..105 {
        messages.push(
            env.append(&device, chat, &format!("Recent message {index}"))
                .await,
        );
    }
    let hidden_tail = env
        .append(
            &device,
            (hidden, chat.1),
            "Never expose the channel transcript",
        )
        .await;
    let mut fresh = Client::connect(&device).await;
    fresh
        .send(
            1,
            CALL_MS,
            Payload::Subscribe(v1::RpcSubscribe {
                after: 0,
                recent: true,
                rooms: false,
            }),
        )
        .await;
    let (events, subscribed) = fresh.snapshot(1).await;
    let ready = subscribed.ready.expect("snapshot readiness");
    assert_eq!(ready.device_id, device.number);
    assert_eq!(ready.cursor, hidden_tail.cursor);
    assert_eq!(subscribed.through, hidden_tail.cursor);
    let mut expected = vec![requested];
    expected.extend_from_slice(&messages[5..]);
    assert_eq!(
        events, expected,
        "pending requests precede the newest visible window"
    );
    fresh.cancel(1).await;
    fresh.barrier(60).await;
    fresh
        .send(
            2,
            CALL_MS,
            Payload::Subscribe(v1::RpcSubscribe {
                after: messages[102].cursor,
                recent: true,
                rooms: false,
            }),
        )
        .await;
    assert_eq!(
        fresh.subscribed(2).await,
        (messages[103..].to_vec(), hidden_tail.cursor)
    );
    fresh.close().await;
    env.finish().await;
}

#[tokio::test]
async fn rpc_handshake_guards_and_device_authentication_are_fail_closed() {
    let env = Env::start().await;
    let device = Device::owner(&env.harness).await;
    let addr = device.addr;
    for (path, headers, status) in [
        ("/rpc", vec![], 400),
        (
            "/rpc",
            vec![("sec-websocket-protocol", "croffle.rpc.v0")],
            400,
        ),
        (
            "/rpc?key=not-a-credential",
            vec![("sec-websocket-protocol", PROTOCOL)],
            400,
        ),
        (
            "/rpc",
            vec![
                ("sec-websocket-protocol", PROTOCOL),
                ("origin", "https://other.example.com"),
            ],
            403,
        ),
        (
            "/rpc",
            vec![
                ("sec-websocket-protocol", PROTOCOL),
                ("x-forwarded-for", "203.0.113.7"),
            ],
            403,
        ),
    ] {
        assert_eq!(handshake(addr, path, &headers).await.err(), Some(status));
    }
    support::request(addr, "POST", "/rpc", &[])
        .await
        .assert_json(405, r#"{"error":"method_not_allowed"}"#);
    let origin = format!("http://{addr}");
    let ws = handshake(
        addr,
        "/rpc",
        &[("sec-websocket-protocol", PROTOCOL), ("origin", &origin)],
    )
    .await
    .expect("same-origin upgrade");
    let mut same_origin = Client(ws);
    same_origin.send(0, 0, auth(&device.key)).await;
    assert_eq!(
        same_origin.next().await,
        frame(
            0,
            0,
            Payload::Ready(v1::RpcReady {
                device_id: device.number
            })
        )
    );
    same_origin.close().await;

    let (_, node) = pair(&env.harness, Kind::Node).await;
    let wrong = "0".repeat(64);
    for (key, code) in [(&wrong, "unauthorized"), (&node, "forbidden")] {
        let mut client = Client::open(addr).await;
        client.send(0, 0, auth(key)).await;
        client.terminal(code).await;
    }
    let silent = Client::open(addr).await;
    tokio::task::yield_now().await;
    support::pass(croffle_engine::rpc::AUTH_TIMEOUT + support::MARGIN).await;
    silent.terminal("unavailable").await;
    for payload in [
        list(1),
        Payload::Invoke(v1::RpcInvoke {
            method: v1::RpcMethod::BotsList as i32,
            ..Default::default()
        }),
    ] {
        let mut unauthenticated = Client::open(addr).await;
        unauthenticated.send(1, CALL_MS, payload).await;
        unauthenticated.terminal("invalid").await;
    }
    let mut cursor = Client::open(addr).await;
    cursor
        .unchecked(frame(
            0,
            0,
            Payload::Authenticate(v1::Authenticate {
                key: device.key.clone(),
                cursor: 1,
            }),
        ))
        .await;
    cursor.terminal("invalid").await;

    // An idle connection is revoked without any request to trigger a check.
    let mut idle = Client::connect(&device).await;
    idle.send(
        1,
        CALL_MS,
        Payload::Subscribe(v1::RpcSubscribe {
            after: 0,
            recent: false,
            rooms: false,
        }),
    )
    .await;
    idle.subscribed(1).await;
    Auth::new(env.harness.pool.clone())
        .revoke(device.number)
        .await
        .expect("revoke device");
    idle.terminal("unauthorized").await;
    let mut revoked = Client::open(addr).await;
    revoked.send(0, 0, auth(&device.key)).await;
    revoked.terminal("unauthorized").await;
    env.finish().await;
}

#[tokio::test]
async fn rpc_rejects_bad_wire_control_frames_and_reused_or_decreasing_ids() {
    let env = Env::start().await;
    let device = Device::owner(&env.harness).await;
    for message in [
        Message::Text("not protobuf".into()),
        Message::Binary(vec![0xff].into()),
        {
            let mut bytes =
                encode_rpc(&frame(0, 0, Payload::Ping(v1::Ping { nonce: 1 }))).expect("ping");
            bytes.extend_from_slice(&[0xf8, 0x07, 0]); // Unknown field: never canonical.
            Message::Binary(bytes.into())
        },
    ] {
        let mut client = Client::connect(&device).await;
        client.raw(message).await;
        client.terminal("invalid").await;
    }
    let mut oversized = Client::connect(&device).await;
    oversized
        .raw(Message::Binary(vec![0; MAX_RPC_BYTES + 1].into()))
        .await;
    assert!(matches!(
        tokio::time::timeout(WAIT, oversized.0.next())
            .await
            .expect("oversized frame rejected"),
        None | Some(Err(_)) | Some(Ok(Message::Close(_)))
    ));
    drop(oversized);
    for bad in [
        frame(0, CALL_MS, list(1)),
        frame(1, 0, list(1)),
        frame(1, 180_001, list(1)),
        frame(0, 1, Payload::Ping(v1::Ping { nonce: 1 })),
        frame(1, 1, Payload::Cancel(v1::RpcCancel {})),
        frame(0, 0, auth(&device.key)),
    ] {
        let mut client = Client::connect(&device).await;
        client.unchecked(bad).await;
        client.terminal("invalid").await;
    }
    for next in [7, 6] {
        let mut client = Client::connect(&device).await;
        client.send(7, CALL_MS, list(0)).await;
        client.error(7, "invalid").await;
        client.send(next, CALL_MS, list(0)).await;
        client.terminal("invalid").await;
    }
    env.finish().await;
}

#[tokio::test]
async fn rpc_replays_every_page_resumes_after_disconnect_and_delivers_live_without_duplicates() {
    let env = Env::start().await;
    let device = Device::owner(&env.harness).await;
    let chat = env.chat(&device, "Visible").await;
    let hidden: i64 = sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) VALUES ($1, false, 'Channel', true) RETURNING id")
        .bind(chat.1).fetch_one(&env.harness.pool).await.expect("hidden chat");
    let mut expected = env.events.page(0).await.expect("initial events");
    for n in 0..103 {
        expected.push(env.append(&device, chat, &format!("Message {n}")).await);
    }
    let hidden_tail = env
        .append(&device, (hidden, chat.1), "Never sent to a page")
        .await;
    let mut first = Client::connect(&device).await;
    first
        .send(
            1,
            CALL_MS,
            Payload::Subscribe(v1::RpcSubscribe {
                after: 0,
                recent: false,
                rooms: false,
            }),
        )
        .await;
    // Race one write against the replay/live handoff, using the actual shared wake handle.
    let racing = env.append(&device, chat, "At replay handoff").await;
    expected.push(racing.clone());
    let (mut seen, through) = first.subscribed(1).await;
    assert!(through >= hidden_tail.cursor);
    if seen.last().map(|event| event.cursor) != Some(racing.cursor) {
        seen.push(first.event(1).await);
    }
    assert_eq!(
        seen, expected,
        "zero starts at the beginning, not the recent-event window"
    );
    assert!(seen.iter().all(|event| event.session_id != hidden));
    let hidden_only = env
        .append(&device, (hidden, chat.1), "Hidden checkpoint only")
        .await;
    let mut checkpoint = Client::connect(&device).await;
    checkpoint
        .send(
            1,
            CALL_MS,
            Payload::Subscribe(v1::RpcSubscribe {
                after: racing.cursor,
                recent: false,
                rooms: false,
            }),
        )
        .await;
    assert_eq!(
        checkpoint.subscribed(1).await,
        (Vec::new(), hidden_only.cursor)
    );
    checkpoint.close().await;
    first
        .send(
            2,
            CALL_MS,
            Payload::Subscribe(v1::RpcSubscribe {
                after: 0,
                recent: false,
                rooms: false,
            }),
        )
        .await;
    first.error(2, "limited").await;

    let applied = env.append(&device, chat, "Applied before disconnect").await;
    assert_eq!(first.event(1).await, applied);
    seen.push(applied.clone());
    let missed = env
        .append(&device, chat, "Committed but unread on the old socket")
        .await;
    // Do not read the old socket's copy. Resume from application state, not bytes sent.
    drop(first);
    let away = env
        .append(&device, chat, "Committed while disconnected")
        .await;
    let mut resumed = Client::connect(&device).await;
    resumed
        .send(
            1,
            CALL_MS,
            Payload::Subscribe(v1::RpcSubscribe {
                after: applied.cursor,
                recent: false,
                rooms: false,
            }),
        )
        .await;
    let (replay, ready) = resumed.subscribed(1).await;
    assert_eq!(replay, [missed.clone(), away.clone()]);
    assert_eq!(ready, away.cursor);
    seen.extend(replay);
    let live = env.append(&device, chat, "Live after reconnect").await;
    assert_eq!(resumed.event(1).await, live);
    seen.push(live.clone());
    expected.extend([applied, missed, away, live]);
    assert_eq!(seen, expected);
    assert!(seen.windows(2).all(|pair| pair[0].cursor < pair[1].cursor));
    resumed.cancel(1).await;
    resumed.barrier(10).await;
    env.append(&device, chat, "After subscription cancellation")
        .await;
    resumed.barrier(11).await;
    resumed
        .send(
            2,
            CALL_MS,
            Payload::Subscribe(v1::RpcSubscribe {
                after: ready + 10_000,
                recent: false,
                rooms: false,
            }),
        )
        .await;
    resumed.error(2, "conflict").await;
    resumed
        .unchecked(frame(
            3,
            CALL_MS,
            Payload::Subscribe(v1::RpcSubscribe {
                after: -1,
                recent: false,
                rooms: false,
            }),
        ))
        .await;
    resumed.terminal("invalid").await;
    env.finish().await;
}

#[tokio::test]
async fn rpc_concurrent_reads_are_correlated_monotone_and_idempotent_across_devices() {
    let env = Env::start().await;
    let phone = Device::owner(&env.harness).await;
    let mac = Device::owner(&env.harness).await;
    let chat = env.chat(&phone, "Unread").await;
    let mut messages = Vec::new();
    for n in 0..8 {
        messages.push(env.append(&phone, chat, &format!("Unread {n}")).await);
    }
    let mut a = Client::connect(&phone).await;
    let mut b = Client::connect(&mac).await;
    // All calls are outstanding together; completion order is not assumed.
    for (n, event) in messages.iter().rev().enumerate() {
        let client = if n % 2 == 0 { &mut a } else { &mut b };
        client
            .send(
                u32::try_from(n / 2 + 1).expect("id"),
                CALL_MS,
                mark(chat.0, event.cursor),
            )
            .await;
    }
    for client in [&mut a, &mut b] {
        let mut ids = BTreeSet::new();
        for _ in 0..4 {
            let response = client.next().await;
            assert_eq!(response.timeout_ms, 0);
            assert!(matches!(response.payload, Some(Payload::Ok(v1::RpcOk {}))));
            assert!(ids.insert(response.id), "duplicate completion");
        }
        assert_eq!(ids, BTreeSet::from([1, 2, 3, 4]));
    }
    let last = messages.last().expect("messages").cursor;
    let read: i64 =
        sqlx::query_scalar("SELECT cursor FROM croffle.chat_reads WHERE session_id = $1")
            .bind(chat.0)
            .fetch_one(&env.harness.pool)
            .await
            .expect("read mark");
    assert_eq!(read, last);
    let marks: Vec<String> = sqlx::query_scalar(
        "SELECT text FROM croffle.events WHERE kind = 'chat_read' ORDER BY cursor",
    )
    .fetch_all(&env.harness.pool)
    .await
    .expect("read events");
    let positions: Vec<i64> = marks
        .iter()
        .map(|text| {
            text.rsplit(':')
                .next()
                .expect("cursor")
                .parse()
                .expect("number")
        })
        .collect();
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(positions.last(), Some(&last));
    for (id, cursor) in [(5, last), (6, messages[0].cursor)] {
        a.send(id, CALL_MS, mark(chat.0, cursor)).await;
        assert_eq!(a.next().await, frame(id, 0, Payload::Ok(v1::RpcOk {})));
    }
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.events WHERE kind = 'chat_read'")
            .fetch_one(&env.harness.pool)
            .await
            .expect("count marks");
    assert_eq!(count, i64::try_from(marks.len()).expect("mark count"));
    a.send(7, CALL_MS, mark(chat.0, last + 10_000)).await;
    a.error(7, "conflict").await;
    a.send(
        8,
        CALL_MS,
        Payload::MarkRead(v1::RpcMarkRead {
            chat: chat.0,
            cursor: last,
            room: "ab".repeat(16),
            count: 1,
        }),
    )
    .await;
    a.error(8, "invalid").await;
    a.close().await;
    b.close().await;
    env.finish().await;
}

#[tokio::test]
async fn rpc_room_read_marks_move_by_message_count_and_reject_future_or_mixed_targets() {
    let env = Env::start().await;
    let phone = Device::owner(&env.harness).await;
    let mac = Device::owner(&env.harness).await;
    let room = "ab".repeat(16);
    let friend = "cd".repeat(16);
    let messages: Vec<_> = (1..=3)
        .map(|n| {
            json!({
                "id":format!("{n:032x}"), "author":friend, "kind":"message", "target":null,
                "reply_to":null, "text":"Hello", "via_bot":false
            })
        })
        .collect();
    let timeline = json!({
        "id":room, "title":"Trip", "host":phone.user, "status":"active",
        "members":[
            {"id":phone.user, "name":"Me", "bot":null, "allow_bots":false},
            {"id":friend, "name":"Friend", "bot":null, "allow_bots":false}
        ],
        "messages":messages
    });
    sqlx::query("INSERT INTO croffle.people_rooms (id, me, timeline) VALUES ($1, $2, $3)")
        .bind(&room)
        .bind(&phone.user)
        .bind(timeline)
        .execute(&env.harness.pool)
        .await
        .expect("shared room");
    let seen = |count| {
        Payload::MarkRead(v1::RpcMarkRead {
            room: room.clone(),
            count,
            ..Default::default()
        })
    };
    let mut a = Client::connect(&phone).await;
    let mut b = Client::connect(&mac).await;
    a.send(1, CALL_MS, seen(2)).await;
    assert_eq!(a.next().await, frame(1, 0, Payload::Ok(v1::RpcOk {})));
    for (id, count) in [(1, 1), (2, 3), (3, 3)] {
        b.send(id, CALL_MS, seen(count)).await;
        assert_eq!(b.next().await, frame(id, 0, Payload::Ok(v1::RpcOk {})));
    }
    a.send(2, CALL_MS, seen(4)).await;
    a.error(2, "conflict").await;
    a.send(
        3,
        CALL_MS,
        Payload::MarkRead(v1::RpcMarkRead {
            chat: 1,
            cursor: 1,
            room: room.clone(),
            count: 1,
        }),
    )
    .await;
    a.error(3, "invalid").await;
    a.send(
        4,
        CALL_MS,
        Payload::MarkRead(v1::RpcMarkRead {
            room: "ef".repeat(16),
            count: 1,
            ..Default::default()
        }),
    )
    .await;
    a.error(4, "invalid").await;
    let count: i64 = sqlx::query_scalar("SELECT count FROM croffle.room_reads WHERE room = $1")
        .bind(&room)
        .fetch_one(&env.harness.pool)
        .await
        .expect("room mark");
    assert_eq!(count, 3);
    let marks: Vec<(i64, String)> = sqlx::query_as(
        "SELECT actor_id, text FROM croffle.events WHERE kind = 'chat_read' ORDER BY cursor",
    )
    .fetch_all(&env.harness.pool)
    .await
    .expect("room read events");
    assert_eq!(
        marks,
        [
            (phone.number, format!("room:{room}:2")),
            (mac.number, format!("room:{room}:3"))
        ]
    );
    a.close().await;
    b.close().await;
    env.finish().await;
}

#[tokio::test]
async fn rpc_limits_cancel_timeout_and_disconnect_release_pending_work_without_writes() {
    let _uploads = UPLOAD_TESTS.lock().await;
    let env = Env::start().await;
    let device = Device::owner(&env.harness).await;
    let chat = env.chat(&device, "Blocked reads").await;
    let message = env.append(&device, chat, "Still unread").await;
    let mut client = Client::connect(&device).await;
    client
        .send(
            1,
            CALL_MS,
            Payload::Subscribe(v1::RpcSubscribe {
                after: message.cursor,
                recent: false,
                rooms: false,
            }),
        )
        .await;
    assert_eq!(client.subscribed(1).await, (Vec::new(), message.cursor));
    for id in 2..=7 {
        client
            .send(
                id,
                CALL_MS,
                Payload::Upload(upload(
                    u8::try_from(id).expect("token"),
                    "pending.txt",
                    "text",
                    1,
                    0,
                )),
            )
            .await;
        assert_eq!(
            client.next().await,
            frame(id, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
        );
    }
    client
        .send(
            8,
            CALL_MS,
            Payload::Upload(upload(8, "seventh.txt", "text", 1, 0)),
        )
        .await;
    client.error(8, "limited").await;
    let other_account = device.invite("other").await;
    let mut second = Client::connect(&other_account).await;
    for id in 1..=6 {
        second
            .send(
                id,
                CALL_MS,
                Payload::Upload(upload(
                    100 + u8::try_from(id).expect("token"),
                    "aggregate.txt",
                    "text",
                    1,
                    0,
                )),
            )
            .await;
        assert_eq!(
            second.next().await,
            frame(id, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
        );
    }
    let mut third = Client::connect(&other_account).await;
    third
        .send(
            1,
            CALL_MS,
            Payload::Upload(upload(110, "over-global-limit.txt", "text", 1, 0)),
        )
        .await;
    third.error(1, "limited").await;
    for id in 1..=6 {
        second.cancel(id).await;
    }
    second.barrier(1).await;
    second.close().await;
    third
        .send(
            2,
            CALL_MS,
            Payload::Upload(upload(110, "after-global-limit.txt", "text", 1, 0)),
        )
        .await;
    assert_eq!(
        third.next().await,
        frame(2, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
    );
    third.cancel(2).await;
    third.barrier(1).await;
    third.close().await;
    // A separate pool keeps the lock holder out of the server's ten-connection budget.
    let lock_pool = env.harness.db.pool().await;
    let mut lock = lock_pool.begin().await.expect("lock transaction");
    sqlx::query("LOCK TABLE croffle.chat_reads IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .expect("hold reads");
    for id in 9..=17 {
        client.send(id, CALL_MS, mark(chat.0, message.cursor)).await;
    }
    client.barrier(1).await;
    client.send(18, CALL_MS, list(message.cursor)).await;
    client.error(18, "limited").await;
    for id in 9..=17 {
        client.cancel(id).await;
    }
    client.barrier(2).await;
    client.cancel(2).await;
    client
        .send(
            19,
            CALL_MS,
            Payload::Upload(upload(19, "replacement.txt", "text", 1, 0)),
        )
        .await;
    assert_eq!(
        client.next().await,
        frame(19, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
    );
    for id in [1, 3, 4, 5, 6, 7, 19] {
        client.cancel(id).await;
    }
    client.barrier(3).await;
    lock.rollback().await.expect("release cancelled batch");
    support::blocked(&env.harness.pool, 0).await;
    let mut lock = lock_pool.begin().await.expect("timeout lock");
    sqlx::query("LOCK TABLE croffle.chat_reads IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .expect("hold timeout read");

    client.send(20, 50, mark(chat.0, message.cursor)).await;
    client.error(20, "timeout").await;
    lock.rollback().await.expect("release timed-out query");
    support::blocked(&env.harness.pool, 0).await;
    let mut lock = lock_pool.begin().await.expect("cancel lock");
    sqlx::query("LOCK TABLE croffle.chat_reads IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .expect("hold cancelled read");
    client.send(21, CALL_MS, mark(chat.0, message.cursor)).await;
    support::blocked(&env.harness.pool, 1).await;
    client.cancel(21).await;
    client.barrier(4).await;
    lock.rollback()
        .await
        .expect("release first cancelled query");
    support::blocked(&env.harness.pool, 0).await;
    let mut lock = lock_pool.begin().await.expect("second cancel lock");
    sqlx::query("LOCK TABLE croffle.chat_reads IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .expect("hold second cancelled read");
    client.send(22, CALL_MS, mark(chat.0, message.cursor)).await;
    support::blocked(&env.harness.pool, 1).await;
    client
        .send(
            23,
            CALL_MS,
            Payload::Upload(upload(
                23,
                "disconnected.txt",
                "text",
                RPC_CHUNK_BYTES + 1,
                0,
            )),
        )
        .await;
    assert_eq!(
        client.next().await,
        frame(23, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
    );
    client
        .send(
            23,
            0,
            Payload::Chunk(v1::RpcChunk {
                offset: 0,
                data: vec![b'x'; RPC_CHUNK_BYTES],
            }),
        )
        .await;
    assert_eq!(
        client.next().await,
        frame(
            23,
            0,
            Payload::Credit(v1::RpcCredit {
                offset: u32::try_from(RPC_CHUNK_BYTES).expect("offset")
            })
        )
    );
    client.cancel(22).await;
    client.barrier(5).await;
    drop(client);
    lock.rollback().await.expect("release read lock");
    support::blocked(&env.harness.pool, 0).await;
    lock_pool.close().await;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.chat_reads")
        .fetch_one(&env.harness.pool)
        .await
        .expect("read marks");
    assert_eq!(
        count, 0,
        "cancelled, timed-out and disconnected writes must stay cancelled"
    );
    let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.rpc_uploads")
        .fetch_one(&env.harness.pool)
        .await
        .expect("partial upload receipts");
    assert_eq!(receipts, 0, "partial uploads never become durable");
    let mut reconnected = Client::connect(&device).await;
    let bytes = vec![b'x'; RPC_CHUNK_BYTES + 1];
    reconnected
        .upload(
            1,
            upload(23, "disconnected.txt", "text", bytes.len(), 0),
            &bytes,
        )
        .await;
    reconnected
        .send(2, CALL_MS, mark(chat.0, message.cursor))
        .await;
    assert_eq!(
        reconnected.next().await,
        frame(2, 0, Payload::Ok(v1::RpcOk {}))
    );
    reconnected
        .send(
            3,
            500,
            Payload::Upload(upload(24, "timed-out.txt", "text", 1, 0)),
        )
        .await;
    assert_eq!(
        reconnected.next().await,
        frame(3, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
    );
    reconnected.error(3, "timeout").await;
    reconnected
        .upload(4, upload(24, "timed-out.txt", "text", 1, 0), b"y")
        .await;
    reconnected.close().await;
    env.finish().await;
}

/// Wait for a durable commit without consuming the upload's final RPC response.
async fn receipt(pool: &PgPool, device: i64, token: &[u8]) -> String {
    tokio::time::timeout(WAIT, async {
        loop {
            let id: Option<String> = sqlx::query_scalar(
                "SELECT upload_id FROM croffle.rpc_uploads WHERE device_id = $1 AND token = $2",
            )
            .bind(device)
            .bind(token)
            .fetch_optional(pool)
            .await
            .expect("durable upload receipt");
            if let Some(id) = id {
                return id;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("upload committed in time")
}

#[tokio::test]
async fn rpc_chunked_upload_survives_lost_reply_and_attach_lists_and_downloads_exact_original() {
    let _uploads = UPLOAD_TESTS.lock().await;
    let env = Env::start().await;
    let device = Device::owner(&env.harness).await;
    let other = Device::owner(&env.harness).await;
    let primary = env.chat(&device, "Attachments").await;
    // Channel-only sessions must be nonprimary with no group members; keep
    // the bot's primary session intact while testing visibility below.
    let session = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title) \
         VALUES ($1, false, 'File visibility') RETURNING id",
    )
    .bind(primary.1)
    .fetch_one(&env.harness.pool)
    .await
    .expect("nonprimary attachment chat");
    let chat = (session, primary.1);
    let mut original = vec![b' '; RPC_CHUNK_BYTES + 37];
    original[..9].copy_from_slice(b"%PDF-1.7\n");
    original[RPC_CHUNK_BYTES - 2..RPC_CHUNK_BYTES + 3].copy_from_slice(&[0, 1, 2, 0xfe, 0xff]);
    let extracted = "Extracted UTF-8: 한글\n";
    let meta = upload(40, "report.pdf", "pdf", original.len(), extracted.len());
    let mut combined = original.clone();
    combined.extend_from_slice(extracted.as_bytes());
    let mut first = Client::connect(&device).await;
    first.send(1, CALL_MS, Payload::Upload(meta.clone())).await;
    first.chunks(1, &combined).await;
    let id = receipt(&env.harness.pool, device.number, &meta.token).await;
    drop(first); // The server committed; the caller never received Uploaded.
    let mut retry = Client::connect(&device).await;
    assert_eq!(retry.upload(1, meta.clone(), &combined).await, id);
    assert_eq!(retry.upload(2, meta.clone(), &combined).await, id);
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.chat_files WHERE upload_id = $1")
            .bind(&id)
            .fetch_one(&env.harness.pool)
            .await
            .expect("one staged file");
    assert_eq!(count, 1);
    let mut concurrent = Client::connect(&device).await;
    let parallel_meta = upload(41, "concurrent.pdf", "pdf", original.len(), extracted.len());
    let (left, right) = tokio::join!(
        retry.upload(3, parallel_meta.clone(), &combined),
        concurrent.upload(1, parallel_meta, &combined)
    );
    assert_eq!(
        left, right,
        "concurrent first attempts share one durable result"
    );
    let parallel_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.chat_files WHERE upload_id = $1")
            .bind(left)
            .fetch_one(&env.harness.pool)
            .await
            .expect("deduplicated concurrent upload");
    assert_eq!(parallel_rows, 1);
    concurrent.close().await;
    let mut changed = combined.clone();
    *changed.last_mut().expect("text") = b'!';
    retry.send(4, CALL_MS, Payload::Upload(meta.clone())).await;
    retry.chunks(4, &changed).await;
    retry.error(4, "conflict").await;
    let mut renamed = meta.clone();
    renamed.name = "different.pdf".to_owned();
    retry.send(5, CALL_MS, Payload::Upload(renamed)).await;
    retry.chunks(5, &combined).await;
    retry.error(5, "conflict").await;

    let mut other_upload = Client::connect(&other).await;
    let other_id = other_upload.upload(1, meta.clone(), &combined).await;
    assert_ne!(
        other_id, id,
        "the same token on another device is independent"
    );
    other_upload.close().await;
    attach(
        &other,
        chat.0,
        "Not my upload",
        std::slice::from_ref(&id),
        Some("invalid"),
    )
    .await;
    let cursor = attach(
        &device,
        chat.0,
        "Read this report",
        std::slice::from_ref(&id),
        None,
    )
    .await
    .expect("attached user event");
    // A receipt survives moving the staged row to an event.
    assert_eq!(retry.upload(6, meta, &combined).await, id);
    let mut reader = Client::connect(&other).await;
    reader.send(1, CALL_MS, list(cursor)).await;
    assert_eq!(
        reader.next().await,
        frame(
            1,
            0,
            Payload::Files(v1::RpcFiles {
                files: vec![v1::RpcFile {
                    name: "report.pdf".to_owned(),
                    kind: "pdf".to_owned(),
                    size: u32::try_from(original.len()).expect("size"),
                    truncated: false
                }]
            })
        )
    );
    let mut downloaded = Vec::with_capacity(original.len());
    let mut request_id = 2;
    while downloaded.len() < original.len() {
        let offset = downloaded.len();
        reader
            .send(
                request_id,
                CALL_MS,
                download(cursor, 0, u32::try_from(offset).expect("offset")),
            )
            .await;
        let response = reader.next().await;
        assert_eq!((response.id, response.timeout_ms), (request_id, 0));
        match response.payload.expect("payload") {
            Payload::Data(data) => {
                assert_eq!(data.offset, u32::try_from(offset).expect("offset"));
                assert_eq!(data.size, u32::try_from(original.len()).expect("size"));
                assert_eq!(
                    data.data,
                    original[offset..original.len().min(offset + RPC_CHUNK_BYTES)]
                );
                downloaded.extend_from_slice(&data.data);
            }
            _ => panic!("unexpected download response"),
        }
        request_id += 1;
    }
    assert_eq!(
        downloaded, original,
        "no extracted text or base64 enters the download"
    );
    for (index, offset) in [(1, 0), (0, u32::try_from(original.len()).expect("size"))] {
        reader
            .send(request_id, CALL_MS, download(cursor, index, offset))
            .await;
        reader.error(request_id, "invalid").await;
        request_id += 1;
    }
    sqlx::query("UPDATE croffle.sessions SET channel_only = true WHERE id = $1")
        .bind(chat.0)
        .execute(&env.harness.pool)
        .await
        .expect("hide channel chat");
    for payload in [list(cursor), download(cursor, 0, 0), mark(chat.0, cursor)] {
        reader.send(request_id, CALL_MS, payload).await;
        reader.error(request_id, "invalid").await;
        request_id += 1;
    }
    retry.close().await;
    Auth::new(env.harness.pool.clone())
        .revoke(device.number)
        .await
        .expect("revoke uploader");
    let receipts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.rpc_uploads WHERE device_id = $1")
            .bind(device.number)
            .fetch_one(&env.harness.pool)
            .await
            .expect("revoked receipts");
    assert_eq!(receipts, 0);
    // Revocation removes retry credentials and staged files, not sent attachments.
    sqlx::query("UPDATE croffle.sessions SET channel_only = false WHERE id = $1")
        .bind(chat.0)
        .execute(&env.harness.pool)
        .await
        .expect("restore visible chat");
    reader
        .send(request_id, CALL_MS, download(cursor, 0, 0))
        .await;
    assert_eq!(
        reader.next().await,
        frame(
            request_id,
            0,
            Payload::Data(v1::RpcData {
                offset: 0,
                size: u32::try_from(original.len()).expect("size"),
                data: original[..RPC_CHUNK_BYTES].to_vec(),
            })
        )
    );
    reader.close().await;
    Auth::new(env.harness.pool.clone())
        .revoke(other.number)
        .await
        .expect("revoke staged uploader");
    let staged: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.chat_files WHERE upload_id = $1")
            .bind(other_id)
            .fetch_one(&env.harness.pool)
            .await
            .expect("revoked staged file");
    assert_eq!(staged, 0);
    env.finish().await;
}

#[tokio::test]
async fn rpc_upload_rejects_invalid_metadata_chunks_and_contents_without_spending_token() {
    let _uploads = UPLOAD_TESTS.lock().await;
    let env = Env::start().await;
    let device = Device::owner(&env.harness).await;
    let mut client = Client::connect(&device).await;
    let valid = upload(60, "note.txt", "text", 1, 0);
    let mut invalid = Vec::new();
    let mut meta = valid.clone();
    meta.token.pop();
    invalid.push(meta);
    let mut meta = valid.clone();
    meta.name.clear();
    invalid.push(meta);
    let mut meta = valid.clone();
    meta.kind = "unknown".to_owned();
    invalid.push(meta);
    let mut meta = valid.clone();
    meta.size = 0;
    invalid.push(meta);
    let mut meta = valid.clone();
    meta.text_size = 1;
    invalid.push(meta);
    let mut meta = valid.clone();
    meta.truncated = true;
    invalid.push(meta);
    let mut id = 1;
    for meta in invalid {
        client.send(id, CALL_MS, Payload::Upload(meta)).await;
        client.error(id, "invalid").await;
        id += 1;
    }
    for chunk in [
        v1::RpcChunk {
            offset: 1,
            data: vec![b'x'],
        },
        v1::RpcChunk {
            offset: 0,
            data: Vec::new(),
        },
        v1::RpcChunk {
            offset: 0,
            data: vec![b'x'; 2],
        },
        v1::RpcChunk {
            offset: 0,
            data: vec![0],
        },
        v1::RpcChunk {
            offset: 0,
            data: vec![0xff],
        },
    ] {
        client
            .send(id, CALL_MS, Payload::Upload(valid.clone()))
            .await;
        assert_eq!(
            client.next().await,
            frame(id, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
        );
        client.send(id, 0, Payload::Chunk(chunk)).await;
        client.error(id, "invalid").await;
        id += 1;
    }
    // Short nonfinal chunks and an invalid PDF signature fail before any receipt is made.
    for (meta, bytes) in [
        (
            upload(60, "large.txt", "text", RPC_CHUNK_BYTES + 1, 0),
            b"short".to_vec(),
        ),
        (upload(60, "bad.pdf", "pdf", 4, 1), b"oopsx".to_vec()),
        (
            upload(60, "bad-text.pdf", "pdf", 9, 1),
            b"%PDF-1.7\n\xff".to_vec(),
        ),
    ] {
        client.send(id, CALL_MS, Payload::Upload(meta)).await;
        assert_eq!(
            client.next().await,
            frame(id, 0, Payload::Credit(v1::RpcCredit { offset: 0 }))
        );
        client
            .send(
                id,
                0,
                Payload::Chunk(v1::RpcChunk {
                    offset: 0,
                    data: bytes,
                }),
            )
            .await;
        client.error(id, "invalid").await;
        id += 1;
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.rpc_uploads")
        .fetch_one(&env.harness.pool)
        .await
        .expect("receipt count");
    assert_eq!(count, 0);
    let stored = client.upload(id, valid, b"x").await;
    assert_eq!(
        receipt(&env.harness.pool, device.number, &[60; 16]).await,
        stored
    );
    client.close().await;
    env.finish().await;
}

#[tokio::test]
async fn rpc_routes_by_account_key_not_overlapping_device_chat_or_file_cursor_and_revokes_idle_members()
 {
    let _uploads = UPLOAD_TESTS.lock().await;
    let (harness, _home) = accounts::start().await;
    let alice = Device::owner(&harness).await;
    accounts::repeat_ids(&harness.db, &[("devices", alice.number)]).await;
    let bob = alice.invite("bob").await;
    assert_eq!(
        alice.number, bob.number,
        "fixture must exercise overlapping device IDs"
    );
    let a_chat = alice.bot("Private reports").await["session_id"]
        .as_i64()
        .expect("Alice chat");
    accounts::repeat_ids(&harness.db, &[("session_records", a_chat)]).await;
    let b_chat = bob.bot("Private recipes").await["session_id"]
        .as_i64()
        .expect("Bob chat");
    assert_eq!(a_chat, b_chat);
    let mut a = Client::connect(&alice).await;
    let original = b"Alice's private report";
    let id = a
        .upload(
            1,
            upload(80, "private.txt", "text", original.len(), 0),
            original,
        )
        .await;
    let cursor = attach(&alice, a_chat, "Alice's attached message", &[id], None)
        .await
        .expect("Alice message");
    // Normal writes share a sequence; imported workspaces can have the same
    // cursor. Seed Bob's real event explicitly without rewinding that sequence
    // while Alice's detached chat turn may still be writing events.
    let b_cursor: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.events \
         (cursor, actor_id, kind, bot_id, session_id, approval_id, text) \
         OVERRIDING SYSTEM VALUE \
         SELECT $1, $2, 'user', bot_id, id, 0, $4 FROM croffle.sessions WHERE id = $3 \
         RETURNING cursor",
    )
    .bind(cursor)
    .bind(bob.number)
    .bind(b_chat)
    .bind("Bob's unattached message")
    .fetch_one(&harness.pool.workspace(&bob.user))
    .await
    .expect("Bob message with Alice's cursor in a separate workspace");
    assert_eq!(
        cursor, b_cursor,
        "cursor alone does not identify a workspace"
    );
    // Even an HTTP bearer for Alice must not override Bob's protobuf authentication.
    let bearer = format!("Bearer {}", alice.key);
    let ws = handshake(
        bob.addr,
        "/rpc",
        &[
            ("sec-websocket-protocol", PROTOCOL),
            ("authorization", &bearer),
        ],
    )
    .await
    .expect("upgrade");
    let mut b = Client(ws);
    b.send(0, 0, auth(&bob.key)).await;
    assert_eq!(
        b.next().await,
        frame(
            0,
            0,
            Payload::Ready(v1::RpcReady {
                device_id: bob.number
            })
        )
    );
    b.send(1, CALL_MS, list(cursor)).await;
    b.error(1, "invalid").await;
    b.send(2, CALL_MS, download(cursor, 0, 0)).await;
    b.error(2, "invalid").await;
    a.send(2, CALL_MS, download(cursor, 0, 0)).await;
    assert_eq!(
        a.next().await,
        frame(
            2,
            0,
            Payload::Data(v1::RpcData {
                offset: 0,
                size: u32::try_from(original.len()).expect("size"),
                data: original.to_vec()
            })
        )
    );
    b.send(
        3,
        CALL_MS,
        Payload::Subscribe(v1::RpcSubscribe {
            after: 0,
            recent: false,
            rooms: false,
        }),
    )
    .await;
    let (replay, _) = b.subscribed(3).await;
    assert!(
        replay
            .iter()
            .any(|event| event.text == "Bob's unattached message")
    );
    assert!(
        replay
            .iter()
            .all(|event| !event.text.contains("Alice") && event.text != "Private reports")
    );
    b.cancel(3).await;
    b.barrier(1).await;
    b.send(4, CALL_MS, mark(b_chat, b_cursor)).await;
    assert_eq!(b.next().await, frame(4, 0, Payload::Ok(v1::RpcOk {})));
    let owner_marks: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.chat_reads")
        .fetch_one(&harness.pool)
        .await
        .expect("owner marks");
    assert_eq!(
        owner_marks, 0,
        "Bob's overlapping chat ID must not mark Alice's chat"
    );

    // Domain calls must resolve these same colliding identifiers in the
    // protobuf-authenticated workspace, never the upgrade bearer workspace.
    for (client, id, session, text, other_text) in [
        (
            &mut a,
            3,
            a_chat,
            "Alice's attached message",
            "Bob's unattached message",
        ),
        (
            &mut b,
            5,
            b_chat,
            "Bob's unattached message",
            "Alice's attached message",
        ),
    ] {
        let history = client
            .invoke(
                id,
                v1::RpcMethod::ChatHistory,
                Some(&json!({
                    "session_id":session, "after":0,
                })),
            )
            .await;
        assert_eq!(history.status, 200);
        let history = value(&history);
        let events = history["events"].as_array().expect("history events");
        assert!(events.iter().any(|event| event["text"] == text));
        assert!(events.iter().all(|event| event["text"] != other_text));
    }

    let suspend = |suspended| json!({"op":"suspend", "user":bob.user, "suspended":suspended});
    alice.post(ACCOUNTS, &suspend(true)).await;
    b.terminal("forbidden").await; // No request after suspension.
    let mut denied = Client::open(bob.addr).await;
    denied.send(0, 0, auth(&bob.key)).await;
    denied.terminal("forbidden").await;
    a.barrier(2).await;
    alice.post(ACCOUNTS, &suspend(false)).await;
    let idle = Client::connect(&bob).await;
    let link = bob.post(ACCOUNTS, &json!({"op":"pair"})).await;
    let second = bob.join(&link).await;
    second
        .post(&format!("/api/devices/{}/revoke", bob.number), &json!({}))
        .await;
    idle.terminal("unauthorized").await;
    a.barrier(3).await;
    a.close().await;
    accounts::finish(harness).await;
}
