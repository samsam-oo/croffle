//! Browser views through a mock node at `GET /api/nodes/{id}/browser/{bot}`
//! and of the default browser at `GET /api/browser/{bot}`: frames, who may
//! act when, release on disconnect, and who may watch. The default browser
//! needs no node and is listed as none.

use std::future::ready;

use croffle_engine::Fault;
use croffle_engine::ai::Ai;
use croffle_engine::http::{AppState, router};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::node_wire::BROWSER;
use croffle_engine::nodes::browser::Target;
use croffle_engine::nodes::{Hub, ToolOutput};
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use super::*;
use crate::support::{
    BrowserCall, BrowserHome, BrowserService, RawResponse, TestDb, TestServer, create_bot, request,
};

/// Start of image, a marker, end of image.
const JPEG: [u8; 6] = [0xff, 0xd8, 0xff, 0xe0, 0xff, 0xd9];
/// Long enough for a message that must not come.
const QUIET: Duration = Duration::from_millis(300);

/// A served engine with a device and a bot.
struct Setup {
    harness: Harness,
    hub: Hub,
    /// Where the default browser is served, once a test does.
    browser: BrowserHome,
    device: Credentials,
    bot: i64,
}

impl Setup {
    async fn start() -> Self {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        croffle_engine::db::migrate(&pool)
            .await
            .expect("migrate test database");
        let browser = BrowserHome::new();
        let hub = browser.hub();
        let ai = Ai::new(std::env::temp_dir().join("croffle-ai-unused"));
        let state = AppState::with_nodes(pool.clone(), ai, hub.clone());
        let server = TestServer::serve(router(state), IngressPolicy::default()).await;
        let harness = Harness { db, pool, server };
        let device = pair(&Auth::new(harness.pool.clone()), Kind::Device, 1).await;
        create_bot(harness.addr(), &device.key, "Browser").await;
        let bots = request(
            harness.addr(),
            "GET",
            "/api/bots",
            &[&format!("Authorization: Bearer {}", device.key)],
        )
        .await;
        let bots: Value = serde_json::from_str(&bots.body).expect("bots are JSON");
        let bot = bots[0]["id"].as_i64().expect("browser bot");
        Self {
            harness,
            hub,
            browser,
            device,
            bot,
        }
    }

    /// Pairs a node granted the browser, without linking it.
    async fn node(&self) -> Credentials {
        let pool = &self.harness.pool;
        let node = pair(&Auth::new(pool.clone()), Kind::Node, 2).await;
        nodes::grant(pool, node.id, BROWSER)
            .await
            .expect("grant the browser");
        node
    }

    /// Opens `node` to `bots` alone.
    async fn open_to(&self, node: i64, bots: &[i64]) {
        sqlx::query("UPDATE croffle.node_grants SET bot_ids = $2 WHERE node_id = $1")
            .bind(node)
            .bind(bots)
            .execute(&self.harness.pool)
            .await
            .expect("choose the node's bots");
    }

    /// `GET /api/nodes` of the device.
    async fn listed(&self) -> RawResponse {
        let listed = request(
            self.harness.addr(),
            "GET",
            "/api/nodes",
            &[&format!("Authorization: Bearer {}", self.device.key)],
        )
        .await;
        assert_eq!(listed.status, 200, "{listed:?}");
        listed
    }

    async fn view(&self, target: Target) -> Watcher {
        let mut watcher = self.open(target, self.bot, &self.device.key).await;
        assert_eq!(Viewer::bytes(&mut watcher.0).await, READY);
        watcher
    }

    async fn open(&self, target: Target, bot: i64, key: &str) -> Watcher {
        let mut ws = handshake(
            self.harness.addr(),
            &route(target, bot),
            &[(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)],
        )
        .await
        .expect("upgrade accepted");
        ws.send(authenticate(key, 0)).await.expect("send auth");
        Watcher(Viewer(ws))
    }

    /// Starts an action of the agent.
    fn agent(&self, target: Target, action: Value) -> JoinHandle<Result<ToolOutput, Fault>> {
        let (hub, pool) = (self.hub.clone(), self.harness.pool.clone());
        let (device, bot) = (self.device.id, self.bot);
        tokio::spawn(async move {
            let access = hub.check_browser(&pool, target, bot).await?;
            hub.browser(&pool, device, access, action, None, ready(()))
                .await
        })
    }

