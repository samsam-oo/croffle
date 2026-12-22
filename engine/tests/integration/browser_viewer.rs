//! Browser views at `GET /api/nodes/{id}/browser/{bot}` through a mock node:
//! frames, who may act when, release on disconnect, and who may watch.

use std::future::ready;

use croffle_engine::Fault;
use croffle_engine::http::{AppState, router};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::node_wire::BROWSER;
use croffle_engine::nodes::{Hub, ToolOutput};
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use super::*;
use crate::support::{TestDb, TestServer, request};

/// Start of image, a marker, end of image.
const JPEG: [u8; 6] = [0xff, 0xd8, 0xff, 0xe0, 0xff, 0xd9];
/// Long enough for a message that must not come.
const QUIET: Duration = Duration::from_millis(300);

/// A served engine with a device, a bot, and a node granted the browser.
struct Setup {
    harness: Harness,
    hub: Hub,
    device: Credentials,
    node: Credentials,
    bot: i64,
}

impl Setup {
    async fn start() -> Self {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        croffle_engine::db::migrate(&pool)
            .await
            .expect("migrate test database");
        let state = AppState::new(pool.clone());
        let hub = state.nodes().clone();
        let server = TestServer::serve(router(state), IngressPolicy::default()).await;
        let harness = Harness { db, pool, server };
        let (_, device, node) = setup(&harness, BROWSER).await;
        // Listing the bots creates the default one.
        let bots = request(
            harness.addr(),
            "GET",
            "/api/bots",
            &[&format!("Authorization: Bearer {}", device.key)],
        )
        .await;
        let bots: Value = serde_json::from_str(&bots.body).expect("bots are JSON");
        let bot = bots[0]["id"].as_i64().expect("default bot");
        Self {
            harness,
            hub,
            device,
            node,
            bot,
        }
    }

    async fn view(&self) -> Watcher {
        let mut watcher = self.open(self.node.id, self.bot, &self.device.key).await;
        assert_eq!(Viewer::bytes(&mut watcher.0).await, READY);
        watcher
    }

    async fn open(&self, node: i64, bot: i64, key: &str) -> Watcher {
        let mut ws = handshake(
            self.harness.addr(),
            &format!("/api/nodes/{node}/browser/{bot}"),
            &[(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)],
        )
        .await
        .expect("upgrade accepted");
        ws.send(authenticate(key, 0)).await.expect("send auth");
        Watcher(Viewer(ws))
    }

    /// Starts an action of the agent.
    fn agent(&self, action: Value) -> JoinHandle<Result<ToolOutput, Fault>> {
        let (hub, pool) = (self.hub.clone(), self.harness.pool.clone());
        let (device, node, bot) = (self.device.id, self.node.id, self.bot);
        tokio::spawn(async move {
            hub.browser(&pool, device, node, bot, action, ready(()))
                .await
        })
    }

    fn held(&self) -> bool {
        self.hub.browser_held(self.node.id, self.bot)
    }

