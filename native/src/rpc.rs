//! Session-bound native app RPC. A call has one connection and one deadline;
//! sent mutations are never replayed and credentials never enter the URL.

use std::time::Duration;

use croffle_proto::v1::{self, rpc_frame::Payload};
use croffle_proto::{MAX_RPC_BYTES, RPC_CHUNK_BYTES, decode_rpc, encode_rpc};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::{
    Message, client::IntoClientRequest, protocol::WebSocketConfig,
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async_tls_with_config};
use zeroize::Zeroizing;

use crate::origin::EngineOrigin;
use crate::{INVALID, UNAVAILABLE};

const PROTOCOL: &str = "croffle.rpc.v1";
const MAX_INPUT: usize = 64 * 1024 * 1024;
const MAX_REPLY: usize = 128 * 1024 * 1024;
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub(crate) struct Client {
    origin: EngineOrigin,
    key: Zeroizing<String>,
}

pub(crate) struct Answer {
    pub status: u32,
    pub cookie: Zeroizing<String>,
    pub body: Zeroizing<Vec<u8>>,
}

impl Client {
    pub fn new(origin: &EngineOrigin, key: Zeroizing<String>) -> Self {
        Self {
            origin: origin.clone(),
            key,
        }
    }

    pub async fn invoke(
        &self,
        mut meta: v1::RpcInvoke,
        json: &[u8],
        max_bytes: usize,
        deadline: Duration,
    ) -> Result<Answer, &'static str> {
        let input = Zeroizing::new(if json.is_empty() {
            Vec::new()
        } else {
            croffle_proto::encode_value(json).map_err(|_| INVALID)?
        });
        if input.len() > MAX_INPUT || !(1..=180_000).contains(&deadline.as_millis()) {
            return Err(INVALID);
        }
        meta.size = u32::try_from(input.len()).map_err(|_| INVALID)?;
        meta.data = if input.len() <= RPC_CHUNK_BYTES {
            input.to_vec()
        } else {
            Vec::new()
        };
        timeout(
            deadline,
            self.exchange(meta, &input, max_bytes.min(MAX_REPLY), deadline),
        )
        .await
        .map_err(|_| UNAVAILABLE)?
    }

    async fn exchange(
        &self,
        meta: v1::RpcInvoke,
        input: &[u8],
        max_bytes: usize,
        deadline: Duration,
    ) -> Result<Answer, &'static str> {
        let mut url = self.origin.url().clone();
        #[cfg(target_os = "android")]
        if url.scheme() != "https" {
            return Err(UNAVAILABLE);
        }
        let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        url.set_scheme(scheme).map_err(|_| INVALID)?;
        url.set_path("/rpc");
        let mut request = url
            .as_str()
            .into_client_request()
            .map_err(|_| UNAVAILABLE)?;
        request.headers_mut().insert(
            "sec-websocket-protocol",
            PROTOCOL.parse().map_err(|_| UNAVAILABLE)?,
        );
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_RPC_BYTES))
            .max_frame_size(Some(MAX_RPC_BYTES));
        // Direct connection: no proxies, redirects, custom trust bypasses or
        // credentials in handshake headers. Desktop/iOS use system roots.
        #[cfg(not(target_os = "android"))]
        let connector = None;
        // Android has no initialized Java verifier; retain the public roots
        // and normal hostname verification used by its native HTTP client.
        #[cfg(target_os = "android")]
        let connector = {
            let roots =
                rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let config = rustls::ClientConfig::builder_with_provider(
                rustls::crypto::aws_lc_rs::default_provider().into(),
            )
            .with_safe_default_protocol_versions()
            .map_err(|_| UNAVAILABLE)?
            .with_root_certificates(roots)
            .with_no_client_auth();
            Some(tokio_tungstenite::Connector::Rustls(std::sync::Arc::new(
                config,
            )))
        };
        let (mut socket, response) =
            connect_async_tls_with_config(request, Some(config), false, connector)
                .await
                .map_err(|_| UNAVAILABLE)?;
        if response
            .headers()
            .get("sec-websocket-protocol")
            .and_then(|v| v.to_str().ok())
            != Some(PROTOCOL)
        {
            return Err(UNAVAILABLE);
        }
        send(
            &mut socket,
            0,
            0,
            Payload::Authenticate(v1::Authenticate {
                key: self.key.to_string(),
                cursor: 0,
            }),
        )
        .await?;
        let ready = receive(&mut socket).await?;
        if ready.id != 0 || ready.timeout_ms != 0 {
            return Err(UNAVAILABLE);
        }
        match ready.payload {
            Some(Payload::Ready(ready)) if ready.device_id > 0 => {}
            Some(Payload::Error(error)) => return Err(public_error(&error.code)),
            _ => return Err(UNAVAILABLE),
        }
        send(
            &mut socket,
            1,
            u32::try_from(deadline.as_millis()).map_err(|_| INVALID)?,
            Payload::Invoke(meta),
        )
        .await?;
        let mut sent = if input.len() <= RPC_CHUNK_BYTES {
            input.len()
        } else {
            0
        };
        let mut body = Zeroizing::new(Vec::new());
        let mut first: Option<v1::RpcReply> = None;
        loop {
            let frame = receive(&mut socket).await?;
            if frame.timeout_ms != 0 {
                return Err(UNAVAILABLE);
            }
            if frame.id == 0 {
                match frame.payload {
                    Some(Payload::Ping(ping)) => {
                        send(&mut socket, 0, 0, Payload::Ping(ping)).await?
                    }
                    Some(Payload::Error(error)) => return Err(public_error(&error.code)),
                    _ => return Err(UNAVAILABLE),
                }
                continue;
            }
            if frame.id != 1 {
                return Err(UNAVAILABLE);
            }
            match frame.payload {
                Some(Payload::Error(error)) => return Err(public_error(&error.code)),
                Some(Payload::Credit(credit))
                    if first.is_none() && sent < input.len() && credit.offset as usize == sent =>
                {
                    let end = (sent + RPC_CHUNK_BYTES).min(input.len());
                    send(
                        &mut socket,
                        1,
                        0,
                        Payload::Chunk(v1::RpcChunk {
                            offset: credit.offset,
                            data: input[sent..end].to_vec(),
                        }),
                    )
                    .await?;
                    sent = end;
                }
                Some(Payload::Reply(mut reply)) if sent == input.len() => {
                    let size = reply.size as usize;
                    let offset = reply.offset as usize;
                    if size > max_bytes.saturating_mul(8).min(MAX_REPLY)
                        || offset != body.len()
                        || offset > size
                        || reply.data.len() != RPC_CHUNK_BYTES.min(size - offset)
                        || !reply.mime.is_empty()
                        || first.as_ref().is_some_and(|old| {
                            old.status != reply.status
                                || old.etag != reply.etag
                                || old.browser != reply.browser
                                || old.mime != reply.mime
                                || old.cookie != reply.cookie
                                || old.size != reply.size
                        })
                    {
                        return Err(UNAVAILABLE);
                    }
                    if first.is_none() {
                        *body = std::mem::take(&mut reply.data);
                        first = Some(reply);
                    } else {
                        body.extend_from_slice(&reply.data);
                    }
                    if body.len() == size {
                        let first = first.ok_or(UNAVAILABLE)?;
                        let json = if body.is_empty() {
                            Vec::new()
                        } else {
                            croffle_proto::decode_value(&body).map_err(|_| UNAVAILABLE)?
                        };
                        if json.len() > max_bytes {
                            return Err(UNAVAILABLE);
                        }
                        return Ok(Answer {
                            status: first.status,
                            cookie: Zeroizing::new(first.cookie),
                            body: Zeroizing::new(json),
                        });
                    }
                }
                _ => return Err(UNAVAILABLE),
            }
        }
    }
}

