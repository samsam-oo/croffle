//! Node approval, the `/node` link, task relay, and screen streams over
//! real TCP with mock nodes: pending nodes, in-app and CLI grants,
//! re-authentication on scope changes, revocation, node selection, and
//! isolation between nodes and streams.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use croffle_engine::Fault;
use croffle_engine::auth::{Auth, Credentials, Kind};
use croffle_engine::http::{AppState, router};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::node_wire::{FILES, Frame, SCREEN, SHELL, decode, encode};
use croffle_engine::nodes::{self, Hub, NodeInfo};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use sqlx::PgPool;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::ORIGIN;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::support::{Harness, TestDb, TestServer, request, request_with_body};

/// Longest wait for one frame; covers the grant poll.
const WAIT: Duration = Duration::from_secs(15);
const INVALID: u16 = 1007;
const POLICY: u16 = 1008;
const AGAIN: u16 = 1013;

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// A migrated database served in-process, with the server's hub.
async fn start() -> (Harness, Hub) {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    croffle_engine::db::migrate(&pool)
        .await
        .expect("migrate test database");
    let state = AppState::new(pool.clone());
    let hub = state.nodes().clone();
    let server = TestServer::serve(router(state), IngressPolicy::default()).await;
    (Harness { db, pool, server }, hub)
}

async fn pair(pool: &PgPool, kind: Kind, host: u8) -> Credentials {
    let auth = Auth::new(pool.clone());
    let token = auth.issue(kind).await.expect("issue pairing token");
    auth.redeem(&token, kind, IpAddr::from([127, 0, 0, host]))
        .await
        .expect("redeem pairing token")
}

fn frame(kind: &str, id: u64) -> Frame {
    Frame {
        kind: kind.to_owned(),
        id,
        ..Frame::default()
    }
}

/// A mock node speaking the node wire protocol.
struct Node(Ws);

impl Node {
    async fn open(addr: SocketAddr) -> Self {
        let (ws, _) = connect_async(format!("ws://{addr}/node"))
            .await
            .expect("upgrade accepted");
        Self(ws)
    }

    /// Authenticates offering `offered` and returns the `ready` scopes.
    async fn connect(addr: SocketAddr, key: &str, offered: u32) -> (Self, u32) {
        let mut node = Self::open(addr).await;
        node.send(Frame {
            kind: "auth".to_owned(),
            text: key.to_owned(),
            scopes: offered,
            ..Frame::default()
        })
        .await;
        let ready = node.next().await;
        assert_eq!(ready.kind, "ready", "{ready:?}");
        (node, ready.scopes)
    }

    async fn send(&mut self, frame: Frame) {
        let bytes = encode(&frame).expect("valid frame");
        self.0
            .send(Message::Binary(bytes.into()))
            .await
            .expect("send frame");
    }

    async fn message(&mut self) -> Option<Message> {
        tokio::time::timeout(WAIT, self.0.next())
            .await
            .expect("frame arrives in time")
            .and_then(Result::ok)
    }

    async fn next(&mut self) -> Frame {
        loop {
            match self.message().await {
                Some(Message::Binary(bytes)) => return decode(&bytes).expect("valid frame"),
                Some(Message::Ping(_) | Message::Pong(_)) => {}
                other => panic!("expected a binary frame, got {other:?}"),
            }
        }
    }

    /// Expects the engine to close the link with `code`.
    async fn closed(mut self, code: u16) {
        loop {
            match self.message().await {
                Some(Message::Ping(_) | Message::Pong(_)) => {}
                Some(Message::Close(Some(close))) => {
                    assert_eq!(u16::from(close.code), code);
                    return;
                }
                other => panic!("expected close {code}, got {other:?}"),
            }
        }
    }