    async fn until_held(&self, held: bool) {
        tokio::time::timeout(WAIT, async {
            while self.held() != held {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("control changes in time");
    }

    /// The next task of `link`: a `browser` call for this bot. Answers its
    /// ID and action.
    async fn task(&self, link: &mut MockNode) -> (u64, Value) {
        let task = link.next().await.expect("task");
        assert_eq!(task.kind, "task", "{task:?}");
        let call: Value = serde_json::from_str(&task.text).expect("task is JSON");
        assert_eq!(call["method"], "tools/call");
        assert_eq!(call["params"]["name"], "browser");
        let arguments = &call["params"]["arguments"];
        assert_eq!(arguments["bot_id"], self.bot);
        (task.id, arguments["action"].clone())
    }
}

/// A browser on the browser route.
struct Watcher(Viewer);

impl Watcher {
    async fn send(&mut self, request: &Value) {
        self.0
            .0
            .send(Message::Text(request.to_string().into()))
            .await
            .expect("send request");
    }

    async fn answer(&mut self) -> Value {
        match frame(&mut self.0.0).await {
            Some(Message::Text(text)) => serde_json::from_str(&text).expect("answer is JSON"),
            other => panic!("expected an answer, got {other:?}"),
        }
    }

    async fn ask(&mut self, request: &Value) -> Value {
        self.send(request).await;
        self.answer().await
    }

    /// Expects an `error` with `code`, then a close frame.
    async fn ended(mut self, code: &str, close: u16) {
        assert_eq!(self.answer().await, error(code));
        self.0.closed(Some(close)).await;
    }
}

fn ok() -> Value {
    json!({ "type": "ok" })
}

fn error(code: &str) -> Value {
    json!({ "type": "error", "code": code })
}

async fn reply(link: &mut MockNode, id: u64, text: &str, failed: bool, data: &[u8]) {
    let result = json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": { "content": [{ "type": "text", "text": text }], "isError": failed },
    });
    link.send(Frame {
        kind: "result".to_owned(),
        id,
        text: result.to_string(),
        data: data.to_vec(),
        ..Frame::default()
    })
    .await;
}

#[tokio::test]
async fn a_viewer_and_the_agent_never_act_at_once() {
    let setup = Setup::start().await;
    let (mut link, scopes) = MockNode::connect(setup.harness.addr(), &setup.node.key).await;
    assert_eq!(scopes, BROWSER);
    let click = json!({ "type": "click", "ref": "@e1" });
    let mut viewer = setup.view().await;

    // Anyone may watch; the page text is longer than an agent's result.
    let tabs = json!([{ "index": 0, "title": "t".repeat(nodes::MAX_RESULT_TEXT), "active": true }]);
    let page = json!({ "url": "https://example.com/", "tabs": tabs });
    viewer.send(&json!({ "type": "frame" })).await;
    let (id, action) = setup.task(&mut link).await;
    assert_eq!(action, json!({ "type": "frame" }));
    reply(&mut link, id, &page.to_string(), false, &JPEG).await;
    assert_eq!(
        viewer.answer().await,
        json!({ "type": "frame", "url": "https://example.com/", "tabs": tabs })
    );
    assert_eq!(viewer.0.bytes().await, JPEG);

    // Nobody acts without control. None of this reaches the node.
    for request in [json!({ "type": "reload" }), json!({ "type": "release" })] {
        assert_eq!(viewer.ask(&request).await, error("conflict"), "{request}");
    }
    assert_eq!(viewer.ask(&click).await, error("invalid"));

    // Control waits for the agent's sent action, even an abandoned one, and
    // keeps new ones out meanwhile.
    let abandoned = setup.agent(click.clone());
    let (id, action) = setup.task(&mut link).await;
    assert_eq!(action, click);
    abandoned.abort();
    viewer.send(&json!({ "type": "take" })).await;
    setup.until_held(true).await;
    assert_eq!(
        setup
            .agent(json!({ "type": "snapshot" }))
            .await
            .expect("joined"),
        Err(Fault::Conflict)
    );
    assert!(
        tokio::time::timeout(QUIET, viewer.answer()).await.is_err(),
        "no control while the agent's action runs"
    );
    reply(&mut link, id, "clicked", false, &[]).await;
    assert_eq!(viewer.answer().await, ok());

    // One viewer has control; another may only watch, and a failed frame
    // brings no image.
    let mut other = setup.view().await;
    assert_eq!(
        other.ask(&json!({ "type": "take" })).await,
        error("conflict")
    );
    other.send(&json!({ "type": "frame" })).await;
    let (id, _) = setup.task(&mut link).await;
    reply(&mut link, id, "no browser", true, &[]).await;
    assert_eq!(other.answer().await, error("unavailable"));

    let typed = json!({ "type": "type", "text": "hi" });
    viewer.send(&typed).await;
    let (id, action) = setup.task(&mut link).await;
    assert_eq!(action, typed);
    reply(&mut link, id, "", false, &[]).await;
    assert_eq!(viewer.answer().await, ok());

    // Leaving gives control back, once the viewer's own action has ended.
    viewer
        .send(&json!({ "type": "press", "key": "Enter" }))
        .await;
    let (id, _) = setup.task(&mut link).await;
    drop(viewer);
    tokio::time::sleep(QUIET).await;
    assert!(setup.held(), "the viewer's action still runs");
    reply(&mut link, id, "", false, &[]).await;
    setup.until_held(false).await;

    // The agent looks at the page before it acts on it again.
    assert_eq!(
        setup.agent(click.clone()).await.expect("joined"),
        Err(Fault::Conflict)
    );
    for action in [json!({ "type": "snapshot" }), click] {
        let running = setup.agent(action.clone());
        let (id, sent) = setup.task(&mut link).await;
        assert_eq!(sent, action);
        reply(&mut link, id, "done", false, &[]).await;
        let output = running.await.expect("joined").expect("answered");
        assert_eq!((output.text.as_str(), output.image), ("done", None));
    }
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_view_needs_a_device_a_bot_and_the_browser_scope() {
    let setup = Setup::start().await;
    let addr = setup.harness.addr();
    let (node, bot) = (setup.node.id, setup.bot);
    let path = format!("/api/nodes/{node}/browser/{bot}");
    assert_eq!(handshake(addr, &path, &[]).await.err(), Some(400));
    for path in [
        format!("/api/nodes/{node}/browser/0"),
        format!("/api/nodes/{node}/browser/x"),
    ] {
        let refused = handshake(addr, &path, &[(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)]).await;
        assert_eq!(refused.err(), Some(400), "{path}");
    }

    // The node is not linked yet.
    let offline = setup.open(node, bot, &setup.device.key).await;
    offline.0.refused("unavailable", 1011).await;
    let (link, _) = MockNode::connect(addr, &setup.node.key).await;
    for (node, bot, key, code, close) in [
        (node, bot, &setup.node.key, "forbidden", POLICY),
        (node, bot + 100, &setup.device.key, "invalid", INVALID),
        (setup.device.id, bot, &setup.device.key, "invalid", INVALID),
    ] {
        let refused = setup.open(node, bot, key).await;
        refused.0.refused(code, close).await;
    }

    // A second request before the first is answered breaks the protocol.
    let mut hasty = setup.view().await;
    for _ in 0..2 {
        hasty.send(&json!({ "type": "frame" })).await;
    }
    hasty.ended("invalid", INVALID).await;

    // A withdrawn grant ends the view and its control.
    let mut viewer = setup.view().await;
    assert_eq!(viewer.ask(&json!({ "type": "take" })).await, ok());
    nodes::grant(&setup.harness.pool, node, SCREEN)
        .await
        .expect("withdraw the browser");
    viewer.ended("forbidden", POLICY).await;
    setup.until_held(false).await;
    drop(link);
    let forbidden = setup.open(node, bot, &setup.device.key).await;
    forbidden.0.refused("forbidden", POLICY).await;

    // So does revoking the device.
    nodes::grant(&setup.harness.pool, node, BROWSER)
        .await
        .expect("grant the browser");
    let (_link, _) = MockNode::connect(addr, &setup.node.key).await;
    let mut viewer = setup.view().await;
    assert_eq!(viewer.ask(&json!({ "type": "take" })).await, ok());
    Auth::new(setup.harness.pool.clone())
        .revoke(setup.device.id)
        .await
        .expect("revoke device");
    viewer.ended("unauthorized", POLICY).await;
    setup.until_held(false).await;
    setup.harness.finish().await;
}
