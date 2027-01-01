//! Test-only adapters to the real, authenticated binary app RPC transport.
//! Old route spellings below are fixture keys, never requests to a hidden router.

use std::net::SocketAddr;

use croffle_proto::v1::rpc_frame::Payload;
use croffle_proto::v1::{self, RpcFrame, RpcInvoke, RpcMethod, RpcReply};
use croffle_proto::{RPC_CHUNK_BYTES, decode_rpc, decode_value, encode_value};
use futures_util::{SinkExt, StreamExt};
use prost::Message as _;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderName, HeaderValue};
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use super::{RESPONSE_TIMEOUT, RawResponse};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;
const CALL_MS: u32 = 180_000;

/// An authenticated test session. Reuse it when connection contact metadata or
/// the timing of authentication is part of the behavior under test.
pub struct Client {
    socket: Ws,
    upgrade: Vec<(String, String)>,
    next_id: u32,
    /// The subscription of [`Client::with_rooms`], and what it brought.
    subscription: Option<u32>,
    events: Vec<v1::Event>,
    signals: Vec<String>,
}

impl Client {
    pub async fn open(addr: SocketAddr, key: &str, headers: &[&str]) -> Result<Self, RawResponse> {
        // A handshake future is large; do not embed it in every nested test
        // callback that happens to authenticate a domain call.
        Box::pin(Self::connect(addr, key, headers)).await
    }

