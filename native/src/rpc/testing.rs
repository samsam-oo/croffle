//! Real loopback WebSocket peer shared by native transport consumers' tests.

use std::collections::HashMap;
use std::net::TcpStream;

use croffle_proto::v1::{RpcInvoke, RpcReply, rpc_frame::Payload};
use tokio_tungstenite::tungstenite::{Message, WebSocket, accept_hdr};

use super::*;

pub(crate) struct Request {
    pub meta: RpcInvoke,
    pub body: Vec<u8>,
    pub key: String,
    pub headers: HashMap<String, String>,
}

pub(crate) fn send(socket: &mut WebSocket<TcpStream>, id: u32, payload: Payload) -> bool {
    let bytes = encode_rpc(&v1::RpcFrame {
        id,
        timeout_ms: 0,
        payload: Some(payload),
    })
    .expect("encode server frame");
    socket.send(Message::Binary(bytes.into())).is_ok()
}

pub(crate) fn receive(socket: &mut WebSocket<TcpStream>) -> Option<v1::RpcFrame> {
    let Message::Binary(bytes) = socket.read().ok()? else {
        return None;
    };
    Some(decode_rpc(&bytes).expect("canonical binary client frame"))
}

pub(crate) fn accept(
    stream: TcpStream,
) -> Option<(WebSocket<TcpStream>, HashMap<String, String>, String)> {
    let mut headers = HashMap::new();
    let mut socket = accept_hdr(
        stream,
        |request: &tokio_tungstenite::tungstenite::handshake::server::Request,
         mut response: tokio_tungstenite::tungstenite::handshake::server::Response| {
            assert_eq!(
                request.uri().path_and_query().expect("target").as_str(),
                "/rpc"
            );
            assert_eq!(request.headers()["sec-websocket-protocol"], PROTOCOL);
            assert!(!request.headers().contains_key("authorization"));
            for (name, value) in request.headers() {
                headers.insert(name.to_string(), value.to_str().expect("header").to_owned());
            }
            response.headers_mut().insert(
                "sec-websocket-protocol",
                PROTOCOL.parse().expect("protocol"),
            );
            Ok(response)
        },
    )
    .ok()?;
    let frame = receive(&mut socket)?;
    assert_eq!((frame.id, frame.timeout_ms), (0, 0));
    let Some(Payload::Authenticate(auth)) = frame.payload else {
        panic!("authentication first")
    };
    assert_eq!(auth.cursor, 0);
    send(
        &mut socket,
        0,
        Payload::Ready(v1::RpcReady { device_id: 7 }),
    );
    Some((socket, headers, auth.key))
}

pub(crate) fn invoke(
    socket: &mut WebSocket<TcpStream>,
    headers: HashMap<String, String>,
    key: String,
) -> Option<Request> {
    let frame = receive(socket)?;
    assert_eq!(frame.id, 1);
    assert!((1..=180_000).contains(&frame.timeout_ms));
    let Some(Payload::Invoke(mut meta)) = frame.payload else {
        panic!("typed invoke")
    };
    let mut input = std::mem::take(&mut meta.data);
    if meta.size as usize > RPC_CHUNK_BYTES {
        assert!(input.is_empty());
        while input.len() < meta.size as usize {
            send(
                socket,
                1,
                Payload::Credit(v1::RpcCredit {
                    offset: input.len() as u32,
                }),
            );
            let frame = receive(socket)?;
            assert_eq!((frame.id, frame.timeout_ms), (1, 0));
            let Some(Payload::Chunk(chunk)) = frame.payload else {
                panic!("credited chunk")
            };
            assert_eq!(chunk.offset as usize, input.len());
            assert_eq!(
                chunk.data.len(),
                RPC_CHUNK_BYTES.min(meta.size as usize - input.len())
            );
            input.extend_from_slice(&chunk.data);
        }
    }
    assert_eq!(input.len(), meta.size as usize);
    let body = if input.is_empty() {
        Vec::new()
    } else {
        croffle_proto::decode_value(&input).expect("binary domain value")
    };
    Some(Request {
        meta,
        body,
        key,
        headers,
    })
}

pub(crate) fn reply(socket: &mut WebSocket<TcpStream>, mut reply: RpcReply, json: &[u8]) {
    let data = if json.is_empty() {
        Vec::new()
    } else {
        croffle_proto::encode_value(json).expect("domain reply")
    };
    reply.size = data.len() as u32;
    for offset in (0..data.len().max(1)).step_by(RPC_CHUNK_BYTES) {
        reply.offset = offset as u32;
        reply.data = data[offset..(offset + RPC_CHUNK_BYTES).min(data.len())].to_vec();
        if !send(socket, 1, Payload::Reply(reply.clone())) {
            break;
        }
    }
}

pub(crate) fn serve(
    stream: TcpStream,
    answer: impl FnOnce(Request) -> Option<(RpcReply, Vec<u8>)>,
) {
    let Some((mut socket, headers, key)) = accept(stream) else {
        return;
    };
    let Some(request) = invoke(&mut socket, headers, key) else {
        return;
    };
    if let Some((meta, body)) = answer(request) {
        reply(&mut socket, meta, &body);
    }
}