fn public_error(code: &str) -> &'static str {
    match code {
        "unauthorized" => "unauthorized",
        "forbidden" => "forbidden",
        "invalid" => "invalid",
        "conflict" => "conflict",
        "limited" => "limited",
        "not_found" => "not_found",
        _ => UNAVAILABLE,
    }
}

async fn send(
    socket: &mut Socket,
    id: u32,
    timeout_ms: u32,
    payload: Payload,
) -> Result<(), &'static str> {
    let frame = v1::RpcFrame {
        id,
        timeout_ms,
        payload: Some(payload),
    };
    let bytes = encode_rpc(&frame).map_err(|_| UNAVAILABLE)?;
    socket
        .send(Message::Binary(bytes.into()))
        .await
        .map_err(|_| UNAVAILABLE)
}

async fn receive(socket: &mut Socket) -> Result<v1::RpcFrame, &'static str> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Binary(bytes))) => return decode_rpc(&bytes).map_err(|_| UNAVAILABLE),
            Some(Ok(Message::Ping(bytes))) => socket
                .send(Message::Pong(bytes))
                .await
                .map_err(|_| UNAVAILABLE)?,
            Some(Ok(Message::Pong(_))) => {}
            _ => return Err(UNAVAILABLE),
        }
    }
}

#[cfg(test)]
pub(crate) mod testing;

#[cfg(test)]
mod tests;