    async fn connect(addr: SocketAddr, key: &str, headers: &[&str]) -> Result<Self, RawResponse> {
        let mut request = format!("ws://{addr}/rpc")
            .into_client_request()
            .expect("RPC handshake request");
        request.headers_mut().insert(
            "sec-websocket-protocol",
            HeaderValue::from_static("croffle.rpc.v1"),
        );
        request
            .headers_mut()
            .insert("host", HeaderValue::from_static("localhost"));
        // These are actual handshake headers, not forwarded domain headers.
        // Preserve duplicates so ingress and OAuth can reject them themselves.
        for header in headers {
            let (name, value) = header.split_once(':').expect("fixture header");
            if name.eq_ignore_ascii_case("authorization")
                || name.eq_ignore_ascii_case("content-type")
                || name.eq_ignore_ascii_case("content-length")
                || name.eq_ignore_ascii_case("if-none-match")
            {
                continue;
            }
            let name = HeaderName::from_bytes(name.trim().as_bytes()).expect("header name");
            let value = HeaderValue::from_str(value.trim()).expect("header value");
            if name == "host" {
                request.headers_mut().insert(name, value);
            } else {
                request.headers_mut().append(name, value);
            }
        }
        let (socket, response) =
            match tokio::time::timeout(RESPONSE_TIMEOUT, connect_async(request))
                .await
                .expect("RPC handshake in time")
            {
                Ok(result) => result,
                Err(Error::Http(response)) => {
                    let bytes = response.body().clone().unwrap_or_default();
                    return Err(RawResponse {
                        status: response.status().as_u16(),
                        headers: response
                            .headers()
                            .iter()
                            .map(|(name, value)| {
                                (
                                    name.to_string(),
                                    value.to_str().expect("HTTP header UTF-8").to_owned(),
                                )
                            })
                            .collect(),
                        body: String::from_utf8(bytes.clone()).expect("HTTP error UTF-8"),
                        bytes,
                        rpc: false,
                        browser: false,
                        upgrade_headers: Vec::new(),
                    });
                }
                Err(error) => panic!("RPC handshake failed: {error}"),
            };
        assert_eq!(
            response.headers()["sec-websocket-protocol"],
            "croffle.rpc.v1"
        );
        let upgrade = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.to_string(),
                    value.to_str().expect("upgrade header UTF-8").to_owned(),
                )
            })
            .collect();
        let mut client = Self {
            socket,
            upgrade,
            next_id: 1,
            subscription: None,
            events: Vec::new(),
            signals: Vec::new(),
        };
        client
            .send(
                0,
                0,
                Payload::Authenticate(v1::Authenticate {
                    key: key.to_owned(),
                    cursor: 0,
                }),
            )
            .await;
        let ready = client.next().await;
        assert_eq!(ready.id, 0);
        match ready.payload.expect("RPC ready payload") {
            Payload::Ready(_) => Ok(client),
            Payload::Error(error) => Err(client.fault(&error.code)),
            other => panic!("unexpected authentication reply: {other:?}"),
        }
    }

    async fn send(&mut self, id: u32, timeout_ms: u32, payload: Payload) {
        // Serialize even invalid typed fixtures: rejection must come from the
        // product's wire decoder, never a locally fabricated status.
        let bytes = RpcFrame {
            id,
            timeout_ms,
            payload: Some(payload),
        }
        .encode_to_vec();
        self.socket
            .send(Message::Binary(bytes.into()))
            .await
            .expect("send RPC request");
    }

    async fn next(&mut self) -> RpcFrame {
        loop {
            let message = tokio::time::timeout(RESPONSE_TIMEOUT, self.socket.next())
                .await
                .expect("RPC response in time")
                .expect("RPC socket open")
                .expect("valid WebSocket response");
            match message {
                Message::Binary(bytes) => {
                    let frame = decode_rpc(&bytes).expect("canonical RPC response");
                    if frame.id == 0
                        && let Some(Payload::Ping(ping)) = frame.payload.as_ref()
                    {
                        self.send(0, 0, Payload::Ping(*ping)).await;
                        continue;
                    }
                    if Some(frame.id) == self.subscription {
                        match frame.payload.expect("subscription payload") {
                            Payload::Event(event) => self.events.push(event),
                            Payload::RoomSignal(signal) => self.signals.push(signal.json),
                            Payload::Changed(_) => {}
                            other => panic!("unexpected subscription message: {other:?}"),
                        }
                        continue;
                    }
                    return frame;
                }
                Message::Ping(bytes) => self.socket.send(Message::Pong(bytes)).await.expect("pong"),
                Message::Pong(_) => {}
                other => panic!("unexpected RPC WebSocket message: {other:?}"),
            }
        }
    }

    fn fault(&self, code: &str) -> RawResponse {
        let status = match code {
            "invalid" => 400,
            "unauthorized" => 401,
            "forbidden" => 403,
            "conflict" => 409,
            "payload_too_large" => 413,
            "limited" | "runaway" => 429,
            "unavailable" | "timeout" => 503,
            other => panic!("unknown public RPC error: {other}"),
        };
        let body = serde_json::json!({"error":code}).to_string();
        RawResponse {
            status,
            bytes: body.as_bytes().to_vec(),
            body,
            headers: Vec::new(),
            rpc: true,
            browser: false,
            upgrade_headers: self.upgrade.clone(),
        }
    }

    pub async fn finish(mut self) {
        let _ = self.socket.close(None).await;
    }
}

/// A page: calls beside a live subscription on one connection.
impl Client {
    /// Subscribes from the newest events on, with friend and group chats, as
    /// the app does before it reads anything.
    pub async fn with_rooms(mut self) -> Self {
        let id = self.next_id;
        self.next_id += 1;
        let subscribe = v1::RpcSubscribe {
            recent: true,
            rooms: true,
            ..Default::default()
        };
        self.send(id, CALL_MS, Payload::Subscribe(subscribe)).await;
        loop {
            match self.next().await.payload.expect("replay") {
                Payload::Event(_) => {}
                Payload::Subscribed(subscribed) => {
                    assert!(subscribed.ready.expect("ready").rooms);
                    self.subscription = Some(id);
                    return self;
                }
                other => panic!("unexpected replay message: {other:?}"),
            }
        }
    }

    /// One call under its fixture path; without a body for `null`.
    pub async fn request(
        &mut self,
        verb: &str,
        path: &str,
        body: &serde_json::Value,
    ) -> RawResponse {
        let meta = method(verb, path).expect("fixture path");
        self.asked(meta, body).await
    }

    /// As [`Client::request`] with the validator `etag`.
    pub async fn unless(
        &mut self,
        path: &str,
        body: &serde_json::Value,
        etag: &str,
    ) -> RawResponse {
        let mut meta = method("GET", path).expect("fixture path");
        etag.clone_into(&mut meta.etag);
        self.asked(meta, body).await
    }

