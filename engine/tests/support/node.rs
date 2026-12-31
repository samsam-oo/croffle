//! A mock node and its device key.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use croffle_engine::auth::{Auth, Credentials, Kind};
use croffle_engine::db::PgPool;
use croffle_engine::node_wire::{FILES, Frame, SCREEN, SHELL, decode, encode};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use super::{NO_PINS, asks_for_pins};

const WAIT: Duration = Duration::from_secs(15);

pub type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub async fn pair(pool: &PgPool, kind: Kind, host: u8) -> Credentials {
    let auth = Auth::new(pool.clone());
    let token = auth.issue(kind).await.expect("issue pairing token");
    auth.redeem(&token, kind, IpAddr::from([127, 0, 0, host]))
        .await
        .expect("redeem pairing token")
}

/// A mock node speaking the node wire protocol.
pub struct Node(pub Ws);

impl Node {
    pub async fn connect(addr: SocketAddr, key: &str) -> Self {
        let (ws, _) = connect_async(format!("ws://{addr}/node"))
            .await
            .expect("upgrade accepted");
        let mut node = Self(ws);
        node.send(Frame {
            kind: "auth".to_owned(),
            text: key.to_owned(),
            scopes: SHELL | FILES | SCREEN,
            ..Frame::default()
        })
        .await;
        let ready = node.next().await;
        assert_eq!(
            (ready.kind.as_str(), ready.scopes),
            ("ready", SHELL | FILES | SCREEN)
        );
        node
    }

    pub async fn send(&mut self, frame: Frame) {
        let bytes = encode(&frame).expect("valid frame");
        self.0
            .send(Message::Binary(bytes.into()))
            .await
            .expect("send frame");
    }

    pub async fn next(&mut self) -> Frame {
        loop {
            let message = tokio::time::timeout(WAIT, self.0.next())
                .await
                .expect("frame arrives in time");
            match message {
                Some(Ok(Message::Binary(bytes))) => return decode(&bytes).expect("valid frame"),
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                other => panic!("expected a binary frame, got {other:?}"),
            }
        }
    }

    /// The next MCP `tools/call`: its ID, tool name, and arguments.
    pub async fn task(&mut self) -> (u64, String, Value) {
        let (task, call) = loop {
            let task = self.next().await;
            assert_eq!(task.kind, "task", "{task:?}");
            let call: Value = serde_json::from_str(&task.text).expect("task is JSON");
            if !asks_for_pins(&call) {
                break (task, call);
            }
            self.answer(task.id, NO_PINS, true).await;
        };
        assert_eq!(call["method"], "tools/call");
        let name = call["params"]["name"]
            .as_str()
            .expect("tool name")
            .to_owned();
        (task.id, name, call["params"]["arguments"].clone())
    }

    pub async fn answer(&mut self, id: u64, text: &str, is_error: bool) {
        self.answer_with(id, text, is_error, Vec::new()).await;
    }

    /// Answers task `id` with `text` and the raw image bytes `data`.
    pub async fn answer_with(&mut self, id: u64, text: &str, is_error: bool, data: Vec<u8>) {
        let reply = json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "content": [{ "type": "text", "text": text }], "isError": is_error },
        });
        self.send(Frame {
            kind: "result".to_owned(),
            id,
            text: reply.to_string(),
            data,
            ..Frame::default()
        })
        .await;
    }
}
