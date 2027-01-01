//! Node approval, the `/node` link, task relay, and screen streams over
//! real TCP with mock nodes: pending nodes, in-app and CLI grants,
//! re-authentication on scope changes, revocation, node selection, the
//! bots of a node, and isolation between nodes and streams.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use croffle_engine::Fault;
use croffle_engine::auth::{Auth, Credentials, DeviceInfo, Kind};
use croffle_engine::db::PgPool;
use croffle_engine::http::{AppState, router};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::node_wire::{
    ALL, FILES, Frame, HOSTNAME_HEADER, MCP, MCP_HEADER, SCREEN, SHELL, decode, encode,
};
use croffle_engine::nodes::{self, Hub, NodeInfo};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::ORIGIN;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::support::{self, Harness, TestDb, TestServer, request, request_with_body};

/// Longest wait for one frame; covers the grant poll.
const WAIT: Duration = Duration::from_secs(15);
const INVALID: u16 = 1007;
const POLICY: u16 = 1008;
const AGAIN: u16 = 1013;
/// The bot whose chat the actions come from; it need not exist while the
/// nodes are open to every bot.
const BOT: i64 = 1;

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// A migrated database served in-process, with the server's hub.
async fn start() -> (Harness, Hub) {
    let db = TestDb::migrated().await;
    let pool = db.pool().await;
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

    /// Opens `/node` with a browser's `User-Agent`, through the trusted
    /// proxy of [`Harness::behind_proxy`] for `client`.
    async fn open_from(addr: SocketAddr, client: IpAddr) -> Self {
        let mut request = format!("ws://{addr}/node")
            .into_client_request()
            .expect("valid client request");
        let user_agent = ("user-agent", FIREFOX_ON_LINUX.to_owned());
        for (name, value) in support::forwarded(client).into_iter().chain([user_agent]) {
            request.headers_mut().insert(
                name,
                HeaderValue::from_str(&value).expect("valid header value"),
            );
        }
        let (ws, _) = connect_async(request).await.expect("upgrade accepted");
        Self(ws)
    }

    /// Authenticates offering `offered` and returns the `ready` scopes.
    async fn connect(addr: SocketAddr, key: &str, offered: u32) -> (Self, u32) {
        Self::open(addr).await.authenticate(key, offered).await
    }

    /// Authenticates this link offering `offered` and returns the `ready`
    /// scopes.
    async fn authenticate(self, key: &str, offered: u32) -> (Self, u32) {
        self.authenticate_as(key, offered, "").await
    }

    /// [`Node::authenticate`] reporting `hostname`; empty reports none.
    async fn authenticate_as(mut self, key: &str, offered: u32, hostname: &str) -> (Self, u32) {
        self.send(Frame {
            kind: "auth".to_owned(),
            text: key.to_owned(),
            scopes: offered,
            hostname: hostname.to_owned(),
            ..Frame::default()
        })
        .await;
        let ready = self.next().await;
        assert_eq!(ready.kind, "ready", "{ready:?}");
        (self, ready.scopes)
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

    /// Answers as a node that does not know the tool.
    async fn refuse(&mut self, id: u64) {
        self.send(Frame {
            kind: "result".to_owned(),
            id,
            text: json!({"jsonrpc":"2.0","id":id,"error":{"code":-32602,"message":"unknown tool"}})
                .to_string(),
            ..Frame::default()
        })
        .await;
    }

    async fn file_result(&mut self, id: u64, data: &[u8], error: Option<&str>) {
        self.file_chunk(id, data, data.len(), error).await;
    }

    async fn file_chunk(&mut self, id: u64, data: &[u8], size: usize, error: Option<&str>) {
        let size = size.to_string();
        self.send(Frame {
            kind: "file_result".to_owned(),
            id,
            text: json!({
                "jsonrpc": "2.0", "id": id,
                "result": {
                    "content": [{"type": "text", "text": error.unwrap_or(&size)}],
                    "isError": error.is_some(),
                },
            })
            .to_string(),
            data: data.to_vec(),
            ..Frame::default()
        })
        .await;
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

/// Posts `body` to a node route `target`, such as `/api/nodes/1/scopes`.
async fn change(addr: SocketAddr, key: &str, target: &str, body: &str) -> (u16, String) {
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
    let body = if response.header("content-type") == Some("application/octet-stream") {
        String::from_utf8(response.bytes).expect("UTF-8 node fixture")
    } else {
        response.body
    };
    (response.status, body)
}

/// [`list`], or [`change`] with a `body`, as an app that knows the `mcp`
/// scope.
async fn aware(addr: SocketAddr, key: &str, target: &str, body: Option<&str>) -> Value {
    let auth = format!("Authorization: Bearer {key}");
    let headers = [
        auth.as_str(),
        "Content-Type: application/json",
        "X-Croffle-Scopes: 31",
    ];
    let response = match body {
        Some(body) => request_with_body(addr, "POST", target, &headers, body).await,
        None => request(addr, "GET", target, &headers).await,
    };
    assert_eq!(response.status, 200, "{target}: {}", response.body);
    serde_json::from_str(&response.body).expect("answer is JSON")
}

#[tokio::test]
async fn bot_import_discovery_requires_live_files_access_and_never_unlocks_reads() {
    let (harness, _) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    let route = format!("/api/nodes/{}/bot-import", node.id);
    let discover = r#"{"discover":true}"#;
    assert_eq!(change(addr, &node.key, &route, discover).await.0, 403);
    assert_eq!(change(addr, &device.key, &route, discover).await.0, 403);
    nodes::grant(&pool, node.id, FILES).await.expect("grant");
    assert_eq!(change(addr, &device.key, &route, discover).await.0, 503);
    let (mut link, _) = Node::connect(addr, &node.key, FILES).await;
    let folders = r#"{"folders":["",".hermes",".openclaw",".openmanus","OpenManus","Exports/봇"],"truncated":true}"#;
    let (response, ()) = tokio::join!(change(addr, &device.key, &route, discover), async {
        let (id, name, args) = link.task().await;
        assert_eq!(name, "discover_bot_import");
        assert_eq!(args, json!({}));
        link.file_result(id, folders.as_bytes(), None).await;
        // An older node has no such tool.
        let (id, name, args) = link.task().await;
        assert_eq!(name, "discover_openmausbot");
        assert_eq!(args, json!({}));
        link.refuse(id).await;
    });
    assert_eq!(response, (200, folders.to_owned()));
    let read = r#"{"folder":".openclaw","path":"workspace/SOUL.md"}"#;
    assert_eq!(change(addr, &device.key, &route, read).await.0, 503);

    let (response, ()) = tokio::join!(change(addr, &device.key, &route, discover), async {
        let (id, _, _) = link.task().await;
        link.file_result(id, folders.as_bytes(), None).await;
        let (id, _, _) = link.task().await;
        Auth::new(pool.clone())
            .revoke(device.id)
            .await
            .expect("revoke");
        link.file_result(id, br#"{"bots":[],"truncated":false}"#, None)
            .await;
    });
    assert_eq!(response, (401, r#"{"error":"unauthorized"}"#.to_owned()));
    drop(link);
    harness.finish().await;
}

#[tokio::test]
async fn bot_import_discovery_adds_openmausbots_by_name_and_refuses_malformed_ones() {
    let (harness, _) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    let route = format!("/api/nodes/{}/bot-import", node.id);
    let discover = r#"{"discover":true}"#;
    nodes::grant(&pool, node.id, FILES).await.expect("grant");
    let (mut link, _) = Node::connect(addr, &node.key, FILES).await;
    let bot = |folder: &str, name: &str| json!({"folder":folder,"name":name});

    let many: Vec<_> = (0..127).map(|i| format!("bot{i}")).collect();
    let mut full = many.clone();
    full.push(".openmausbot/bot_1".to_owned());
    let two = [
        bot(".openmausbot/bot_1", "Example Bot"),
        bot(".openmausbot-server/bot-2", "예시"),
    ];
    for (folders, bots, truncated, answer) in [
        (
            json!([".hermes"]),
            json!(two),
            false,
            json!({
                "folders":[".hermes",".openmausbot/bot_1",".openmausbot-server/bot-2"],
                "truncated":false,
                "names":{".openmausbot/bot_1":"Example Bot",".openmausbot-server/bot-2":"예시"}
            }),
        ),
        (
            json!([".hermes"]),
            json!([]),
            true,
            json!({"folders":[".hermes"],"truncated":true}),
        ),
        (
            json!(many),
            json!(two),
            false,
            json!({
                "folders":full,"truncated":true,"names":{".openmausbot/bot_1":"Example Bot"}
            }),
        ),
    ] {
        let (response, ()) = tokio::join!(change(addr, &device.key, &route, discover), async {
            let (id, _, _) = link.task().await;
            let data = json!({"folders":folders,"truncated":false}).to_string();
            link.file_result(id, data.as_bytes(), None).await;
            let (id, name, _) = link.task().await;
            assert_eq!(name, "discover_openmausbot");
            let data = json!({"bots":bots,"truncated":truncated}).to_string();
            link.file_result(id, data.as_bytes(), None).await;
        });
        assert_eq!(response.0, 200);
        let response: Value = serde_json::from_str(&response.1).expect("answer is JSON");
        assert_eq!(response, answer);
    }

    let good = bot(".openmausbot/bot_1", "Example Bot");
    let many: Vec<_> = (0..129)
        .map(|i| bot(&format!(".openmausbot/bot{i}"), "Example Bot"))
        .collect();
    let unavailable = (503, r#"{"error":"unavailable"}"#.to_owned());
    for (data, error) in [
        (
            json!({"bots":[bot(".openmausbot", "x")],"truncated":false}),
            None,
        ),
        (
            json!({"bots":[bot(".openmausbot/../x", "x")],"truncated":false}),
            None,
        ),
        (
            json!({"bots":[bot(".hermes", "x")],"truncated":false}),
            None,
        ),
        (json!({"bots":[bot("bot", "x")],"truncated":false}), None),
        (
            json!({"bots":[bot(".openmausbot/bot_1", "")],"truncated":false}),
            None,
        ),
        (
            json!({"bots":[bot(".openmausbot/bot_1", "a\nb")],"truncated":false}),
            None,
        ),
        (
            json!({"bots":[bot(".openmausbot/bot_1", &"x".repeat(201))],"truncated":false}),
            None,
        ),
        (json!({"bots":[good, good],"truncated":false}), None),
        (
            json!({"bots":[[".openmausbot/bot_1", "x"]],"truncated":false}),
            None,
        ),
        (
            json!({"bots":[{"folder":".openmausbot/bot_1","name":"x","soul":"x"}],"truncated":false}),
            None,
        ),
        (json!({"bots":[good]}), None),
        (json!({"bots":many,"truncated":true}), None),
        // Only a refusal of the call means that there are none.
        (json!({}), Some("invalid OpenMausBot data")),
    ] {
        let (response, ()) = tokio::join!(change(addr, &device.key, &route, discover), async {
            let (id, _, _) = link.task().await;
            link.file_result(id, br#"{"folders":[],"truncated":false}"#, None)
                .await;
            let (id, _, _) = link.task().await;
            link.file_result(id, data.to_string().as_bytes(), error)
                .await;
        });
        assert_eq!(response, unavailable, "{data}");
    }

    let (response, ()) = tokio::join!(change(addr, &device.key, &route, discover), async {
        let (id, _, _) = link.task().await;
        link.file_result(id, br#"{"folders":[],"truncated":false}"#, None)
            .await;
        link.task().await;
        drop(link);
    });
    assert_eq!(response, unavailable, "a lost link is not an older node");
    harness.finish().await;
}

#[tokio::test]
async fn bot_import_reads_only_the_files_of_one_openmausbot() {
    const FOLDER: &str = ".openmausbot/bot_1";
    let (harness, _) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    let route = format!("/api/nodes/{}/bot-import", node.id);
    nodes::grant(&pool, node.id, FILES).await.expect("grant");
    let (mut link, _) = Node::connect(addr, &node.key, FILES).await;
    for folder in [
        ".openmausbot".to_owned(),
        ".openmausbot/".to_owned(),
        ".openmausbot/.".to_owned(),
        ".openmausbot/../x".to_owned(),
        ".openmausbot/x/y".to_owned(),
        ".openmausbot/a.b".to_owned(),
        ".openmausbot/봇".to_owned(),
        ".OpenMausBot/x".to_owned(),
        "x/.openmausbot".to_owned(),
        ".openmausbot-server".to_owned(),
        ".openmausbot-server/data/x".to_owned(),
        format!(".openmausbot/{}", "x".repeat(129)),
    ] {
        let body = json!({"folder":folder}).to_string();
        assert_eq!(
            change(addr, &device.key, &route, &body).await.0,
            400,
            "{folder}"
        );
    }

    let revision = format!("skills/.revisions/{}/SKILL.md", "0".repeat(64));
    let long = format!("skills/{}/SKILL.md", "x".repeat(65));
    let refused = [
        "bots.json",
        "config.json",
        "state.db",
        "history.jsonl",
        "sessions/1.jsonl",
        "IDENTITY.md",
        "soul.md",
        "workspace/SOUL.md",
        "../bot_2/MEMORY.md",
        "memory/../MEMORY.md",
        "memory/.hidden.md",
        "memory/.md",
        "memory/topic.txt",
        "memory/aux.md",
        "memory/threads/a.md",
        "memory/log/topic.md",
        "memory/log/2026-01-02-more.md",
        "memory/log/2026/01.md",
        "skills/SKILL.md",
        "skills/a/b/SKILL.md",
        "skills/Demo/SKILL.md",
        "skills/demo/README.md",
        "skills/secrets/SKILL.md",
        "skills/scripts/SKILL.md",
        &revision,
        &long,
    ];
    for path in refused {
        for history in [false, true] {
            let body = json!({"folder":FOLDER,"path":path,"history":history}).to_string();
            assert_eq!(
                change(addr, &device.key, &route, &body).await.0,
                400,
                "{path}"
            );
        }
        let list = json!({"folder":FOLDER,"history":true}).to_string();
        let manifest = json!({"files":[{"path":path,"size":1}]}).to_string();
        let (response, ()) = tokio::join!(change(addr, &device.key, &route, &list), async {
            let (id, _, _) = link.task().await;
            link.file_result(id, manifest.as_bytes(), None).await;
        });
        assert_eq!(response.0, 503, "{path}");
    }
    let snapshot =
        json!({"folder":FOLDER,"path":"state.db","history":true,"snapshot":SNAPSHOT}).to_string();
    assert_eq!(change(addr, &device.key, &route, &snapshot).await.0, 400);

    let allowed = [
        "SOUL.md",
        "MEMORY.md",
        "memory/여행 plans.md",
        "memory/log/2026-01-02.md",
        "skills/demo-2/SKILL.md",
    ];
    for (folder, history) in [(FOLDER, false), (".openmausbot-server/bot-2", true)] {
        let list = json!({"folder":folder,"history":history}).to_string();
        let files: Vec<_> = allowed
            .iter()
            .map(|path| json!({"path":path,"size":10_485_760}))
            .collect();
        let manifest = json!({"files":files}).to_string();
        let (response, ()) = tokio::join!(change(addr, &device.key, &route, &list), async {
            let (id, name, args) = link.task().await;
            assert_eq!(name, "list_bot_import");
            assert_eq!(args, json!({"folder":folder,"history":history}));
            link.file_result(id, manifest.as_bytes(), None).await;
        });
        assert_eq!(response, (200, manifest));
        for path in allowed {
            let body = json!({"folder":folder,"path":path,"history":history}).to_string();
            let (response, ()) = tokio::join!(change(addr, &device.key, &route, &body), async {
                let (id, name, args) = link.task().await;
                assert_eq!(name, "read_bot_import_chunk");
                assert_eq!(
                    args,
                    json!({
                        "folder":folder, "path":path, "history":history,
                        "offset":0, "length":524288
                    })
                );
                link.file_result(id, b"hello", None).await;
            });
            assert_eq!(response, (200, "hello".to_owned()));
        }
    }
    // The wider notes are OpenMausBot's alone.
    for path in ["memory/topic.md", "memory/log/2026-01-02.md"] {
        let body = json!({"folder":".openclaw","path":path}).to_string();
        assert_eq!(
            change(addr, &device.key, &route, &body).await.0,
            400,
            "{path}"
        );
    }
    drop(link);
    harness.finish().await;
}

#[tokio::test]
async fn bot_import_discovery_rejects_mixed_requests_and_untrusted_folder_lists() {
    let (harness, _) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    let route = format!("/api/nodes/{}/bot-import", node.id);
    nodes::grant(&pool, node.id, FILES).await.expect("grant");
    for body in [
        r#"{"discover":false}"#,
        r#"{"discover":1}"#,
        r#"{"discover":true,"folder":""}"#,
        r#"{"discover":false,"folder":"bot"}"#,
        r#"{"discover":true,"history":false}"#,
        r#"{"discover":true,"path":null}"#,
        r#"{"discover":true,"discover":true}"#,
    ] {
        assert_eq!(change(addr, &device.key, &route, body).await.0, 400);
    }
    let (mut link, _) = Node::connect(addr, &node.key, FILES).await;
    let many: Vec<_> = (0..129).map(|i| format!("bot{i}")).collect();
    for data in [
        json!([["bot"], false]),
        json!({"folders":["bot"]}),
        json!({"folders":[],"truncated":false,"files":[]}),
        json!({"folders":["",""],"truncated":false}),
        json!({"folders":["bot","a/b/c"],"truncated":false}),
        json!({"folders":[".ssh"],"truncated":false}),
        json!({"folders":[".hermes/sub"],"truncated":false}),
        json!({"folders":[".openmausbot"],"truncated":false}),
        json!({"folders":[".openmausbot/bot_1"],"truncated":false}),
        json!({"folders":["bot/.openclaw"],"truncated":false}),
        json!({"folders":["bot/Secrets"],"truncated":false}),
        json!({"folders":["../bot"],"truncated":false}),
        json!({"folders":["bot/"],"truncated":false}),
        json!({"folders":["bot\\file"],"truncated":false}),
        json!({"folders":["CON"],"truncated":false}),
        json!({"folders":many,"truncated":true}),
    ] {
        let (response, ()) = tokio::join!(
            change(addr, &device.key, &route, r#"{"discover":true}"#),
            async {
                let (id, _, _) = link.task().await;
                link.file_result(id, data.to_string().as_bytes(), None)
                    .await;
            }
        );
        assert_eq!(response, (503, r#"{"error":"unavailable"}"#.to_owned()));
    }
    drop(link);
    harness.finish().await;
}

#[tokio::test]
async fn bot_import_is_a_device_only_files_preview_on_one_live_link() {
    let (harness, _) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    let route = format!("/api/nodes/{}/bot-import", node.id);
    let list = r#"{"folder":".openclaw"}"#;
    let read = r#"{"folder":".openclaw","path":"workspace/SOUL.md"}"#;
    assert_eq!(change(addr, &node.key, &route, list).await.0, 403);
    assert_eq!(change(addr, &device.key, &route, list).await.0, 403);
    nodes::grant(&pool, node.id, FILES).await.expect("grant");
    assert_eq!(change(addr, &device.key, &route, list).await.0, 503);
    let (mut link, ready) = Node::connect(addr, &node.key, FILES).await;
    assert_eq!(ready, FILES);

    // An older node has no import tool. It may still speak read_file_chunk;
    // don't let that bypass the new file checks.
    let (response, ()) = tokio::join!(change(addr, &device.key, &route, list), async {
        let (id, name, _) = link.task().await;
        assert_eq!(name, "list_bot_import");
        link.refuse(id).await;
    });
    assert_eq!(response.0, 503);
    assert_eq!(change(addr, &device.key, &route, read).await.0, 503);

    let manifest = r#"{"files":[{"path":"workspace/SOUL.md","size":5}]}"#;
    let (response, ()) = tokio::join!(change(addr, &device.key, &route, list), async {
        let (id, name, args) = link.task().await;
        assert_eq!(name, "list_bot_import");
        assert_eq!(args, json!({"folder":".openclaw","history":false}));
        link.file_result(id, manifest.as_bytes(), None).await;
    });
    assert_eq!(response, (200, manifest.to_owned()));
    let auth = format!("Authorization: Bearer {}", device.key);
    let headers = [auth.as_str(), "Content-Type: application/json"];
    let (response, ()) = tokio::join!(
        request_with_body(addr, "POST", &route, &headers, read),
        async {
            let (id, name, args) = link.task().await;
            assert_eq!(name, "read_bot_import_chunk");
            assert_eq!(
                args,
                json!({
                    "folder":".openclaw", "path":"workspace/SOUL.md", "history":false,
                    "offset":0, "length":524288
                })
            );
            link.file_result(id, b"a\0b\r\n", None).await;
        }
    );
    assert!(response.is_rpc());
    assert_eq!(response.status, 200);
    assert_eq!(
        response.header("content-type"),
        Some("application/octet-stream")
    );
    assert_eq!(response.bytes, b"a\0b\r\n");

    let (response, ()) = tokio::join!(change(addr, &device.key, &route, read), async {
        let (id, _, _) = link.task().await;
        Auth::new(pool.clone())
            .revoke(device.id)
            .await
            .expect("revoke");
        link.file_result(id, b"hello", None).await;
    });
    assert_eq!(response, (401, r#"{"error":"unauthorized"}"#.to_owned()));
    drop(link);
    harness.finish().await;
}

#[tokio::test]
async fn bot_import_checks_both_sides_of_the_allowlist_and_refuses_active_journals() {
    let (harness, _) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    let route = format!("/api/nodes/{}/bot-import", node.id);
    nodes::grant(&pool, node.id, FILES).await.expect("grant");
    let (mut link, _) = Node::connect(addr, &node.key, FILES).await;
    for folder in [
        "/root",
        "x/../y",
        "x//y",
        "x\\y",
        ".ssh",
        "profiles/x",
        ".hermes/sub",
        ".openclaw/workspace",
        "x/.openmanus",
        ".OpenManus",
    ] {
        let body = json!({"folder":folder}).to_string();
        assert_eq!(change(addr, &device.key, &route, &body).await.0, 400);
    }
    for path in [
        "USER.md",
        "../SOUL.md",
        "skills/scripts/SKILL.md",
        "state.db",
        "agents/main/sessions/1.jsonl",
    ] {
        let body = json!({"folder":"", "path":path}).to_string();
        assert_eq!(change(addr, &device.key, &route, &body).await.0, 400);
    }
    for data in [
        r#"{"files":[{"path":"state.db","size":1}]}"#,
        r#"{"files":[{"path":"SOUL.md","size":10485761}]}"#,
        r#"{"files":[{"path":"MEMORY.md","size":1,"content":"private"}]}"#,
        r#"{"files":[{"path":"SOUL.md","size":1},{"path":"SOUL.md","size":2}]}"#,
    ] {
        let (response, ()) = tokio::join!(
            change(addr, &device.key, &route, r#"{"folder":""}"#),
            async {
                let (id, name, _) = link.task().await;
                assert_eq!(name, "list_bot_import");
                link.file_result(id, data.as_bytes(), None).await;
            }
        );
        assert_eq!(response, (503, r#"{"error":"unavailable"}"#.to_owned()));
    }
    let list = r#"{"folder":"","history":true}"#;
    let manifest = r#"{"files":[{"path":"state.db","size":67108864},{"path":"agents/main/sessions/1.jsonl","size":42}]}"#;
    let (response, ()) = tokio::join!(change(addr, &device.key, &route, list), async {
        let (id, _, args) = link.task().await;
        assert_eq!(args, json!({"folder":"","history":true}));
        link.file_result(id, manifest.as_bytes(), None).await;
    });
    assert_eq!(response, (200, manifest.to_owned()));
    for path in [
        "state.db-wal",
        "sessions/auth.json",
        "sessions/../config.json",
        "agents/main/sessions/secrets.jsonl",
    ] {
        let body = json!({"folder":"", "history":true, "path":path}).to_string();
        assert_eq!(change(addr, &device.key, &route, &body).await.0, 400);
    }
    for (folder, path, history) in [
        (".hermes", "state.db", false),
        (".openclaw", "agents/main/sessions/1.jsonl", false),
        (".openmanus", "skills/.hermes/SKILL.md", true),
        (".hermes", "config.yaml", true),
    ] {
        let body = json!({"folder":folder,"path":path,"history":history}).to_string();
        assert_eq!(change(addr, &device.key, &route, &body).await.0, 400);
    }
    for (folder, path, history) in [
        (".hermes", "state.db", true),
        (".openmanus", "app/prompt/manus.py", false),
        ("OpenManus", "app/prompt/manus.py", false),
        ("Exports/봇", "SOUL.md", false),
    ] {
        let body = json!({"folder":folder,"path":path,"history":history}).to_string();
        let (response, ()) = tokio::join!(change(addr, &device.key, &route, &body), async {
            let (id, name, args) = link.task().await;
            if folder.starts_with('.') {
                assert_eq!(name, "read_bot_import_chunk");
                assert_eq!(
                    args,
                    json!({
                        "folder":folder, "path":path, "history":history,
                        "offset":0, "length":524288
                    })
                );
            } else {
                assert_eq!(name, "read_file_chunk");
                assert_eq!(
                    args,
                    json!({"path":format!("{folder}/{path}"),"offset":0,"length":524288})
                );
            }
            link.file_result(id, b"hello", None).await;
        });
        assert_eq!(response, (200, "hello".to_owned()));
    }
    let read = r#"{"folder":"","history":true,"path":"state.db"}"#;
    let (response, ()) = tokio::join!(change(addr, &device.key, &route, read), async {
        let (id, name, args) = link.task().await;
        assert_eq!(name, "read_file_chunk");
        assert_eq!(args["path"], "state.db");
        link.file_result(id, &[], Some("state.db has an active journal"))
            .await;
    });
    assert_eq!(response, (409, r#"{"error":"conflict"}"#.to_owned()));
    drop(link);
    harness.finish().await;
}

const SNAPSHOT: &str = "0123456789abcdef0123456789abcdef";

#[tokio::test]
async fn bot_import_forwards_the_snapshot_on_every_chunk_even_for_visible_exports() {
    const CHUNK: usize = 512 * 1024;
    let (harness, _) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    let route = format!("/api/nodes/{}/bot-import", node.id);
    nodes::grant(&pool, node.id, FILES).await.expect("grant");
    let (mut link, _) = Node::connect(addr, &node.key, FILES).await;
    let data = "x".repeat(CHUNK + 1);
    for folder in [".hermes", "", "Exports/Hermes"] {
        let list = json!({"folder":folder,"history":true}).to_string();
        let manifest = format!(
            r#"{{"files":[{{"path":"state.db","size":{},"snapshot":"{SNAPSHOT}"}}]}}"#,
            data.len()
        );
        let (response, ()) = tokio::join!(change(addr, &device.key, &route, &list), async {
            let (id, name, args) = link.task().await;
            assert_eq!(name, "list_bot_import");
            assert_eq!(args, json!({"folder":folder,"history":true}));
            link.file_result(id, manifest.as_bytes(), None).await;
        });
        assert_eq!(response, (200, manifest));
        let read = json!({
            "folder":folder,"history":true,"path":"state.db","snapshot":SNAPSHOT
        })
        .to_string();
        let (response, ()) = tokio::join!(change(addr, &device.key, &route, &read), async {
            for (index, chunk) in data.as_bytes().chunks(CHUNK).enumerate() {
                let (id, name, args) = link.task().await;
                assert_eq!(name, "read_bot_import_chunk");
                assert_eq!(
                    args,
                    json!({
                        "folder":folder, "path":"state.db", "history":true,
                        "snapshot":SNAPSHOT, "offset":index * CHUNK, "length":CHUNK
                    })
                );
                link.file_chunk(id, chunk, data.len(), None).await;
            }
        });
        assert_eq!(response.0, 200);
        assert_eq!(response.1, data);
    }
    drop(link);
    harness.finish().await;
}

#[tokio::test]
async fn bot_import_rejects_invalid_snapshots_without_unlocking_reads() {
    let (harness, _) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    let route = format!("/api/nodes/{}/bot-import", node.id);
    nodes::grant(&pool, node.id, FILES).await.expect("grant");
    let (mut link, _) = Node::connect(addr, &node.key, FILES).await;
    let list = r#"{"folder":"","history":true}"#;
    let read = json!({"folder":"","history":true,"path":"state.db","snapshot":SNAPSHOT});
    for body in [
        json!({"discover":true,"snapshot":SNAPSHOT}),
        json!({"folder":"","history":true,"snapshot":SNAPSHOT}),
        json!({"folder":"","path":"state.db","snapshot":SNAPSHOT}),
        json!({"folder":"","history":false,"path":"state.db","snapshot":SNAPSHOT}),
        json!({"folder":"","history":true,"path":"SOUL.md","snapshot":SNAPSHOT}),
        json!({"folder":".ssh","history":true,"path":"state.db","snapshot":SNAPSHOT}),
    ] {
        assert_eq!(
            change(addr, &device.key, &route, &body.to_string()).await.0,
            400
        );
    }
    let mut entries = vec![
        json!(["state.db", 1, SNAPSHOT]),
        json!({"path":"SOUL.md","size":1,"snapshot":SNAPSHOT}),
        json!({"path":"state.db","size":67108865,"snapshot":SNAPSHOT}),
    ];
    for token in [
        Value::Null,
        json!(1),
        json!(""),
        json!(&SNAPSHOT[..31]),
        json!(format!("{SNAPSHOT}0")),
        json!(SNAPSHOT.to_uppercase()),
        json!("g".repeat(32)),
    ] {
        let mut body = read.clone();
        body["snapshot"] = token.clone();
        assert_eq!(
            change(addr, &device.key, &route, &body.to_string()).await.0,
            400
        );
        entries.push(json!({"path":"state.db","size":1,"snapshot":token}));
    }
    for entry in entries {
        let manifest = json!({"files":[entry]}).to_string();
        let (response, ()) = tokio::join!(change(addr, &device.key, &route, list), async {
            let (id, name, _) = link.task().await;
            assert_eq!(name, "list_bot_import");
            link.file_result(id, manifest.as_bytes(), None).await;
        });
        assert_eq!(response, (503, r#"{"error":"unavailable"}"#.to_owned()));
    }
    assert_eq!(
        change(addr, &device.key, &route, &read.to_string()).await.0,
        503
    );
    drop(link);
    harness.finish().await;
}

#[tokio::test]
async fn bot_import_exposes_only_fixed_preview_errors() {
    let (harness, _) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    let route = format!("/api/nodes/{}/bot-import", node.id);
    nodes::grant(&pool, node.id, FILES).await.expect("grant");
    let (mut link, _) = Node::connect(addr, &node.key, FILES).await;
    let list = r#"{"folder":".hermes","history":true}"#;
    for (message, status, code) in [
        ("invalid Hermes database", 422, "invalid_hermes_database"),
        ("state.db is larger than 8 GiB", 413, "payload_too_large"),
        ("state.db is larger than 64 MiB", 413, "payload_too_large"),
        ("file is larger than 10 MiB", 413, "payload_too_large"),
        ("bot import exceeds 4096 files", 413, "payload_too_large"),
        (
            "bot import exceeds 16384 directory entries",
            413,
            "payload_too_large",
        ),
        (
            "bot import manifest exceeds 512 KiB",
            413,
            "payload_too_large",
        ),
        ("state.db has an active journal", 409, "conflict"),
        (
            "invalid Hermes database: private details",
            503,
            "unavailable",
        ),
    ] {
        let (response, ()) = tokio::join!(change(addr, &device.key, &route, list), async {
            let (id, _, _) = link.task().await;
            link.file_result(id, &[], Some(message)).await;
        });
        assert_eq!(response, (status, json!({"error":code}).to_string()));
    }
    let manifest = json!({"files":[{"path":"state.db","size":1,"snapshot":SNAPSHOT}]});
    let (response, ()) = tokio::join!(change(addr, &device.key, &route, list), async {
        let (id, _, _) = link.task().await;
        link.file_result(id, manifest.to_string().as_bytes(), None)
            .await;
    });
    assert_eq!(response.0, 200);
    let read = json!({
        "folder":".hermes","history":true,"path":"state.db","snapshot":SNAPSHOT
    })
    .to_string();
    let (response, ()) = tokio::join!(change(addr, &device.key, &route, &read), async {
        let (id, _, _) = link.task().await;
        link.file_result(id, &[], Some("Hermes preview expired"))
            .await;
    });
    assert_eq!(response, (410, r#"{"error":"preview_expired"}"#.to_owned()));
    drop(link);
    harness.finish().await;
}

#[tokio::test]
async fn pending_nodes_link_without_scopes_until_approved_in_the_app() {
    let (harness, hub) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;

    let pending = format!(
        r#"[{{"id":{},"scopes":0,"effective":0,"online":false,"name":null,"hostname":null,"bot_ids":null}}]"#,
        node.id
    );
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
            effective: 0,
            online: true,
            name: None,
            hostname: None,
            bot_ids: None
        }]
    );
    assert_eq!(
        hub.execute(&pool, device.id, BOT, "/run echo hi").await,
        Err(Fault::Unavailable)
    );
    assert_eq!(
        hub.execute(&pool, device.id, BOT, &format!("/run@{} echo hi", node.id))
            .await,
        Err(Fault::Forbidden)
    );

    // Approval in the app closes the link so the node re-authenticates.
    let target = format!("/api/nodes/{}/scopes", node.id);
    let approved = format!(
        r#"{{"id":{},"scopes":3,"effective":0,"online":true,"name":null,"hostname":null,"bot_ids":null}}"#,
        node.id
    );
    assert_eq!(
        change(addr, &device.key, &target, r#"{"scopes":3}"#).await,
        (200, approved)
    );
    link.closed(AGAIN).await;
    let (mut link, ready) = Node::connect(addr, &node.key, SHELL | SCREEN).await;
    assert_eq!(ready, SHELL, "granted ∩ offered");
    let listed = hub.nodes(&pool).await.expect("list nodes").remove(0);
    assert_eq!((listed.scopes, listed.effective), (SHELL | FILES, SHELL));

    let task = tokio::spawn({
        let (hub, pool) = (hub.clone(), pool.clone());
        async move { hub.execute(&pool, device.id, BOT, "/run echo ok").await }
    });
    let (id, name, arguments) = link.task().await;
    assert_eq!(name, "shell");
    assert_eq!(arguments, serde_json::json!({ "command": "echo ok" }));
    link.answer(id, "ok\n", false).await;
    assert_eq!(task.await.expect("task"), Ok("ok\n".to_owned()));

    // Granted, but not offered by the node.
    assert_eq!(
        hub.execute(&pool, device.id, BOT, &format!("/read@{} a.txt", node.id))
            .await,
        Err(Fault::Forbidden)
    );
    assert_eq!(
        hub.execute(&pool, device.id, BOT, "/read a.txt").await,
        Err(Fault::Unavailable)
    );

    // Withdrawing every scope closes the link again.
    assert_eq!(
        change(addr, &device.key, &target, r#"{"scopes":0}"#)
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
        (
            r#"/computer {"type":"key","pid":42,"window_id":7,"key":"enter"}"#,
            "computer",
            serde_json::json!({
                "action": { "type": "key", "pid": 42, "window_id": 7, "key": "enter" },
            }),
        ),
    ];
    for (text, tool, expected) in cases {
        let task = tokio::spawn({
            let (hub, pool, text) = (hub.clone(), pool.clone(), text.to_owned());
            async move { hub.execute(&pool, device.id, BOT, &text).await }
        });
        let (id, name, arguments) = link.task().await;
        assert_eq!((name.as_str(), &arguments), (tool, &expected));
        link.answer(id, "denied", true).await;
        assert_eq!(task.await.expect("task"), Ok("error: denied".to_owned()));
    }

    for bad in [
        "hello",
        "/computer [1]",
        "/computer {not json",
        r#"/computer {"type":"key","pid":42,"key":"enter"}"#,
        r#"/computer {"type":"move","pid":42,"window_id":7,"x":1,"y":2}"#,
    ] {
        assert_eq!(
            hub.execute(&pool, device.id, BOT, bad).await,
            Err(Fault::Invalid),
            "{bad}"
        );
    }
    assert_eq!(
        hub.execute(&pool, node.id, BOT, "/run ls").await,
        Err(Fault::Forbidden),
        "a node cannot invoke actions"
    );

    // A malformed reply and a reply to another ID fail the task.
    let task = tokio::spawn({
        let (hub, pool) = (hub.clone(), pool.clone());
        async move { hub.execute(&pool, device.id, BOT, "/run ls").await }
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
        async move { hub.execute(&pool, device.id, BOT, "/run sleep 5").await }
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
        hub.execute(&pool, device.id, BOT, "/run ls").await,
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
        hub.execute(&pool, device.id, BOT, "/run ls").await,
        Err(Fault::Conflict)
    );

    let task = tokio::spawn({
        let (hub, pool, text) = (hub.clone(), pool.clone(), format!("/run@{} ls", second.id));
        async move { hub.execute(&pool, device.id, BOT, &text).await }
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
            effective: SHELL,
            online: true,
            name: None,
            hostname: None,
            bot_ids: None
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

const FIREFOX_ON_LINUX: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0";

#[tokio::test]
async fn node_links_record_the_latest_address_and_leave_with_revocation() {
    let harness = Harness::behind_proxy().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let auth = Auth::new(pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    nodes::grant(&pool, node.id, SHELL).await.expect("grant");
    let paired = auth.devices().await.expect("list devices");
    // Documentation addresses (RFC 5737, RFC 3849).
    let lan = IpAddr::from([198, 51, 100, 8]);
    let v6 = IpAddr::from([0x2001, 0xdb8, 0, 0, 0, 0, 0, 0x20]);

    // A refused link records nothing.
    let mut refused = Node::open_from(addr, lan).await;
    refused
        .send(Frame {
            kind: "auth".to_owned(),
            text: device.key.clone(),
            ..Frame::default()
        })
        .await;
    refused.closed(POLICY).await;
    assert_eq!(auth.devices().await.expect("list devices"), paired);

    // An authenticated link records the forwarded address and when, before
    // `ready`, and never a client for a node.
    let before = support::database_millis(&pool).await;
    let (link, scopes) = Node::open_from(addr, v6)
        .await
        .authenticate(&node.key, SHELL)
        .await;
    let after = support::database_millis(&pool).await;
    assert_eq!(scopes, SHELL);
    let listed = auth.devices().await.expect("list devices");
    let at = listed[1].last_connected_at.expect("connection time");
    assert!((before..=after).contains(&at), "{listed:?}");
    assert_eq!(
        listed,
        [
            paired[0].clone(),
            DeviceInfo {
                last_ip: Some(v6),
                client: None,
                last_connected_at: Some(at),
                ..paired[1].clone()
            }
        ]
    );

    // Revoking the node closes its link and removes it with its grant.
    auth.revoke(node.id).await.expect("revoke");
    link.closed(POLICY).await;
    assert_eq!(
        auth.devices().await.expect("list devices"),
        [paired[0].clone()]
    );
    let grants: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.node_grants")
        .fetch_one(&pool)
        .await
        .expect("count grants");
    assert_eq!(grants, 0);
    harness.finish().await;
}

/// A linked node needs a grant like any other, and its live link ends with
/// the revocation of its device.
#[tokio::test]
async fn linked_nodes_start_pending_and_leave_with_their_device() {
    let (harness, hub) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let auth = Auth::new(pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let other = pair(&pool, Kind::Device, 2).await;
    let token = auth
        .invite_linked_node(device.id)
        .await
        .expect("invite the linked node");
    let node = auth
        .redeem(&token, Kind::Node, IpAddr::from([127, 0, 0, 3]))
        .await
        .expect("pair the linked node");

    let (link, scopes) = Node::connect(addr, &node.key, FILES).await;
    assert_eq!(scopes, 0);
    assert_eq!(
        hub.allowed(&pool, node.id, FILES).await,
        Err(Fault::Forbidden)
    );

    // The device's grant reaches only the bots it names.
    support::create_bot(addr, &device.key, "Builder").await;
    let bearer = format!("Authorization: Bearer {}", device.key);
    let bots = request(addr, "GET", "/api/bots", &[&bearer]).await;
    let bots: Value = serde_json::from_str(&bots.body).expect("JSON list");
    let bot = bots[0]["id"].as_i64().expect("bot ID");
    let target = format!("/api/nodes/{}/scopes", node.id);
    let grant = json!({ "scopes": FILES, "bot_ids": [bot] }).to_string();
    let (status, granted) = change(addr, &device.key, &target, &grant).await;
    assert_eq!(status, 200, "{granted}");
    let granted: Value = serde_json::from_str(&granted).expect("JSON node");
    assert_eq!(granted["scopes"], FILES, "{granted}");
    assert_eq!(granted["bot_ids"], json!([bot]), "{granted}");
    link.closed(AGAIN).await;
    let (link, scopes) = Node::connect(addr, &node.key, FILES).await;
    assert_eq!(scopes, FILES);

    auth.revoke(device.id).await.expect("revoke the device");
    link.closed(POLICY).await;
    assert_eq!(
        hub.allowed(&pool, node.id, FILES).await,
        Err(Fault::Invalid)
    );
    assert_eq!(list(addr, &other.key).await, (200, "[]".to_owned()));
    let grants: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.node_grants")
        .fetch_one(&pool)
        .await
        .expect("count grants");
    assert_eq!(grants, 0);
    harness.finish().await;
}

/// The name and host name of the only listed node.
async fn names(hub: &Hub, pool: &PgPool) -> (Option<String>, Option<String>) {
    let mut nodes = hub.nodes(pool).await.expect("list nodes");
    assert_eq!(nodes.len(), 1, "{nodes:?}");
    let node = nodes.remove(0);
    (node.name, node.hostname)
}

#[tokio::test]
async fn nodes_report_their_host_name_and_keep_the_users_name() {
    let (harness, hub) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    let target = format!("/api/nodes/{}/name", node.id);
    let some = |name: &str| Some(name.to_owned());

    // The engine says it takes a host name, and gets it with the key only.
    let (ws, response) = connect_async(format!("ws://{addr}/node"))
        .await
        .expect("upgrade accepted");
    assert!(response.headers().contains_key(HOSTNAME_HEADER));
    assert!(response.headers().contains_key(MCP_HEADER));
    assert_eq!(response.headers()["x-croffle-node-update"], "1");
    assert_eq!(names(&hub, &pool).await, (None, None));
    let (first, _) = Node(ws)
        .authenticate_as(&node.key, SHELL, "studio-mac.local")
        .await;
    assert_eq!(names(&hub, &pool).await, (None, some("studio-mac.local")));

    // A name is trimmed, needs no reconnect, and leaves the rest alone.
    let named = format!(
        r#"{{"id":{},"scopes":0,"effective":0,"online":true,"name":"거실 맥","hostname":"studio-mac.local","bot_ids":null}}"#,
        node.id
    );
    assert_eq!(
        change(addr, &device.key, &target, r#"{"name":"  거실 맥 "}"#).await,
        (200, named)
    );

    // Neither a new host name, one no longer sent, nor a grant changes it.
    let (second, _) = Node::open(addr)
        .await
        .authenticate_as(&node.key, SHELL, "studio-2.example.com")
        .await;
    first.closed(POLICY).await;
    assert_eq!(
        names(&hub, &pool).await,
        (some("거실 맥"), some("studio-2.example.com"))
    );
    let scopes = format!("/api/nodes/{}/scopes", node.id);
    let granted = change(addr, &device.key, &scopes, r#"{"scopes":1}"#).await;
    assert_eq!(granted.0, 200);
    assert!(granted.1.contains(r#""name":"거실 맥""#), "{}", granted.1);
    second.closed(AGAIN).await;
    let (third, ready) = Node::connect(addr, &node.key, SHELL).await;
    assert_eq!(ready, SHELL);
    assert_eq!(names(&hub, &pool).await, (some("거실 맥"), None));

    // The longest name fits; bad ones change nothing.
    let longest = "가".repeat(nodes::MAX_NAME_CHARS);
    let body = serde_json::json!({ "name": longest }).to_string();
    assert_eq!(change(addr, &device.key, &target, &body).await.0, 200);
    let too_long = format!(r#"{{"name":"{longest}가"}}"#);
    let of_device = format!("/api/nodes/{}/name", device.id);
    for (key, target, body, status) in [
        (&device.key, &target, too_long.as_str(), 400),
        (&device.key, &target, r#"{"name":"  "}"#, 400),
        (&device.key, &target, r#"{"name":"a\nb"}"#, 400),
        (&device.key, &target, "{}", 400),
        (&device.key, &target, r#"{"name":"a","x":1}"#, 400),
        (&device.key, &of_device, r#"{"name":"a"}"#, 400),
        (&node.key, &target, r#"{"name":"a"}"#, 403),
    ] {
        assert_eq!(
            change(addr, key, target, body).await.0,
            status,
            "{target} {body}"
        );
    }
    assert_eq!(names(&hub, &pool).await, (Some(longest), None));

    // Clearing the name brings the host name back.
    let (_fourth, _) = Node::open(addr)
        .await
        .authenticate_as(&node.key, SHELL, "studio-mac.local")
        .await;
    third.closed(POLICY).await;
    assert_eq!(
        change(addr, &device.key, &target, r#"{"name":null}"#)
            .await
            .0,
        200
    );
    assert_eq!(names(&hub, &pool).await, (None, some("studio-mac.local")));
    let listed = Auth::new(pool.clone()).devices().await.expect("devices");
    assert_eq!(listed[1].hostname, some("studio-mac.local"));
    assert_eq!((&listed[1].name, &listed[0].hostname), (&None, &None));
    harness.finish().await;
}

/// The `mcp` scope comes with no other grant, reaches only nodes that offer
/// it, and stays out of sight of apps that do not know it.
#[tokio::test]
async fn mcp_is_granted_apart_and_hidden_from_older_apps() {
    let (harness, _hub) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    let scopes = format!("/api/nodes/{}/scopes", node.id);
    let name = format!("/api/nodes/{}/name", node.id);

    // Every other scope does not include it.
    nodes::grant(&pool, node.id, ALL & !MCP)
        .await
        .expect("grant");
    let (link, ready) = Node::connect(addr, &node.key, ALL).await;
    assert_eq!(ready, ALL & !MCP);
    let granted = aware(addr, &device.key, &scopes, Some(r#"{"scopes":17}"#)).await;
    assert_eq!(granted["scopes"], SHELL | MCP);
    assert_eq!(granted["supported"], ALL);
    link.closed(AGAIN).await;

    // A node that does not offer it never hears of it.
    let (link, ready) = Node::connect(addr, &node.key, SHELL | FILES).await;
    assert_eq!(ready, SHELL);
    let listed = aware(addr, &device.key, "/api/nodes", None).await;
    assert_eq!(listed[0]["scopes"], SHELL | MCP);
    assert_eq!(listed[0]["effective"], SHELL);
    assert_eq!(listed[0]["supported"], ALL);

    // An older app sees neither the scope nor `supported`.
    let older = |scopes: u32, effective: u32, online: bool| {
        format!(
            r#"{{"id":{},"scopes":{scopes},"effective":{effective},"online":{online},"name":null,"hostname":null,"bot_ids":null}}"#,
            node.id
        )
    };
    assert_eq!(
        list(addr, &device.key).await,
        (200, format!("[{}]", older(SHELL, SHELL, true)))
    );
    assert_eq!(
        change(addr, &device.key, &name, r#"{"name":null}"#).await,
        (200, older(SHELL, SHELL, true))
    );
    let renamed = aware(addr, &device.key, &name, Some(r#"{"name":null}"#)).await;
    assert_eq!(renamed["scopes"], SHELL | MCP);
    assert_eq!(renamed["supported"], ALL);

    // It cannot withdraw by accident what it does not show; an app that
    // shows it can, and so does withdrawing everything.
    assert_eq!(
        change(addr, &device.key, &scopes, r#"{"scopes":3}"#).await,
        (200, older(SHELL | FILES, SHELL, true))
    );
    link.closed(AGAIN).await;
    let stored = async || aware(addr, &device.key, "/api/nodes", None).await[0]["scopes"].clone();
    assert_eq!(stored().await, SHELL | FILES | MCP);
    aware(addr, &device.key, &scopes, Some(r#"{"scopes":3}"#)).await;
    assert_eq!(stored().await, SHELL | FILES);
    aware(addr, &device.key, &scopes, Some(r#"{"scopes":16}"#)).await;
    assert_eq!(stored().await, MCP);
    assert_eq!(
        change(addr, &device.key, &scopes, r#"{"scopes":0}"#).await,
        (200, older(0, 0, false))
    );
    assert_eq!(stored().await, 0);
    harness.finish().await;
}

#[tokio::test]
async fn grants_and_links_refuse_bad_input() {
    let (harness, _hub) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;

    for (node_id, scopes) in [
        (node.id, ALL + 1),
        (device.id, 1),
        (node.id + 100, 1),
        (0, 1),
    ] {
        assert_eq!(
            nodes::grant(&pool, node_id, scopes).await,
            Err(Fault::Invalid)
        );
    }
    let target = format!("/api/nodes/{}/scopes", node.id);
    for (key, target, body, status) in [
        (&device.key, target.as_str(), r#"{"scopes":32}"#, 400),
        (&device.key, target.as_str(), r#"{"scopes":-1}"#, 400),
        (&device.key, target.as_str(), r#"{"scopes":1,"x":1}"#, 400),
        (
            &device.key,
            "/api/nodes/9223372036854775807/scopes",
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
            change(addr, key, target, body).await.0,
            status,
            "{target} {body}"
        );
    }
    // An out-of-range URL cannot name a structured RPC target; the retired
    // HTTP path stays absent rather than becoming a domain validation call.
    support::raw_request_with_body(
        addr,
        "POST",
        "/api/nodes/99999999999999999999/scopes",
        &[
            &format!("Authorization: Bearer {}", device.key),
            "Content-Type: application/json",
        ],
        r#"{"scopes":1}"#,
    )
    .await
    .assert_json(404, r#"{"error":"not_found"}"#);
    let pending = format!(
        r#"[{{"id":{},"scopes":0,"effective":0,"online":false,"name":null,"hostname":null,"bot_ids":null}}]"#,
        node.id
    );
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

/// Adds `count` bots; answers their IDs in ascending order.
async fn add_bots(pool: &PgPool, device: i64, count: i32) -> Vec<i64> {
    let mut bots: Vec<i64> = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) \
         SELECT 'bot ' || n, $1 FROM generate_series(1, $2) n RETURNING id",
    )
    .bind(device)
    .bind(count)
    .fetch_all(pool)
    .await
    .expect("add bots");
    bots.sort_unstable();
    bots
}

/// A node serves every bot (`null`) until a device lists some. The list is
/// saved with the scopes or not at all, belongs to its node alone, and
/// outlives every change that does not name it.
#[tokio::test]
async fn a_nodes_bots_are_saved_with_its_scopes_and_kept_when_left_out() {
    let (harness, _hub) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    let pending = pair(&pool, Kind::Node, 3).await;
    // One more than a node may list.
    let bots = add_bots(&pool, device.id, 129).await;
    let target = format!("/api/nodes/{}/scopes", node.id);
    let save = async |body: Value| {
        let answer = aware(addr, &device.key, &target, Some(&body.to_string())).await;
        (answer["scopes"].clone(), answer["bot_ids"].clone())
    };
    // Scopes and bots of both nodes; a missing `bot_ids` is no `null`.
    let stored = async || {
        let nodes = aware(addr, &device.key, "/api/nodes", None).await;
        [0usize, 1].map(|index| {
            let node = nodes[index].as_object().expect("a node");
            (node["scopes"].clone(), node["bot_ids"].clone())
        })
    };
    let untouched = (json!(0), Value::Null);

    // A grant that names no bots, such as every one from before, is for all.
    nodes::grant(&pool, node.id, SHELL).await.expect("grant");
    assert_eq!(
        stored().await,
        [(json!(SHELL), Value::Null), untouched.clone()]
    );

    let chosen = json!([bots[0], bots[2]]);
    assert_eq!(
        save(json!({ "scopes": SHELL | MCP, "bot_ids": [bots[2], bots[0]] })).await,
        (json!(SHELL | MCP), chosen.clone())
    );

    // Neither other scopes, withdrawing them, an older app, the operator's
    // command, nor a new name touches the list.
    for scopes in [FILES, 0, SHELL] {
        assert_eq!(
            save(json!({ "scopes": scopes })).await,
            (json!(scopes), chosen.clone())
        );
    }
    // An app that names no scopes it knows still reads the list.
    let (status, answer) = change(addr, &device.key, &target, r#"{"scopes":3}"#).await;
    assert_eq!(status, 200);
    let answer: Value = serde_json::from_str(&answer).expect("answer is JSON");
    assert_eq!(answer["bot_ids"], chosen);
    let (status, listed) = list(addr, &device.key).await;
    assert_eq!(status, 200);
    let listed: Value = serde_json::from_str(&listed).expect("answer is JSON");
    assert_eq!(listed[0]["bot_ids"], chosen);
    assert_eq!(listed[1].get("bot_ids"), Some(&Value::Null));
    nodes::grant(&pool, node.id, SCREEN).await.expect("grant");
    let name = format!("/api/nodes/{}/name", node.id);
    let named = aware(addr, &device.key, &name, Some(r#"{"name":"Studio"}"#)).await;
    assert_eq!(named["bot_ids"], chosen);
    let kept = [(json!(SCREEN), chosen), untouched.clone()];
    assert_eq!(stored().await, kept);

    // A refused list leaves the scopes beside it unwritten too.
    let of_pending = format!("/api/nodes/{}/scopes", pending.id);
    for bad in [
        json!([bots[0], bots[0]]),
        json!([bots[0], 0]),
        json!([-1]),
        json!([bots[0], bots[128] + 1000]),
        json!(bots),
        json!([bots[0].to_string()]),
        json!([null]),
        json!(bots[0]),
    ] {
        let body = json!({ "scopes": SHELL, "bot_ids": bad }).to_string();
        for target in [&target, &of_pending] {
            assert_eq!(
                change(addr, &device.key, target, &body).await.0,
                400,
                "{target} {body}"
            );
        }
    }
    let good = json!({ "scopes": 32, "bot_ids": [bots[1]] }).to_string();
    assert_eq!(change(addr, &device.key, &target, &good).await.0, 400);
    assert_eq!(stored().await, kept);

    // The longest list fits; none and every bot are different answers.
    for list in [json!(bots[..128]), json!([]), Value::Null] {
        assert_eq!(
            save(json!({ "scopes": SHELL, "bot_ids": list })).await,
            (json!(SHELL), list.clone())
        );
        assert_eq!(
            stored().await,
            [(json!(SHELL), list), untouched.clone()],
            "the other node keeps its own"
        );
    }
    harness.finish().await;
}

/// Only a change of scopes should break the link, never a bot edit or an
/// edit refused because another device changed access during review.
#[tokio::test]
async fn guarded_grants_keep_in_flight_work_and_refuse_stale_access() {
    let (harness, hub) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    let bots = add_bots(&pool, device.id, 2).await;
    let target = format!("/api/nodes/{}/scopes", node.id);
    let auth = format!("Authorization: Bearer {}", device.key);
    let headers = [
        auth.as_str(),
        "Content-Type: application/json",
        "X-Croffle-Scopes: 31",
    ];
    let edit = async |scopes: u32, ids: Value, expected: &Value| {
        let body = json!({ "scopes": scopes, "bot_ids": ids, "expected": expected });
        request_with_body(addr, "POST", &target, &headers, &body.to_string()).await
    };
    let pending = json!({ "scopes": 0, "bot_ids": [] });
    let granted = SHELL | MCP;
    let all = json!({ "scopes": granted, "bot_ids": null });
    let chosen = json!({ "scopes": granted, "bot_ids": [bots[0]] });

    // A nonzero expectation must not insert a missing grant.
    assert_eq!(edit(granted, json!([]), &all).await.status, 403);
    assert_eq!(edit(granted, Value::Null, &pending).await.status, 200);
    let (mut link, ready) = Node::connect(addr, &node.key, SHELL).await;
    assert_eq!(ready, SHELL);
    let (answer, ()) = tokio::join!(
        hub.execute(&pool, device.id, bots[0], "/run echo live"),
        async {
            let (id, ..) = link.task().await;
            assert_eq!(edit(granted, json!([bots[0]]), &all).await.status, 200);
            // Stale bots, a missing MCP bit, or a pending review cannot
            // replace the new grant or disconnect the active task.
            let masked = json!({ "scopes": SHELL, "bot_ids": [bots[0]] });
            for stale in [&all, &masked, &pending] {
                assert_eq!(edit(FILES, json!([]), stale).await.status, 403);
            }
            link.answer(id, "live", false).await;
        }
    );
    assert_eq!(answer, Ok("live".to_owned()));
    let denied = format!("/run@{} echo denied", node.id);
    assert_eq!(
        hub.execute(&pool, device.id, bots[1], &denied).await,
        Err(Fault::Forbidden)
    );

    // Withdrawal retains the stored bots, but the desktop reviews a
    // pending node as having none. Only that review can grant access again.
    nodes::grant(&pool, node.id, 0).await.expect("withdraw");
    assert_eq!(edit(granted, Value::Null, &chosen).await.status, 403);
    let listed = aware(addr, &device.key, "/api/nodes", None).await;
    assert_eq!(listed[0]["scopes"], 0);
    assert_eq!(listed[0]["bot_ids"], chosen["bot_ids"]);
    assert_eq!(edit(FILES, json!([]), &pending).await.status, 200);
    link.closed(AGAIN).await;
    harness.finish().await;
}

#[tokio::test]
async fn guarded_grants_require_complete_reviews_and_only_one_writer_wins() {
    let (harness, _) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let node = pair(&pool, Kind::Node, 2).await;
    let target = format!("/api/nodes/{}/scopes", node.id);
    let post = async |body: &str| change(addr, &device.key, &target, body).await.0;
    sqlx::query("ALTER TABLE croffle.bot_records ALTER COLUMN id RESTART WITH 1000000000000000000")
        .execute(&pool)
        .await
        .expect("use full-width bot IDs");
    let bots = add_bots(&pool, device.id, 129).await;
    let first = bots[0];
    nodes::grant(&pool, node.id, SHELL).await.expect("grant");
    for bad in [
        r#"{"scopes":2,"expected":{"scopes":1,"bot_ids":null}}"#,
        r#"{"scopes":2,"bot_ids":[],"expected":null}"#,
        r#"{"scopes":2,"bot_ids":[],"expected":[1,null]}"#,
        r#"{"scopes":2,"bot_ids":[],"expected":{"scopes":1}}"#,
        r#"{"scopes":2,"bot_ids":[],"expected":{"scopes":32,"bot_ids":null}}"#,
        r#"{"scopes":2,"bot_ids":[],"expected":{"scopes":1,"bot_ids":null,"x":1}}"#,
        r#"{"scopes":2,"bot_ids":[],"expected":{"scopes":1,"bot_ids":null,"bot_ids":[]}}"#,
    ] {
        assert_eq!(post(bad).await, 400, "{bad}");
    }
    for bad in [json!([first, first]), json!([0]), json!(bots)] {
        let body = json!({
            "scopes": FILES, "bot_ids": [],
            "expected": { "scopes": SHELL, "bot_ids": bad },
        });
        assert_eq!(post(&body.to_string()).await, 400);
    }

    // Two maximum-length lists fit. Reordering the reviewed bots does
    // not change the set, but replacing one of them invalidates the review.
    let original = json!({
        "scopes": SHELL, "bot_ids": bots[..128],
        "expected": { "scopes": SHELL, "bot_ids": null },
    });
    assert_eq!(post(&original.to_string()).await, 200);
    let reversed: Vec<_> = bots[..128].iter().rev().collect();
    let expected = json!({ "scopes": SHELL, "bot_ids": reversed });
    let proposal =
        |ids: Value| json!({ "scopes": SHELL, "bot_ids": ids, "expected": expected }).to_string();
    let replace = proposal(json!(bots[1..]));
    let clear = proposal(json!([]));
    let result = tokio::join!(post(&replace), post(&clear));
    let winner = match result {
        (200, 403) => json!(bots[1..]),
        (403, 200) => json!([]),
        other => panic!("expected exactly one change, got {other:?}"),
    };
    let listed = aware(addr, &device.key, "/api/nodes", None).await;
    assert_eq!(listed[0]["bot_ids"], winner);
    harness.finish().await;
}

/// A typed action runs as the bot of its chat: the nodes of other bots
/// neither take it nor make its choice ambiguous. A new list applies to the
/// next action over the same link, and never to the device's own access.
#[tokio::test]
async fn typed_actions_reach_only_the_nodes_of_their_bot() {
    let (harness, hub) = start().await;
    let (addr, pool) = (harness.addr(), harness.pool.clone());
    let device = pair(&pool, Kind::Device, 1).await;
    let first = pair(&pool, Kind::Node, 2).await;
    let second = pair(&pool, Kind::Node, 3).await;
    let bots = add_bots(&pool, device.id, 2).await;
    for node in [&first, &second] {
        nodes::grant(&pool, node.id, SHELL).await.expect("grant");
    }
    let (mut one, _) = Node::connect(addr, &first.key, SHELL).await;
    let (mut two, _) = Node::connect(addr, &second.key, SHELL).await;
    let assign = async |node: i64, bots: Value| {
        let target = format!("/api/nodes/{node}/scopes");
        let body = json!({ "scopes": SHELL, "bot_ids": bots }).to_string();
        aware(addr, &device.key, &target, Some(&body)).await;
    };
    let run = async |bot: i64, text: &str| hub.execute(&pool, device.id, bot, text).await;

    assign(first.id, json!([bots[0]])).await;
    assign(second.id, json!([bots[1]])).await;
    for (bot, link, foreign) in [
        (bots[0], &mut one, second.id),
        (bots[1], &mut two, first.id),
    ] {
        assert_eq!(
            run(bot, &format!("/run@{foreign} echo foreign")).await,
            Err(Fault::Forbidden)
        );
        let (answer, ()) = tokio::join!(run(bot, "/run echo own"), async {
            // The first task of this link: nothing foreign came before.
            let (id, _, arguments) = link.task().await;
            assert_eq!(arguments, json!({ "command": "echo own" }));
            link.answer(id, "own", false).await;
        });
        assert_eq!(answer, Ok("own".to_owned()));
    }

    // Only nodes the bot may use count towards a conflict.
    assign(second.id, Value::Null).await;
    assert_eq!(run(bots[0], "/run ls").await, Err(Fault::Conflict));
    let (answer, ()) = tokio::join!(run(bots[1], "/run echo only"), async {
        let (id, _, arguments) = two.task().await;
        assert_eq!(arguments, json!({ "command": "echo only" }));
        two.answer(id, "only", false).await;
    });
    assert_eq!(answer, Ok("only".to_owned()));

    // Without any node left the action is refused, not sent elsewhere.
    for node in [&first, &second] {
        assign(node.id, json!([])).await;
        assert_eq!(hub.allowed(&pool, node.id, SHELL).await, Ok(()));
    }
    for bot in bots {
        assert_eq!(run(bot, "/run ls").await, Err(Fault::Unavailable));
    }
    harness.finish().await;
}