    async fn asked(&mut self, meta: RpcInvoke, body: &serde_json::Value) -> RawResponse {
        let input = if body.is_null() {
            Vec::new()
        } else {
            encode_value(body.to_string().as_bytes()).expect("body")
        };
        self.invoke(meta, &input).await
    }

    /// Reports that chat `chat` was read up to `cursor`; the code of a refusal.
    pub async fn read(&mut self, chat: i64, cursor: i64) -> Result<(), String> {
        let id = self.next_id;
        self.next_id += 1;
        let mark = v1::RpcMarkRead {
            chat,
            cursor,
            ..Default::default()
        };
        self.send(id, CALL_MS, Payload::MarkRead(mark)).await;
        match self.next().await.payload.expect("read reply") {
            Payload::Ok(_) => Ok(()),
            Payload::Error(error) => Err(error.code),
            other => panic!("unexpected read reply: {other:?}"),
        }
    }

    /// The room signals so far and for `wait` from now on.
    pub async fn heard(&mut self, wait: std::time::Duration) -> Vec<serde_json::Value> {
        self.listen(wait).await;
        let heard = std::mem::take(&mut self.signals);
        heard
            .iter()
            .map(|json| serde_json::from_str(json).expect("signal"))
            .collect()
    }

    /// The events so far and for `wait` from now on.
    pub async fn news(&mut self, wait: std::time::Duration) -> Vec<v1::Event> {
        self.listen(wait).await;
        std::mem::take(&mut self.events)
    }

    async fn listen(&mut self, wait: std::time::Duration) {
        if let Ok(frame) = tokio::time::timeout(wait, self.next()).await {
            panic!("nothing was asked: {frame:?}");
        }
    }
}

/// One real typed RPC call. Errors are actual protocol faults, not fake HTTP replies.
pub async fn call(addr: SocketAddr, key: &str, payload: Payload) -> Result<Payload, RawResponse> {
    let mut client = Client::open(addr, key, &[]).await?;
    client.send(1, CALL_MS, payload).await;
    let frame = client.next().await;
    let result = match frame.payload.expect("call payload") {
        Payload::Error(error) => Err(client.fault(&error.code)),
        payload => {
            assert_eq!(frame.id, 1);
            Ok(payload)
        }
    };
    client.finish().await;
    result
}

/// Sends an entire P1 upload with server-issued credit at every chunk boundary.
pub async fn upload(
    addr: SocketAddr,
    key: &str,
    meta: v1::RpcUpload,
    data: &[u8],
) -> Result<v1::RpcUploaded, RawResponse> {
    let mut client = Client::open(addr, key, &[]).await?;
    client.send(1, CALL_MS, Payload::Upload(meta)).await;
    let mut offset = 0;
    let result = loop {
        let frame = client.next().await;
        match frame.payload.expect("upload payload") {
            Payload::Credit(credit) => {
                assert_eq!(frame.id, 1);
                assert_eq!(credit.offset as usize, offset);
                let end = data.len().min(offset + RPC_CHUNK_BYTES);
                assert!(end > offset, "accepted upload needs fixture data");
                client
                    .send(
                        1,
                        0,
                        Payload::Chunk(v1::RpcChunk {
                            offset: credit.offset,
                            data: data[offset..end].to_vec(),
                        }),
                    )
                    .await;
                offset = end;
            }
            Payload::Uploaded(uploaded) => {
                assert_eq!(frame.id, 1);
                break Ok(uploaded);
            }
            Payload::Error(error) => break Err(client.fault(&error.code)),
            other => panic!("unexpected upload response: {other:?}"),
        }
    };
    client.finish().await;
    result
}

/// Invokes a typed domain method with protobuf RpcValue bytes, or raw image bytes.
pub async fn invoke(addr: SocketAddr, key: &str, meta: RpcInvoke, input: &[u8]) -> RawResponse {
    invoke_with_headers(addr, key, meta, input, &[]).await
}

