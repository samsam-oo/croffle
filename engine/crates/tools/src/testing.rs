//! What the tests of tool calls share: [`Workspace`], a workspace without its
//! chats, [`Screen`], for a bot that takes screenshots, and [`codex`], for one
//! that has pictures made.

use std::fs;
use std::net::IpAddr;
use std::ops::Deref;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::Router;
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

pub use croffle_engine_core::testing::*;

use crate::Fault;
use crate::accounts::ROUTE_BYTES;
use crate::ai::Ai;
use crate::auth::{Auth, Kind};
use crate::channels::Channels;
use crate::chat::decision;
use crate::db::PgPool;
use crate::events::Events;
use crate::ingress::IngressPolicy;
use crate::node_wire::{self, Frame, SCREEN};
use crate::services::{Route, Services};
use crate::{nodes, server};

/// What serves the link of a [`Screen`].
pub trait Served {
    fn pool(&self) -> &PgPool;

    fn router(&self) -> Router;
}

/// A workspace as far as a tool call sees it.
#[derive(Clone)]
pub struct Workspace {
    services: Services,
    pub ai: Ai,
    pub channels: Channels,
    pub chat: Bots,
}

/// Its bots with their chats.
#[derive(Clone)]
pub struct Bots {
    pool: PgPool,
    events: Events,
    auth: Auth,
}

impl Workspace {
    pub fn new(pool: PgPool) -> Self {
        Self::with_ai(
            pool,
            Ai::new(std::env::temp_dir().join("croffle-ai-unused")),
        )
    }

    pub fn with_ai(pool: PgPool, ai: Ai) -> Self {
        let services = Services::alone(pool);
        Self {
            chat: Bots {
                pool: services.pool.clone(),
                events: services.events.clone(),
                auth: services.auth.clone(),
            },
            services,
            ai,
            channels: Channels::default(),
        }
    }
}

impl Bots {
    /// Adds a bot and answers its chat.
    pub async fn create(&self, device: i64, name: &str) -> Result<i64, Fault> {
        Ok(chat(&self.pool, device, name).await.1)
    }

    pub async fn session_bot(&self, _device: i64, session: i64) -> Result<i64, Fault> {
        let bot = "SELECT bot_id FROM croffle.sessions WHERE id = $1";
        Ok(sqlx::query_scalar(bot)
            .bind(session)
            .fetch_one(&self.pool)
            .await?)
    }
}

impl Bots {
    /// Decides the pending approval `id` as the app does.
    pub async fn decide(&self, device: i64, id: i64, approve: bool) -> Result<(), Fault> {
        let of = (&self.pool, &self.events, &self.auth);
        decision::settle(of, device, id, approve, false)
            .await
            .map(drop)
    }

    /// Asks the running `turn` of `session` to stop as the app does.
    pub async fn cancel(&self, device: i64, session: i64, turn: i64) -> Result<(), Fault> {
        decision::cancel(&self.pool, &self.auth, device, session, turn).await
    }
}

impl Route for Workspace {
    fn services(&self) -> &Services {
        &self.services
    }

    async fn by_route(&self, _route: &[u8; ROUTE_BYTES]) -> Result<Option<Self>, Fault> {
        Ok(None)
    }
}

impl Deref for Workspace {
    type Target = Services;

    fn deref(&self) -> &Services {
        &self.services
    }
}

impl Served for Workspace {
    fn pool(&self) -> &PgPool {
        &self.pool
    }

    fn router(&self) -> Router {
        Router::new()
            .route("/node", get(nodes::upgrade::<Workspace>))
            .with_state(self.clone())
    }
}

/// A picture as a node may send it: start of image, a marker, bytes that are
/// no text, end of image.
pub const JPEG: [u8; 9] = [0xff, 0xd8, 0xff, 0xe0, 0, b'\r', b'\n', 0xff, 0xd9];