    /// Reads one task and checks it is an MCP `tools/call` with the frame
    /// ID as its JSON-RPC ID; returns the ID, tool name, and arguments.
    async fn task(&mut self) -> (u64, String, Value) {
        let task = self.next().await;
        assert_eq!(task.kind, "task", "{task:?}");
        let call: Value = serde_json::from_str(&task.text).expect("task is JSON");
        assert_eq!(call["jsonrpc"], "2.0");
        assert_eq!(call["method"], "tools/call");
        assert_eq!(call["id"].as_u64(), Some(task.id));
        let name = call["params"]["name"]
            .as_str()
            .expect("tool name")
            .to_owned();
        (task.id, name, call["params"]["arguments"].clone())
    }

    async fn answer(&mut self, id: u64, text: &str, is_error: bool) {
        let reply = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "content": [{ "type": "text", "text": text }],
                "isError": is_error,
            },
        });
        self.send(Frame {
            kind: "result".to_owned(),
            id,
            text: reply.to_string(),
            ..Frame::default()
        })
        .await;
    }
}

async fn list(addr: SocketAddr, key: &str) -> (u16, String) {
    let response = request(
        addr,
        "GET",
        "/api/nodes",
        &[&format!("Authorization: Bearer {key}")],
    )
    .await;
    (response.status, response.body)
}

async fn set_scopes(addr: SocketAddr, key: &str, target: &str, body: &str) -> (u16, String) {
    let response = request_with_body(
        addr,
        "POST",
        target,
        &[
            &format!("Authorization: Bearer {key}"),
            "Content-Type: application/json",
        ],
        body,
    )
    .await;
    (response.status, response.body)
}