/// Like [`invoke`], with actual HTTP upgrade headers. Upgrade cookies are separate
/// from native-only reply cookies: use `RawResponse::upgrade_header` for those.
pub async fn invoke_with_headers(
    addr: SocketAddr,
    key: &str,
    meta: RpcInvoke,
    input: &[u8],
    headers: &[&str],
) -> RawResponse {
    let mut client = match Client::open(addr, key, headers).await {
        Ok(client) => client,
        Err(response) => return response,
    };
    let response = client.invoke(meta, input).await;
    client.finish().await;
    response
}

impl Client {
    /// Invokes on this session without authenticating or recording contact again.
    pub async fn invoke(&mut self, meta: RpcInvoke, input: &[u8]) -> RawResponse {
        Box::pin(self.invoke_inner(meta, input)).await
    }

    async fn invoke_inner(&mut self, mut meta: RpcInvoke, input: &[u8]) -> RawResponse {
        let id = self.next_id;
        self.next_id = id.checked_add(1).expect("test RPC IDs exhausted");
        let client = self;
        meta.size = u32::try_from(input.len()).expect("bounded RPC input");
        meta.data = if input.len() <= RPC_CHUNK_BYTES {
            input.to_vec()
        } else {
            Vec::new()
        };
        client.send(id, CALL_MS, Payload::Invoke(meta)).await;
        let mut sent = 0;
        let mut metadata: Option<RpcReply> = None;
        let mut bytes = Vec::new();
        loop {
            let frame = client.next().await;
            match frame.payload.expect("invoke payload") {
                Payload::Credit(credit) => {
                    assert_eq!(frame.id, id);
                    assert_eq!(credit.offset as usize, sent);
                    let end = input.len().min(sent + RPC_CHUNK_BYTES);
                    assert!(end > sent, "credit past end of input");
                    client
                        .send(
                            id,
                            0,
                            Payload::Chunk(v1::RpcChunk {
                                offset: credit.offset,
                                data: input[sent..end].to_vec(),
                            }),
                        )
                        .await;
                    sent = end;
                }
                Payload::Error(error) => break client.fault(&error.code),
                Payload::Reply(mut reply) => {
                    assert_eq!(frame.id, id);
                    assert_eq!(reply.offset as usize, bytes.len());
                    assert!((100..=599).contains(&reply.status));
                    assert!(reply.size <= 128 * 1024 * 1024);
                    let remaining = (reply.size as usize)
                        .checked_sub(bytes.len())
                        .expect("reply offset within total");
                    assert_eq!(reply.data.len(), RPC_CHUNK_BYTES.min(remaining));
                    let chunk = std::mem::take(&mut reply.data);
                    reply.offset = 0;
                    if let Some(previous) = &metadata {
                        assert_eq!(&reply, previous);
                    } else {
                        bytes.reserve_exact(reply.size as usize);
                        metadata = Some(reply.clone());
                    }
                    bytes.extend_from_slice(&chunk);
                    if bytes.len() == reply.size as usize {
                        let body = if !reply.mime.is_empty() || bytes.is_empty() {
                            String::new()
                        } else {
                            String::from_utf8(decode_value(&bytes).expect("RPC reply value"))
                                .expect("domain JSON UTF-8")
                        };
                        let mut headers = Vec::new();
                        if !reply.etag.is_empty() {
                            headers.push(("etag".to_owned(), reply.etag));
                        }
                        if !reply.mime.is_empty() {
                            headers.push(("content-type".to_owned(), reply.mime));
                        }
                        if !reply.cookie.is_empty() {
                            headers.push(("set-cookie".to_owned(), reply.cookie));
                        }
                        break RawResponse {
                            status: u16::try_from(reply.status).expect("status"),
                            headers,
                            body,
                            bytes,
                            rpc: true,
                            browser: reply.browser,
                            upgrade_headers: client.upgrade.clone(),
                        };
                    }
                }
                other => panic!("unexpected invoke response: {other:?}"),
            }
        }
    }
}

fn header<'a>(headers: &'a [&str], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .filter_map(|header| header.split_once(':'))
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim())
}