/// A paired node linked to an engine that lets it do nothing but show its
/// screen: no command runs on it and no file is read from it.
pub struct Screen(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Screen {
    /// Serves the engine of `state` and links the node to it.
    pub async fn link(state: &impl Served) -> Self {
        let auth = Auth::new(state.pool().clone());
        let token = auth.issue(Kind::Node).await.expect("issue a token");
        let node = auth
            .redeem(&token, Kind::Node, IpAddr::from([127, 0, 0, 3]))
            .await
            .expect("pair a node");
        nodes::grant(state.pool(), node.id, SCREEN)
            .await
            .expect("grant the screen");
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        tokio::spawn(server::serve(
            listener,
            state.router(),
            IngressPolicy::default(),
            std::future::pending(),
        ));
        let (socket, _) = connect_async(format!("ws://{address}/node"))
            .await
            .expect("open the node link");
        let mut screen = Self(socket);
        screen
            .send(Frame {
                kind: "auth".to_owned(),
                text: node.key.clone(),
                scopes: SCREEN,
                ..Frame::default()
            })
            .await;
        let ready = screen.next().await;
        assert_eq!((ready.kind.as_str(), ready.scopes), ("ready", SCREEN));
        screen
    }

    /// The ID of the next task, which must be to look at the screen.
    pub async fn asked(&mut self) -> u64 {
        let task = self.next().await;
        let call: Value = serde_json::from_str(&task.text).expect("a JSON task");
        assert_eq!(call["params"]["name"], "computer_observe", "{call}");
        task.id
    }

    /// Answers the task `id` with `image`.
    pub async fn answer(&mut self, id: u64, image: &[u8]) {
        let reply = json!({
            "jsonrpc": "2.0", "id": id,
            "result": {"content": [{"type": "text", "text": "{}"}], "isError": false},
        });
        self.send(Frame {
            kind: "result".to_owned(),
            id,
            text: reply.to_string(),
            data: image.to_vec(),
            ..Frame::default()
        })
        .await;
    }

    async fn send(&mut self, frame: Frame) {
        let bytes = node_wire::encode(&frame).expect("a valid frame");
        let sent = self.0.send(Message::Binary(bytes.into())).await;
        sent.expect("send a frame");
    }

    /// The next frame. The engine pings all the while, so the limit is on the
    /// whole wait: a turn that failed sends none any more.
    async fn next(&mut self) -> Frame {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        loop {
            let message = tokio::time::timeout_at(deadline, self.0.next())
                .await
                .expect("a frame arrives in time");
            match message {
                Some(Ok(Message::Binary(bytes))) => {
                    return node_wire::decode(&bytes).expect("a valid frame");
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                other => panic!("expected a frame, got {other:?}"),
            }
        }
    }
}

/// A picture as a node may send it, another one for every `mark`, with bytes
/// that are no text.
pub fn png(mark: u8) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0".to_vec();
    png.extend_from_slice(b"\x1f\x15\xc4\x89");
    png.extend_from_slice(&[0, 0xff, mark, b'\r', b'\n', b'-', b'-']);
    png.extend_from_slice(b"\0\0\0\0IEND\xae\x42\x60\x82");
    png
}

/// Writes a fake `codex` into `dir` and answers its path. Every account is signed
/// in. It adds the request of each turn as a line to `dir/turns` and then runs
/// the shell lines of `dir/plan`: `begin` and `picture <base64>` or
/// `failed <failure>` for a picture of its own, and `answer <text>` to end.
pub fn codex(dir: &Path) -> PathBuf {
    const SCRIPT: &str = r#"#!/bin/sh
[ "$1" != login ] || { echo 'Logged in using ChatGPT'; exit 0; }
say() { printf '%s\n' "$1"; }
item() { say "{\"method\":\"item/$1\",\"params\":{\"threadId\":\"@THREAD@\",\"turnId\":\"t1\",\"item\":{\"type\":\"imageGeneration\",\"id\":\"g1\",$2}}}"; }
begin() { item started '"status":"in_progress","result":"","failure":null'; }
picture() { item completed "\"status\":\"completed\",\"result\":\"$1\",\"failure\":null"; }
failed() { item completed "\"status\":\"failed\",\"result\":\"\",\"failure\":$1"; }
answer() {
  say "{\"method\":\"item/agentMessage/delta\",\"params\":{\"threadId\":\"@THREAD@\",\"turnId\":\"t1\",\"itemId\":\"m1\",\"delta\":\"$1\"}}"
  say '{"method":"turn/completed","params":{"threadId":"@THREAD@","turn":{"id":"t1","status":"completed"}}}'
}
read -r l; say '{"id":1,"result":{}}'
read -r l
read -r l; say '{"id":2,"result":{"account":{"type":"chatgpt","email":"someone@example.com"}}}'
read -r l; say '{"id":3,"result":{"thread":{"id":"@THREAD@"}}}'
read -r l; printf '%s\n' "$l" >> '@DIR@/turns'
say '{"id":4,"result":{"turn":{"id":"t1"}}}'
. '@DIR@/plan'
"#;
    let cli = dir.join("codex");
    let script = SCRIPT
        .replace("@DIR@", &dir.display().to_string())
        .replace("@THREAD@", "01a28f30-ce1f-78d3-acd1-04c36eeec3c9");
    fs::write(&cli, script).expect("write the fake CLI");
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).expect("chmod");
    cli
}

/// Cursor of the event that shows the newest tool call.
pub async fn last_call(pool: &PgPool) -> i64 {
    sqlx::query_scalar(
        "SELECT max(cursor) FROM croffle.events WHERE kind IN ('ai_tool', 'approval_requested')",
    )
    .fetch_one(pool)
    .await
    .expect("a tool call")
}

/// The content of the file `name` in the multipart request `body`.
pub fn uploaded<'a>(body: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let find = |from: usize, what: &[u8]| {
        let at = body[from..]
            .windows(what.len())
            .position(|part| part == what)?;
        Some(from + at)
    };
    let boundary = &body[..find(0, b"\r\n")?];
    let named = find(0, format!("filename=\"{name}\"").as_bytes())?;
    let start = find(named, b"\r\n\r\n")? + 4;
    let end = find(start, &[b"\r\n".as_slice(), boundary].concat())?;
    Some(&body[start..end])
}