#[tokio::test]
async fn pending_nodes_link_without_scopes_until_approved_in_the_app() {
    let (harness, hub) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;

    let pending = format!(r#"[{{"id":{},"scopes":0,"online":false}}]"#, node.id);
    assert_eq!(list(addr, &device.key).await, (200, pending));
    assert_eq!(list(addr, &node.key).await.0, 403);
    assert_eq!(request(addr, "GET", "/api/nodes", &[]).await.status, 401);

    let (link, ready) = Node::connect(addr, &node.key, SHELL | FILES | SCREEN).await;
    assert_eq!(ready, 0, "a pending node gets no scopes");
    assert_eq!(
        hub.nodes(&pool).await.expect("list nodes"),
        [NodeInfo {
            id: node.id,
            scopes: 0,
            online: true
        }]
    );
    assert_eq!(
        hub.execute(&pool, device.id, "/run echo hi").await,
        Err(Fault::Unavailable)
    );
    assert_eq!(
        hub.execute(&pool, device.id, &format!("/run@{} echo hi", node.id))
            .await,
        Err(Fault::Forbidden)
    );

    // Approval in the app closes the link so the node re-authenticates.
    let target = format!("/api/nodes/{}/scopes", node.id);
    let approved = format!(r#"{{"id":{},"scopes":3,"online":true}}"#, node.id);
    assert_eq!(
        set_scopes(addr, &device.key, &target, r#"{"scopes":3}"#).await,
        (200, approved)
    );
    link.closed(AGAIN).await;
    let (mut link, ready) = Node::connect(addr, &node.key, SHELL | SCREEN).await;
    assert_eq!(ready, SHELL, "granted ∩ offered");

    let task = tokio::spawn({
        let (hub, pool) = (hub.clone(), pool.clone());
        async move { hub.execute(&pool, device.id, "/run echo ok").await }
    });
    let (id, name, arguments) = link.task().await;
    assert_eq!(name, "shell");
    assert_eq!(arguments, serde_json::json!({ "command": "echo ok" }));
    link.answer(id, "ok\n", false).await;
    assert_eq!(task.await.expect("task"), Ok("ok\n".to_owned()));

    // Granted, but not offered by the node.
    assert_eq!(
        hub.execute(&pool, device.id, &format!("/read@{} a.txt", node.id))
            .await,
        Err(Fault::Forbidden)
    );
    assert_eq!(
        hub.execute(&pool, device.id, "/read a.txt").await,
        Err(Fault::Unavailable)
    );

    // Withdrawing every scope closes the link again.
    assert_eq!(
        set_scopes(addr, &device.key, &target, r#"{"scopes":0}"#)
            .await
            .0,
        200
    );
    link.closed(AGAIN).await;
    harness.finish().await;
}

#[tokio::test]
async fn tasks_relay_tool_results_and_failures() {
    let (harness, hub) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    nodes::grant(&pool, node.id, SHELL | FILES | SCREEN)
        .await
        .expect("grant");
    let (mut link, ready) = Node::connect(addr, &node.key, SHELL | FILES | SCREEN).await;
    assert_eq!(ready, SHELL | FILES | SCREEN);

    let cases = [
        (
            "/write notes/a.txt\nline one\nline two",
            "write_file",
            serde_json::json!({ "path": "notes/a.txt", "content": "line one\nline two" }),
        ),
        (
            "/read notes/a.txt",
            "read_file",
            serde_json::json!({ "path": "notes/a.txt" }),
        ),
        (
            r#"/computer {"type":"click","x":1,"y":2}"#,
            "computer",
            serde_json::json!({ "action": { "type": "click", "x": 1, "y": 2 } }),
        ),
    ];
    for (text, tool, expected) in cases {
        let task = tokio::spawn({
            let (hub, pool, text) = (hub.clone(), pool.clone(), text.to_owned());
            async move { hub.execute(&pool, device.id, &text).await }
        });
        let (id, name, arguments) = link.task().await;
        assert_eq!((name.as_str(), &arguments), (tool, &expected));
        link.answer(id, "denied", true).await;
        assert_eq!(task.await.expect("task"), Ok("error: denied".to_owned()));
    }

    for bad in ["hello", "/computer [1]", "/computer {not json"] {
        assert_eq!(
            hub.execute(&pool, device.id, bad).await,
            Err(Fault::Invalid),
            "{bad}"
        );
    }
    assert_eq!(
        hub.execute(&pool, node.id, "/run ls").await,
        Err(Fault::Forbidden),
        "a node cannot invoke actions"
    );

    // A malformed reply and a reply to another ID fail the task.
    let task = tokio::spawn({
        let (hub, pool) = (hub.clone(), pool.clone());
        async move { hub.execute(&pool, device.id, "/run ls").await }
    });
    let (id, ..) = link.task().await;
    link.send(Frame {
        kind: "result".to_owned(),
        id,
        text: format!(r#"{{"jsonrpc":"2.0","id":{},"result":{{}}}}"#, id + 1000),
        ..Frame::default()
    })
    .await;
    assert_eq!(task.await.expect("task"), Err(Fault::Unavailable));

    // A node that disconnects fails its tasks at once.
    let task = tokio::spawn({
        let (hub, pool) = (hub.clone(), pool.clone());
        async move { hub.execute(&pool, device.id, "/run sleep 5").await }
    });
    link.task().await;
    drop(link);
    assert_eq!(
        tokio::time::timeout(WAIT, task)
            .await
            .expect("task ends")
            .expect("task"),
        Err(Fault::Unavailable)
    );

    // A revoked device may no longer run actions.
    let (_link, _) = Node::connect(addr, &node.key, SHELL).await;
    Auth::new(pool.clone())
        .revoke(device.id)
        .await
        .expect("revoke");
    assert_eq!(
        hub.execute(&pool, device.id, "/run ls").await,
        Err(Fault::Unauthorized)
    );
    harness.finish().await;
}

#[tokio::test]
async fn several_nodes_need_a_selector_and_stay_isolated() {
    let (harness, hub) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let first = pair(&pool, Kind::Node, 2).await;
    let second = pair(&pool, Kind::Node, 3).await;
    for node in [&first, &second] {
        nodes::grant(&pool, node.id, SHELL).await.expect("grant");
    }
    let (mut one, _) = Node::connect(addr, &first.key, SHELL).await;
    let (mut two, _) = Node::connect(addr, &second.key, SHELL).await;

    assert_eq!(
        hub.execute(&pool, device.id, "/run ls").await,
        Err(Fault::Conflict)
    );

    let task = tokio::spawn({
        let (hub, pool, text) = (hub.clone(), pool.clone(), format!("/run@{} ls", second.id));
        async move { hub.execute(&pool, device.id, &text).await }
    });
    let (id, ..) = two.task().await;
    // The other node cannot answer a task it was not sent.
    one.answer(id, "forged", false).await;
    two.answer(id, "genuine", false).await;
    assert_eq!(task.await.expect("task"), Ok("genuine".to_owned()));

    // A newer link of the same node supersedes the older one.
    let (_again, _) = Node::connect(addr, &first.key, SHELL).await;
    one.closed(POLICY).await;

    // Revoking a node closes its link; it is no longer listed.
    Auth::new(pool.clone())
        .revoke(second.id)
        .await
        .expect("revoke");
    two.closed(POLICY).await;
    assert_eq!(
        hub.nodes(&pool).await.expect("list"),
        [NodeInfo {
            id: first.id,
            scopes: SHELL,
            online: true
        }]
    );
    harness.finish().await;
}

#[tokio::test]
async fn screen_streams_relay_bytes_and_close_both_ways() {
    let (harness, hub) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let node = pair(&pool, Kind::Node, 2).await;
    nodes::grant(&pool, node.id, SHELL).await.expect("grant");
    assert_eq!(hub.open(&pool, node.id).await.err(), Some(Fault::Forbidden));
    assert_eq!(
        hub.allowed(&pool, node.id, SCREEN).await,
        Err(Fault::Forbidden)
    );
    nodes::grant(&pool, node.id, SCREEN).await.expect("grant");
    assert_eq!(hub.allowed(&pool, node.id, SCREEN).await, Ok(()));
    assert_eq!(
        hub.open(&pool, node.id).await.err(),
        Some(Fault::Unavailable),
        "offline"
    );
    let (mut link, ready) = Node::connect(addr, &node.key, SCREEN).await;
    assert_eq!(ready, SCREEN);

    let opening = tokio::spawn({
        let (hub, pool) = (hub.clone(), pool.clone());
        async move { hub.open(&pool, node.id).await }
    });
    let open = link.next().await;
    assert_eq!(open.kind, "open");
    link.send(frame("opened", open.id)).await;
    let mut stream = opening.await.expect("open").expect("stream opened");
    assert_eq!(
        hub.open(&pool, node.id).await.err(),
        Some(Fault::Conflict),
        "one stream per node"
    );

    stream.send(b"RFB 003.008\n".to_vec()).await.expect("send");
    let rfb = link.next().await;
    assert_eq!((rfb.kind.as_str(), rfb.id), ("rfb", open.id));
    assert_eq!(rfb.data, b"RFB 003.008\n");
    assert_eq!(stream.send(Vec::new()).await, Err(Fault::Invalid));

    // Bytes for an unknown stream are dropped; ours arrive.
    link.send(Frame {
        kind: "rfb".to_owned(),
        id: open.id + 1000,
        data: b"other".to_vec(),
        ..Frame::default()
    })
    .await;
    link.send(Frame {
        kind: "rfb".to_owned(),
        id: open.id,
        data: b"screen".to_vec(),
        ..Frame::default()
    })
    .await;
    assert_eq!(stream.recv().await, Some(b"screen".to_vec()));

    link.send(frame("close", open.id)).await;
    assert_eq!(stream.recv().await, None);
    assert_eq!(stream.send(b"x".to_vec()).await, Err(Fault::Unavailable));
    drop(stream);

    // A refused open fails; a dropped stream closes on the node.
    let opening = tokio::spawn({
        let (hub, pool) = (hub.clone(), pool.clone());
        async move { hub.open(&pool, node.id).await }
    });
    let refused = link.next().await;
    link.send(frame("close", refused.id)).await;
    assert_eq!(opening.await.expect("open").err(), Some(Fault::Unavailable));
    let opening = tokio::spawn({
        let (hub, pool) = (hub.clone(), pool.clone());
        async move { hub.open(&pool, node.id).await }
    });
    let open = link.next().await;
    link.send(frame("opened", open.id)).await;
    let dropped = opening.await.expect("open").expect("stream opened");
    drop(dropped);
    assert_eq!(link.next().await, frame("close", open.id));

    // Revoking the grant ends the link and with it the stream.
    let opening = tokio::spawn({
        let (hub, pool) = (hub.clone(), pool.clone());
        async move { hub.open(&pool, node.id).await }
    });
    let open = link.next().await;
    link.send(frame("opened", open.id)).await;
    let mut stream = opening.await.expect("open").expect("stream opened");
    nodes::grant(&pool, node.id, 0).await.expect("withdraw");
    link.closed(AGAIN).await;
    assert_eq!(
        tokio::time::timeout(WAIT, stream.recv())
            .await
            .expect("stream ends"),
        None
    );
    harness.finish().await;
}

#[tokio::test]
async fn grants_and_links_refuse_bad_input() {
    let (harness, _hub) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;

    for (node_id, scopes) in [(node.id, 8), (device.id, 1), (node.id + 100, 1), (0, 1)] {
        assert_eq!(
            nodes::grant(&pool, node_id, scopes).await,
            Err(Fault::Invalid)
        );
    }
    let target = format!("/api/nodes/{}/scopes", node.id);
    for (key, target, body, status) in [
        (&device.key, target.as_str(), r#"{"scopes":8}"#, 400),
        (&device.key, target.as_str(), r#"{"scopes":-1}"#, 400),
        (&device.key, target.as_str(), r#"{"scopes":1,"x":1}"#, 400),
        (
            &device.key,
            "/api/nodes/99999999999999999999/scopes",
            r#"{"scopes":1}"#,
            400,
        ),
        (
            &device.key,
            format!("/api/nodes/{}/scopes", device.id).as_str(),
            r#"{"scopes":1}"#,
            400,
        ),
        (&node.key, target.as_str(), r#"{"scopes":7}"#, 403),
    ] {
        assert_eq!(
            set_scopes(addr, key, target, body).await.0,
            status,
            "{target} {body}"
        );
    }
    let pending = format!(r#"[{{"id":{},"scopes":0,"online":false}}]"#, node.id);
    assert_eq!(list(addr, &device.key).await, (200, pending));

    // A device key, a first frame other than `auth`, and text frames are
    // refused.
    let mut link = Node::open(addr).await;
    link.send(Frame {
        kind: "auth".to_owned(),
        text: device.key.clone(),
        ..Frame::default()
    })
    .await;
    link.closed(POLICY).await;
    let mut link = Node::open(addr).await;
    link.send(frame("opened", 1)).await;
    link.closed(INVALID).await;
    let (mut link, _) = Node::connect(addr, &node.key, SHELL).await;
    link.0
        .send(Message::Text("hello".into()))
        .await
        .expect("send");
    link.closed(INVALID).await;
    let (mut link, _) = Node::connect(addr, &node.key, SHELL).await;
    link.send(frame("open", 1)).await;
    link.closed(INVALID).await;

    // Browsers cannot open a node link.
    let mut browser = format!("ws://{addr}/node")
        .into_client_request()
        .expect("valid request");
    browser
        .headers_mut()
        .insert(ORIGIN, HeaderValue::from_static("http://localhost"));
    match connect_async(browser).await {
        Err(WsError::Http(response)) => assert_eq!(response.status().as_u16(), 403),
        other => panic!("expected a refused handshake, got {:?}", other.map(drop)),
    }
    harness.finish().await;
}