/// Domain fixture dispatch only. Unknown paths, verbs and unsupported queries
/// remain real HTTP requests, allowing retirement and ingress tests to use them.
pub async fn fixture(
    addr: SocketAddr,
    verb: &str,
    target: &str,
    headers: &[&str],
    body: &str,
) -> Option<RawResponse> {
    // Tests can call this through several nested generic async callbacks.
    // Keep their future size independent of the binary transport machinery.
    Box::pin(fixture_inner(addr, verb, target, headers, body)).await
}

async fn fixture_inner(
    addr: SocketAddr,
    verb: &str,
    target: &str,
    headers: &[&str],
    body: &str,
) -> Option<RawResponse> {
    let (path, query) = target
        .split_once('?')
        .map_or((target, None), |(p, q)| (p, Some(q)));
    if verb == "POST" && path == "/api/chat/read" && query.is_none() {
        return Some(mark_fixture(addr, fixture_key(headers), body).await);
    }
    let mut meta = method(verb, path)?;
    let method = RpcMethod::try_from(meta.method).expect("fixture method");
    let query_method = matches!(
        method,
        RpcMethod::BotWaitsList
            | RpcMethod::BotWaitReply
            | RpcMethod::UsageGet
            | RpcMethod::JobsList
    );
    if query.is_some() && !query_method {
        return None;
    }
    meta.etag = header(headers, "if-none-match")
        .unwrap_or_default()
        .to_owned();
    meta.port = header(headers, "x-croffle-mcp-port")
        .and_then(|v| v.parse().ok())
        .unwrap_or_default();
    if method == RpcMethod::McpOauthNativeComplete {
        meta.cookie = header(headers, "cookie").unwrap_or_default().to_owned();
    }
    meta.scopes = header(headers, "x-croffle-scopes")
        .and_then(|v| v.parse().ok())
        .unwrap_or_default();
    let key = fixture_key(headers);
    let input = if query_method {
        let mut record = serde_json::Map::new();
        let mut duplicate = false;
        if let Some(query) = query {
            for (name, value) in url::form_urlencoded::parse(query.as_bytes()) {
                duplicate |= record
                    .insert(name.into_owned(), value.into_owned().into())
                    .is_some();
            }
        }
        if duplicate {
            vec![0xff]
        } else {
            encode_value(serde_json::Value::Object(record).to_string().as_bytes())
                .expect("query value")
        }
    } else if body.is_empty() {
        Vec::new()
    } else {
        // A malformed JSON fixture cannot be encoded as a valid RpcValue. Send
        // malformed value bytes instead, so authentication and server decoding
        // (not a locally invented response) decide the actual fault.
        encode_value(body.as_bytes()).unwrap_or_else(|_| vec![0xff])
    };
    Some(invoke_with_headers(addr, key, meta, &input, headers).await)
}

/// Missing/ambiguous legacy credentials mean an unknown, syntactically valid
/// device key in a domain fixture. Explicit wire-auth tests use `call` directly.
fn fixture_key<'a>(headers: &'a [&str]) -> &'a str {
    let mut credentials = headers
        .iter()
        .filter_map(|header| header.split_once(':'))
        .filter(|(name, _)| name.eq_ignore_ascii_case("authorization"));
    let key = credentials
        .next()
        .and_then(|(_, value)| value.trim().strip_prefix("Bearer "));
    if credentials.next().is_some() {
        return "0000000000000000000000000000000000000000000000000000000000000000";
    }
    key.filter(|key| !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .unwrap_or("0000000000000000000000000000000000000000000000000000000000000000")
}

async fn mark_fixture(addr: SocketAddr, key: &str, body: &str) -> RawResponse {
    #[derive(serde::Deserialize, Default)]
    #[serde(default, deny_unknown_fields)]
    struct Mark {
        chat: i64,
        cursor: i64,
        room: String,
        count: i64,
    }
    let mark = serde_json::from_str::<Mark>(body).unwrap_or_default();
    match call(
        addr,
        key,
        Payload::MarkRead(v1::RpcMarkRead {
            chat: mark.chat,
            cursor: mark.cursor,
            room: mark.room,
            count: mark.count,
        }),
    )
    .await
    {
        Ok(Payload::Ok(_)) => {
            let body = r#"{"ok":true}"#.to_owned();
            RawResponse {
                status: 200,
                bytes: body.as_bytes().to_vec(),
                body,
                headers: Vec::new(),
                rpc: true,
                browser: false,
                upgrade_headers: Vec::new(),
            }
        }
        Ok(other) => panic!("unexpected read-mark reply: {other:?}"),
        Err(response) => response,
    }
}

