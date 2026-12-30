//! Unit-test clients of the real authenticated, typed app RPC transport.

use std::net::SocketAddr;
use std::time::Duration;

use croffle_proto::v1::rpc_frame::Payload;
use croffle_proto::v1::{self, RpcFrame, RpcInvoke, RpcMethod, RpcReply};
use croffle_proto::{MAX_RPC_REPLY_BYTES, RPC_CHUNK_BYTES, decode_rpc, encode_rpc};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderName, HeaderValue};
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

const WAIT: Duration = Duration::from_secs(180);
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub(crate) struct Reply {
    pub(crate) status: u16,
    pub(crate) body: Value,
    /// Native-only per-flow Set-Cookie, not the browser upgrade binding.
    pub(crate) cookie: String,
}

impl Reply {
    fn fault(code: &str) -> Self {
        let status = match code {
            "invalid" => 400,
            "unauthorized" => 401,
            "forbidden" => 403,
            "conflict" => 409,
            "payload_too_large" => 413,
            "limited" | "runaway" => 429,
            "unavailable" | "timeout" => 503,
            other => panic!("unknown public RPC fault: {other}"),
        };
        Self {
            status,
            body: json!({"error": code}),
            cookie: String::new(),
        }
    }
}

async fn send(socket: &mut Socket, id: u32, timeout_ms: u32, payload: Payload) {
    let bytes = encode_rpc(&RpcFrame {
        id,
        timeout_ms,
        payload: Some(payload),
    })
    .expect("valid typed RPC request");
    socket
        .send(Message::Binary(bytes.into()))
        .await
        .expect("send RPC request");
}

async fn next(socket: &mut Socket) -> Result<RpcFrame, Reply> {
    loop {
        let message = tokio::time::timeout(WAIT, socket.next())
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
                    send(socket, 0, 0, Payload::Ping(*ping)).await;
                    continue;
                }
                return Ok(frame);
            }
            Message::Ping(bytes) => socket.send(Message::Pong(bytes)).await.expect("pong"),
            Message::Pong(_) => {}
            Message::Close(Some(close)) => return Err(Reply::fault(&close.reason)),
            other => panic!("unexpected RPC WebSocket message: {other:?}"),
        }
    }
}

pub(crate) async fn invoke(
    addr: SocketAddr,
    key: &str,
    method: RpcMethod,
    body: Option<&Value>,
) -> Reply {
    invoke_with(
        addr,
        key,
        RpcInvoke {
            method: method as i32,
            ..RpcInvoke::default()
        },
        body,
        &[],
    )
    .await
}

/// Headers are sent on the actual upgrade, so origin/admission failures are
/// produced by the application. Native callback metadata belongs in `meta`.
pub(crate) async fn invoke_with(
    addr: SocketAddr,
    key: &str,
    mut meta: RpcInvoke,
    body: Option<&Value>,
    headers: &[(&str, &str)],
) -> Reply {
    let mut request = format!("ws://{addr}/rpc")
        .into_client_request()
        .expect("RPC handshake");
    request.headers_mut().insert(
        "sec-websocket-protocol",
        HeaderValue::from_static(super::PROTOCOL),
    );
    for (name, value) in headers {
        let name = HeaderName::from_bytes(name.as_bytes()).expect("header name");
        let value = HeaderValue::from_str(value).expect("header value");
        if name == "host" {
            request.headers_mut().insert(name, value);
        } else {
            request.headers_mut().append(name, value);
        }
    }
    let (mut socket, response) = match tokio::time::timeout(WAIT, connect_async(request))
        .await
        .expect("RPC upgrade in time")
    {
        Ok(connection) => connection,
        Err(Error::Http(response)) => {
            return Reply {
                status: response.status().as_u16(),
                body: serde_json::from_slice(response.body().as_deref().unwrap_or_default())
                    .expect("JSON upgrade refusal"),
                cookie: String::new(),
            };
        }
        Err(error) => panic!("RPC handshake failed: {error}"),
    };
    assert_eq!(
        response.headers()["sec-websocket-protocol"],
        super::PROTOCOL
    );
    send(
        &mut socket,
        0,
        0,
        Payload::Authenticate(v1::Authenticate {
            key: key.to_owned(),
            cursor: 0,
        }),
    )
    .await;
    let result = async {
        let ready = next(&mut socket).await?;
        assert_eq!(ready.id, 0);
        match ready.payload.expect("authentication payload") {
            Payload::Ready(_) => {}
            Payload::Error(error) => return Err(Reply::fault(&error.code)),
            other => panic!("unexpected authentication reply: {other:?}"),
        }
        let mut input = body.map_or_else(Vec::new, |body| {
            croffle_proto::encode_value(&serde_json::to_vec(body).expect("JSON argument"))
                .expect("RPC argument")
        });
        meta.size = u32::try_from(input.len()).expect("bounded RPC argument");
        meta.data = if input.len() <= RPC_CHUNK_BYTES {
            std::mem::take(&mut input)
        } else {
            Vec::new()
        };
        send(&mut socket, 1, 180_000, Payload::Invoke(meta)).await;
        let mut sent = 0;
        let mut metadata: Option<RpcReply> = None;
        let mut bytes = Vec::new();
        loop {
            let frame = next(&mut socket).await?;
            assert_eq!(frame.id, 1);
            match frame.payload.expect("invoke payload") {
                Payload::Credit(credit) => {
                    assert_eq!(credit.offset as usize, sent);
                    let end = input.len().min(sent + RPC_CHUNK_BYTES);
                    assert!(end > sent, "credit within argument");
                    send(
                        &mut socket,
                        1,
                        0,
                        Payload::Chunk(v1::RpcChunk {
                            offset: credit.offset,
                            data: input[sent..end].to_vec(),
                        }),
                    )
                    .await;
                    sent = end;
                }
                Payload::Error(error) => return Err(Reply::fault(&error.code)),
                Payload::Reply(mut reply) => {
                    assert_eq!(reply.offset as usize, bytes.len());
                    assert!(reply.size as usize <= MAX_RPC_REPLY_BYTES);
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
                        let body = croffle_proto::decode_value(&bytes).expect("RPC reply value");
                        return Ok(Reply {
                            status: u16::try_from(reply.status).expect("domain status"),
                            body: serde_json::from_slice(&body).expect("JSON domain reply"),
                            cookie: reply.cookie,
                        });
                    }
                }
                other => panic!("unexpected invoke reply: {other:?}"),
            }
        }
    }
    .await;
    let _ = socket.close(None).await;
    result.unwrap_or_else(|reply| reply)
}