    fn held(&self, target: Target) -> bool {
        self.hub.browser_held(target, self.bot)
    }

    async fn until_held(&self, target: Target, held: bool) {
        tokio::time::timeout(WAIT, async {
            while self.held(target) != held {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("control changes in time");
    }
}

/// The view of the browser of `bot` at `target`.
fn route(target: Target, bot: i64) -> String {
    match target {
        Target::Default => format!("/api/browser/{bot}"),
        Target::Node(node) => format!("/api/nodes/{node}/browser/{bot}"),
    }
}

/// What carries out the calls of a browser.
enum Backend {
    Node(Box<MockNode>),
    Default(BrowserService),
}

/// A call that waits for its answer.
enum Call {
    /// The ID of a node's task.
    Task(u64),
    Service(BrowserCall),
}

impl Backend {
    /// The next `browser` call, which must be for `bot`, and its action.
    async fn task(&mut self, bot: i64) -> (Call, Value) {
        match self {
            Self::Node(link) => {
                let task = link.next().await.expect("task");
                assert_eq!(task.kind, "task", "{task:?}");
                let call: Value = serde_json::from_str(&task.text).expect("task is JSON");
                assert_eq!(call["method"], "tools/call");
                assert_eq!(call["params"]["name"], "browser");
                let arguments = &call["params"]["arguments"];
                assert_eq!(arguments["bot_id"], bot);
                (Call::Task(task.id), arguments["action"].clone())
            }
            Self::Default(service) => {
                let call = service.next().await;
                assert_eq!(call.bot, bot);
                let action = call.action.clone();
                (Call::Service(call), action)
            }
        }
    }

    async fn reply(&mut self, call: Call, text: &str, failed: bool, data: &[u8]) {
        match (self, call) {
            (Self::Node(link), Call::Task(id)) => reply(link, id, text, failed, data).await,
            (Self::Default(_), Call::Service(call)) => call.answer(text, failed, data).await,
            _ => panic!("the call came from another browser"),
        }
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
    let node = setup.node().await;
    let (link, scopes) = MockNode::connect(setup.harness.addr(), &node.key).await;
    assert_eq!(scopes, BROWSER);
    let link = Backend::Node(Box::new(link));
    one_side_acts_at_a_time(&setup, Target::Node(node.id), link).await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn the_default_browser_needs_no_node_and_is_listed_as_none() {
    let setup = Setup::start().await;
    let available = "x-croffle-browser";
    let listed = setup.listed().await;
    assert_eq!(
        (listed.body.as_str(), listed.header(available)),
        ("[]", None)
    );
    assert!(!setup.hub.default_browser().await);

    let service = setup.browser.serve();
    assert!(setup.hub.default_browser().await);
    let listed = setup.listed().await;
    assert_eq!(
        (listed.body.as_str(), listed.header(available)),
        ("[]", Some("1"))
    );
    // Nobody but a device learns of it.
    let refused = request(setup.harness.addr(), "GET", "/api/nodes", &[]).await;
    assert_eq!((refused.status, refused.header(available)), (401, None));

    // The whole session runs without anything paired but the device, and the
    // service is gone after it.
    one_side_acts_at_a_time(&setup, Target::Default, Backend::Default(service)).await;
    let paired: Vec<String> = sqlx::query_scalar("SELECT kind FROM croffle.devices")
        .fetch_all(&setup.harness.pool)
        .await
        .expect("read devices");
    assert_eq!(paired, ["device"]);
    let listed = setup.listed().await;
    assert_eq!(
        (listed.body.as_str(), listed.header(available)),
        ("[]", None)
    );
    assert_eq!(
        setup
            .agent(Target::Default, json!({ "type": "snapshot" }))
            .await
            .expect("joined"),
        Err(Fault::Unavailable)
    );
    setup.harness.finish().await;
}

/// A viewer and the agent share the browser at `target`, whose calls `link`
/// carries out.
async fn one_side_acts_at_a_time(setup: &Setup, target: Target, mut link: Backend) {
    let bot = setup.bot;
    let click = json!({ "type": "click", "ref": "@e1" });
    let mut viewer = setup.view(target).await;

    // Anyone may watch; the page text is longer than an agent's result.
    let tabs = json!([{ "index": 0, "title": "t".repeat(nodes::MAX_RESULT_TEXT), "active": true }]);
    let page = json!({ "url": "https://example.com/", "tabs": tabs });
    viewer.send(&json!({ "type": "frame" })).await;
    let (call, action) = link.task(bot).await;
    assert_eq!(action, json!({ "type": "frame" }));
    link.reply(call, &page.to_string(), false, &JPEG).await;
    assert_eq!(
        viewer.answer().await,
        json!({ "type": "frame", "url": "https://example.com/", "tabs": tabs })
    );
    assert_eq!(viewer.0.bytes().await, JPEG);

    // Nobody acts without control. None of this reaches the browser.
    for request in [json!({ "type": "reload" }), json!({ "type": "release" })] {
        assert_eq!(viewer.ask(&request).await, error("conflict"), "{request}");
    }
    assert_eq!(viewer.ask(&click).await, error("invalid"));
    let zoom = json!({ "type": "zoom", "percent": 67 });
    assert_eq!(viewer.ask(&zoom).await, error("conflict"));
    assert_eq!(
        setup.agent(target, zoom.clone()).await.expect("joined"),
        Err(Fault::Invalid)
    );

    // Control waits for the agent's sent action, even an abandoned one, and
    // keeps new ones out meanwhile.
    let abandoned = setup.agent(target, click.clone());
    let (call, action) = link.task(bot).await;
    assert_eq!(action, click);
    abandoned.abort();
    viewer.send(&json!({ "type": "take" })).await;
    setup.until_held(target, true).await;
    assert_eq!(
        setup
            .agent(target, json!({ "type": "snapshot" }))
            .await
            .expect("joined"),
        Err(Fault::Conflict)
    );
    assert!(
        tokio::time::timeout(QUIET, viewer.answer()).await.is_err(),
        "no control while the agent's action runs"
    );
    link.reply(call, "clicked", false, &[]).await;
    assert_eq!(viewer.answer().await, ok());

    // One viewer has control; another may only watch, and a failed frame
    // brings no image.
    let mut other = setup.view(target).await;
    assert_eq!(
        other.ask(&json!({ "type": "take" })).await,
        error("conflict")
    );
    other.send(&json!({ "type": "frame" })).await;
    let (call, _) = link.task(bot).await;
    link.reply(call, "no browser", true, &[]).await;
    assert_eq!(other.answer().await, error("unavailable"));

    for request in [json!({ "type": "type", "text": "hi" }), zoom.clone()] {
        viewer.send(&request).await;
        let (call, action) = link.task(bot).await;
        assert_eq!(action, request);
        link.reply(call, "", false, &[]).await;
        assert_eq!(viewer.answer().await, ok());
    }
    // None but the listed zooms reaches the browser, and an older one that
    // knows none leaves control as it is.
    assert_eq!(
        viewer.ask(&json!({ "type": "zoom", "percent": 68 })).await,
        error("invalid")
    );
    viewer.send(&zoom).await;
    let (call, _) = link.task(bot).await;
    link.reply(call, "unknown action type", true, &[]).await;
    assert_eq!(viewer.answer().await, error("unavailable"));
    assert!(setup.held(target));

    // Leaving gives control back, once the viewer's own action has ended.
    viewer
        .send(&json!({ "type": "press", "key": "Enter" }))
        .await;
    let (call, _) = link.task(bot).await;
    drop(viewer);
    tokio::time::sleep(QUIET).await;
    assert!(setup.held(target), "the viewer's action still runs");
    link.reply(call, "", false, &[]).await;
    setup.until_held(target, false).await;

    // The default profile now requires proof of a private user or scheduled
    // turn, even to look. A raw hub call cannot supply that proof.
    if target == Target::Default {
        for action in [json!({ "type": "snapshot" }), click] {
            assert_eq!(
                setup.agent(target, action).await.expect("joined"),
                Err(Fault::Forbidden)
            );
        }
        return;
    }

    // The agent looks at the page before it acts on it again.
    assert_eq!(
        setup.agent(target, click.clone()).await.expect("joined"),
        Err(Fault::Conflict)
    );
    for action in [json!({ "type": "snapshot" }), click] {
        let running = setup.agent(target, action.clone());
        let (call, sent) = link.task(bot).await;
        assert_eq!(sent, action);
        link.reply(call, "done", false, &[]).await;
        let output = running.await.expect("joined").expect("answered");
        assert_eq!((output.text.as_str(), output.image), ("done", None));
    }
}

/// A look that wants only the changes gets the whole page when somebody else
/// came first: the browser compares with the page it showed last.
#[tokio::test]
async fn a_look_overtaken_by_another_turn_asks_for_the_whole_page() {
    let setup = Setup::start().await;
    let mut service = Backend::Default(setup.browser.serve());
    let look = json!({ "type": "observe", "fresh": true });
    let pool = &setup.harness.pool;
    let access = async || {
        let access = setup.hub.check_browser(pool, Target::Default, setup.bot);
        access.await.expect("access")
    };
    for overtaken in [false, true] {
        let access = access().await;
        if overtaken {
            let other = setup.agent(Target::Default, json!({ "type": "snapshot" }));
            let (call, _) = service.task(setup.bot).await;
            service.reply(call, "@e1", false, &[]).await;
            other.await.expect("joined").expect("their snapshot");
        }
        let device = setup.device.id;
        let ours = setup
            .hub
            .browser(pool, device, access, look.clone(), None, ready(()));
        let answered = async {
            let (call, sent) = service.task(setup.bot).await;
            assert_eq!(sent, json!({ "type": "observe", "fresh": !overtaken }));
            service.reply(call, "page", false, &[]).await;
        };
        let (output, ()) = tokio::join!(ours, answered);
        assert_eq!(output.expect("a look").text, "page");
    }
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_view_needs_a_device_a_bot_and_the_browser_scope() {
    let setup = Setup::start().await;
    let addr = setup.harness.addr();
    let paired = setup.node().await;
    let (node, target, bot) = (paired.id, Target::Node(paired.id), setup.bot);
    // A node that cannot be used is never replaced by the default browser.
    let service = setup.browser.serve();
    let path = route(target, bot);
    assert_eq!(handshake(addr, &path, &[]).await.err(), Some(400));
    for path in [
        format!("/api/nodes/{node}/browser/0"),
        format!("/api/nodes/{node}/browser/x"),
    ] {
        let refused = handshake(addr, &path, &[(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)]).await;
        assert_eq!(refused.err(), Some(400), "{path}");
    }

    // The node is not linked yet.
    let offline = setup.open(target, bot, &setup.device.key).await;
    offline.0.refused("unavailable", 1011).await;
    let (link, _) = MockNode::connect(addr, &paired.key).await;
    let device = Target::Node(setup.device.id);
    for (target, bot, key, code, close) in [
        (target, bot, &paired.key, "forbidden", POLICY),
        (target, bot + 100, &setup.device.key, "invalid", INVALID),
        (device, bot, &setup.device.key, "invalid", INVALID),
    ] {
        let refused = setup.open(target, bot, key).await;
        refused.0.refused(code, close).await;
    }

    // A second request before the first is answered breaks the protocol.
    let mut hasty = setup.view(target).await;
    for _ in 0..2 {
        hasty.send(&json!({ "type": "frame" })).await;
    }
    hasty.ended("invalid", INVALID).await;

    // A withdrawn grant ends the view and its control.
    let mut viewer = setup.view(target).await;
    assert_eq!(viewer.ask(&json!({ "type": "take" })).await, ok());
    nodes::grant(&setup.harness.pool, node, SCREEN)
        .await
        .expect("withdraw the browser");
    viewer.ended("forbidden", POLICY).await;
    setup.until_held(target, false).await;
    drop(link);
    let forbidden = setup.open(target, bot, &setup.device.key).await;
    forbidden.0.refused("forbidden", POLICY).await;

    // So does revoking the device.
    nodes::grant(&setup.harness.pool, node, BROWSER)
        .await
        .expect("grant the browser");
    let (_link, _) = MockNode::connect(addr, &paired.key).await;
    let mut viewer = setup.view(target).await;
    assert_eq!(viewer.ask(&json!({ "type": "take" })).await, ok());
    assert!(
        !setup.held(Target::Default),
        "each browser has its own control"
    );
    Auth::new(setup.harness.pool.clone())
        .revoke(setup.device.id)
        .await
        .expect("revoke device");
    viewer.ended("unauthorized", POLICY).await;
    setup.until_held(target, false).await;
    service.idle().await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_node_closed_to_a_bot_refuses_its_view_and_its_actions() {
    let setup = Setup::start().await;
    let addr = setup.harness.addr();
    let paired = setup.node().await;
    let (node, target, bot) = (paired.id, Target::Node(paired.id), setup.bot);
    let second: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ('second', $1) RETURNING id",
    )
    .bind(setup.device.id)
    .fetch_one(&setup.harness.pool)
    .await
    .expect("add a bot");
    let (link, _) = MockNode::connect(addr, &paired.key).await;
    let mut link = Backend::Node(Box::new(link));

    // Closing the node to a bot ends that bot's view and its control only.
    setup.open_to(node, &[bot, second]).await;
    let mut viewer = setup.view(target).await;
    assert_eq!(viewer.ask(&json!({ "type": "take" })).await, ok());
    let mut other = setup.open(target, second, &setup.device.key).await;
    assert_eq!(other.0.bytes().await, READY);
    setup.open_to(node, &[second]).await;
    viewer.ended("forbidden", POLICY).await;
    setup.until_held(target, false).await;
    assert_eq!(other.ask(&json!({ "type": "take" })).await, ok());
    let refused = setup.open(target, bot, &setup.device.key).await;
    refused.0.refused("forbidden", POLICY).await;
    let snapshot = json!({ "type": "snapshot" });
    assert_eq!(
        setup.agent(target, snapshot.clone()).await.expect("joined"),
        Err(Fault::Forbidden)
    );

    // What the browser answered after that is shown to nobody. The next
    // task being the bot's snapshot proves that none was sent before.
    setup.open_to(node, &[bot]).await;
    let running = setup.agent(target, snapshot.clone());
    let (call, action) = link.task(bot).await;
    assert_eq!(action, snapshot);
    setup.open_to(node, &[]).await;
    link.reply(call, "private page", false, &[]).await;
    assert_eq!(running.await.expect("joined"), Err(Fault::Forbidden));

    setup.open_to(node, &[bot]).await;
    let mut viewer = setup.view(target).await;
    viewer.send(&json!({ "type": "frame" })).await;
    let (call, _) = link.task(bot).await;
    setup.open_to(node, &[]).await;
    let page = json!({ "url": "https://example.com/", "tabs": [] });
    link.reply(call, &page.to_string(), false, &JPEG).await;
    viewer.ended("forbidden", POLICY).await;

    // The default browser is no node, so nothing closes it.
    let _service = setup.browser.serve();
    setup.view(Target::Default).await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_view_of_the_default_browser_needs_a_device_a_bot_and_the_service() {
    let setup = Setup::start().await;
    let addr = setup.harness.addr();
    let (target, bot) = (Target::Default, setup.bot);
    assert_eq!(
        handshake(addr, &route(target, bot), &[]).await.err(),
        Some(400)
    );
    for path in ["/api/browser/0", "/api/browser/-1", "/api/browser/x"] {
        let refused = handshake(addr, path, &[(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)]).await;
        assert_eq!(refused.err(), Some(400), "{path}");
    }

    // A linked node that has the browser does not stand in for the service.
    let node = setup.node().await;
    let (mut link, scopes) = MockNode::connect(addr, &node.key).await;
    assert_eq!(scopes, BROWSER);
    let absent = setup.open(target, bot, &setup.device.key).await;
    absent.0.refused("unavailable", 1011).await;

    let service = setup.browser.serve();
    let unknown = "0".repeat(64);
    for (bot, key, code, close) in [
        (bot, &unknown, "unauthorized", POLICY),
        (bot, &node.key, "forbidden", POLICY),
        (bot + 100, &setup.device.key, "invalid", INVALID),
    ] {
        let refused = setup.open(target, bot, key).await;
        refused.0.refused(code, close).await;
    }

    // Losing the service fails a request, not the view; revoking the device
    // ends both the view and its control.
    let mut viewer = setup.view(target).await;
    assert_eq!(viewer.ask(&json!({ "type": "take" })).await, ok());
    service.idle().await;
    drop(service);
    assert_eq!(
        viewer.ask(&json!({ "type": "frame" })).await,
        error("unavailable")
    );
    assert!(setup.held(target));
    Auth::new(setup.harness.pool.clone())
        .revoke(setup.device.id)
        .await
        .expect("revoke device");
    viewer.ended("unauthorized", POLICY).await;
    setup.until_held(target, false).await;
    assert!(
        tokio::time::timeout(QUIET, link.next()).await.is_err(),
        "nothing reached the node"
    );
    setup.harness.finish().await;
}