fn method(verb: &str, path: &str) -> Option<RpcInvoke> {
    use RpcMethod::*;
    let value = match (verb, path) {
        ("GET", "/api/accounts") => AccountsGet,
        ("GET", "/api/links") => LinksList,
        ("POST", "/api/accounts") => AccountsChange,
        ("GET", "/api/social") => SocialGet,
        ("POST", "/api/social") => SocialChange,
        ("GET", "/api/federation") => FederationGet,
        ("POST", "/api/federation") => FederationChange,
        ("GET", "/api/bots") => BotsList,
        ("POST", "/api/bots") => BotCreate,
        ("POST", "/api/bots/import") => BotImport,
        ("POST", "/api/bots/delete") => BotDelete,
        ("POST", "/api/bots/profile") => BotProfile,
        ("GET", "/api/people") => PeopleGet,
        ("POST", "/api/people") => PeopleChange,
        ("GET", "/api/people/pending") => PeoplePending,
        ("GET", "/api/nodes") => NodesList,
        ("POST", "/api/nodes/pair") => NodeInvite,
        ("GET", "/api/nodes/linked") => LinkedNodeGet,
        ("POST", "/api/nodes/linked") => LinkedNodeInvite,
        ("GET", "/api/devices") => DevicesList,
        ("POST", "/api/chat/history") => ChatHistory,
        ("POST", "/api/chat/react") => ChatReact,
        ("POST", "/api/chat/context") => ChatContext,
        ("POST", "/api/chat/compact") => ChatCompact,
        ("POST", "/api/chat/context/settings") => ChatContextSettings,
        ("POST", "/api/chat/search") => ChatSearch,
        ("POST", "/api/chat/quotes") => ChatQuotes,
        ("POST", "/api/chat/rewind") => ChatRewind,
        ("POST", "/api/chat/rewind/undo") => ChatRewindUndo,
        ("POST", "/api/chat/fork") => ChatFork,
        ("GET", "/api/chat/hidden") => HiddenChatsGet,
        ("POST", "/api/chat/hidden") => HiddenChatsChange,
        ("GET", "/api/chat/tree") => ChatTreeGet,
        ("POST", "/api/chat/tree") => ChatTreeChange,
        ("GET", "/api/telemetry") => TelemetryGet,
        ("POST", "/api/telemetry") => TelemetrySet,
        ("POST", "/api/telemetry/report") => TelemetryReport,
        ("GET", "/api/inbox") => InboxGet,
        ("POST", "/api/inbox") => InboxChange,
        ("GET", "/api/inbox/alerts") => AlertPolicyGet,
        ("POST", "/api/inbox/alerts") => AlertPolicySet,
        ("GET", "/api/notifications") => NotificationsGet,
        ("POST", "/api/notifications") => NotificationsSet,
        ("GET", "/api/notifications/web") => WebNotificationsGet,
        ("POST", "/api/notifications/web") => WebNotificationsSet,
        ("GET", "/api/notifications/binding") => NotificationBinding,
        ("POST", "/api/notifications/preview") => NotificationPreview,
        ("POST", "/api/notifications/test") => NotificationTest,
        ("GET", "/api/ai") => AiGet,
        ("POST", "/api/ai/accounts") => AiAccountCreate,
        ("POST", "/api/ai/rename") => AiAccountRename,
        ("POST", "/api/ai/settings") => AiSettingsSet,
        ("GET", "/api/ai/helper") => AiHelperGet,
        ("POST", "/api/ai/helper") => AiHelperSet,
        ("GET", "/api/ai/images") => AiImagesGet,
        ("POST", "/api/ai/images") => AiImagesSet,
        ("GET", "/api/ai/approvals") => AiApprovalsGet,
        ("POST", "/api/ai/approvals") => AiApprovalsSet,
        ("GET", "/api/ai/learning") => AiLearningGet,
        ("POST", "/api/ai/learning") => AiLearningSet,
        ("GET", "/api/ai/dreams") => AiDreamsGet,
        ("POST", "/api/ai/dreams") => AiDreamsChange,
        ("GET", "/api/ai/permissions") => AiPermissionsGet,
        ("POST", "/api/ai/permissions") => AiPermissionsSet,
        ("GET", "/api/ai/asking") => AiAskingGet,
        ("POST", "/api/ai/asking") => AiAskingSet,
        ("POST", "/api/ai/remove") => AiAccountRemove,
        ("POST", "/api/ai/models") => AiModels,
        ("POST", "/api/ai/login") => AiLogin,
        ("POST", "/api/ai/cancel") => TurnCancel,
        ("GET", "/api/jobs") => JobsList,
        ("GET", "/api/usage") => UsageGet,
        ("GET", "/api/schedules") => SchedulesGet,
        ("POST", "/api/schedules") => SchedulesChange,
        ("POST", "/api/skills") => Skills,
        ("POST", "/api/manage") => Manage,
        ("POST", "/api/documents") => Documents,
        ("GET", "/api/mcp") => McpGet,
        ("POST", "/api/mcp") => McpChange,
        ("GET", "/api/mcp/oauth") => McpOauthGet,
        ("POST", "/api/mcp/oauth") => McpOauthChange,
        ("POST", "/api/mcp/oauth/callback") => McpOauthNativeComplete,
        ("GET", "/api/integrations") => IntegrationsGet,
        ("POST", "/api/integrations") => IntegrationsChange,
        ("GET", "/api/vault") => VaultGet,
        ("POST", "/api/vault") => VaultChange,
        ("GET", "/api/vault/requests") => VaultRequestsGet,
        ("POST", "/api/vault/requests") => VaultRequestsChange,
        ("GET", "/api/asking") => QuestionsGet,
        ("POST", "/api/asking") => QuestionAnswer,
        ("GET", "/api/channels") => ChannelsGet,
        ("POST", "/api/channels") => ChannelsChange,
        ("POST", "/api/connect") => ConnectedApps,
        ("POST", "/api/connect/consent") => ConnectedAppConsent,
        ("GET", "/api/bot-waits") => BotWaitsList,
        ("GET", "/api/chat/auto-organize") => AutoOrganizeGet,
        ("POST", "/api/chat/auto-organize") => AutoOrganizeSet,
        ("POST", "/api/chat/archived") => ChatArchived,
        ("GET", "/api/notifications/security") => SecurityNotificationsGet,
        ("POST", "/api/notifications/security") => SecurityNotificationsSet,
        _ => {
            let parts: Vec<_> = path.split('/').collect();
            let (method, id) = match (verb, parts.as_slice()) {
                ("POST", ["", "api", "nodes", id, "scopes"]) => (NodeSetScopes, *id),
                ("POST", ["", "api", "nodes", id, "name"]) => (NodeSetName, *id),
                ("POST", ["", "api", "nodes", id, "bot-import"]) => (NodeBotImport, *id),
                ("GET", ["", "api", "mcp", "nodes", id]) => (NodeMcpCatalog, *id),
                ("POST", ["", "api", "devices", id, "revoke"]) => (DeviceRevoke, *id),
                ("GET", ["", "api", "jobs", id]) => (JobGet, *id),
                ("POST", ["", "api", "jobs", id, "stop"]) => (JobStop, *id),
                ("GET", ["", "api", "bot-waits", id, "reply"]) => (BotWaitReply, *id),
                ("GET", ["", "api", "chat", "images", cursor, index]) => {
                    return Some(RpcInvoke {
                        method: ImageDownload as i32,
                        target: cursor.parse().ok()?,
                        index: index.parse().ok()?,
                        ..Default::default()
                    });
                }
                _ => return None,
            };
            return Some(RpcInvoke {
                method: method as i32,
                target: id.parse().ok()?,
                ..Default::default()
            });
        }
    };
    Some(RpcInvoke {
        method: value as i32,
        ..Default::default()
    })
}
