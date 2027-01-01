//! Typed browser views through `/rpc/media`, on a mock node and on the
//! default browser: pictures, who may
//! act when, release on disconnect, and who may watch. The default browser
//! needs no node and is listed as none.

use std::future::ready;

use croffle_engine::Fault;
use croffle_engine::ai::Ai;
use croffle_engine::browser::IDLE;
use croffle_engine::http::{AppState, router};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::node_wire::BROWSER;
use croffle_engine::nodes::browser::{INACTIVE_AFTER, Target};
use croffle_engine::nodes::{Hub, ToolOutput};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::*;
use crate::support::mcp::bot as add_bot;
use crate::support::{
    BrowserCall, BrowserHome, BrowserService, MARGIN, RawResponse, STEP, TestDb, TestServer,
    VIEWER_ALIVE, create_bot, pass, request,
};

#[path = "browser_proxy.rs"]
mod browser_proxy;

const URL: &str = "https://example.com/";
/// Start of image, a marker, end of image.
const JPEG: [u8; 6] = [0xff, 0xd8, 0xff, 0xe0, 0xff, 0xd9];
/// Another picture.
const LATER: [u8; 7] = [0xff, 0xd8, 0xff, 0xe0, 0x01, 0xff, 0xd9];
/// What a browser from before `watch` answers to it.
const UNKNOWN: &str = "unknown field in action";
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
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        let browser = BrowserHome::default();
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
            "/rpc/media",
            &[(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)],
        )
        .await
        .expect("upgrade accepted");
        ws.send(browser_open(key, target, bot))
            .await
            .expect("send opening");
        Watcher(Viewer(ws))
    }

    /// Starts an action of the agent.
    fn agent(&self, target: Target, action: Value) -> JoinHandle<Result<ToolOutput, Fault>> {
        self.agent_of(self.bot, target, action)
    }

    /// The same for any bot.
    fn agent_of(
        &self,
        bot: i64,
        target: Target,
        action: Value,
    ) -> JoinHandle<Result<ToolOutput, Fault>> {
        let (hub, pool) = (self.hub.clone(), self.harness.pool.clone());
        let device = self.device.id;
        tokio::spawn(async move {
            let access = hub.check_browser(&pool, target, bot).await?;
            let side = hub.browser_side(&pool, access, action).await?;
            hub.browser(&pool, device, side, None, ready(())).await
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

    /// The next call that is no look; those are kept in `looks` unanswered.
    async fn action(&mut self, bot: i64, looks: &mut Vec<Call>) -> (Call, Value) {
        loop {
            let (call, action) = self.task(bot).await;
            if action["type"] != "watch" {
                return (call, action);
            }
            looks.push(call);
        }
    }

    /// The next call, which must be a look that has `seen`.
    async fn look(&mut self, bot: i64, seen: &str) -> Call {
        let (call, action) = self.task(bot).await;
        assert_eq!(action, json!({ "type": "watch", "seen": seen }));
        call
    }

    /// Answers a look with the picture `image` as `seen`, empty for none.
    async fn show(&mut self, call: Call, seen: &str, image: &[u8]) {
        let page = json!({ "seen": seen, "url": URL, "tabs": [] });
        self.reply(call, &page.to_string(), false, image).await;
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
        loop {
            match frame(&mut self.0.0).await {
                Some(Message::Text(text)) if text.as_str() == VIEWER_ALIVE => {}
                Some(Message::Text(text)) => {
                    return serde_json::from_str(&text).expect("answer is JSON");
                }
                other => panic!("expected an answer, got {other:?}"),
            }
        }
    }

    async fn watch(&mut self) {
        self.send(&json!({ "type": "watch" })).await;
    }

    /// Expects the picture `image` of the page at [`URL`].
    async fn sees(&mut self, image: &[u8]) {
        let page = json!({ "type": "frame", "url": URL, "tabs": [] });
        assert_eq!(self.answer().await, page);
        assert_eq!(self.0.bytes().await, image);
    }

    /// Expects no message but that the engine is there.
    async fn hears_nothing(&mut self) {
        let answer = tokio::time::timeout(QUIET, self.answer()).await;
        assert!(answer.is_err(), "{answer:?}");
    }

    /// Expects to be told, before anything else, that the engine is there.
    async fn hears_the_engine(&mut self) {
        match frame(&mut self.0.0).await {
            Some(Message::Text(text)) if text.as_str() == VIEWER_ALIVE => {}
            other => panic!("expected a live view, got {other:?}"),
        }
    }

    /// Lets time pass in this view until just before a browser last used at
    /// `used` becomes inactive.
    async fn nears_the_end(&mut self, used: Instant) {
        while used.elapsed() + STEP + MARGIN < INACTIVE_AFTER {
            pass(STEP).await;
            self.hears_the_engine().await;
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

fn missed(code: &str) -> Value {
    json!({ "type": "missed", "code": code })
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
    let listed = setup.listed().await;
    assert_eq!((listed.body.as_str(), listed.browser), ("[]", false));
    assert!(!setup.hub.default_browser().await);

    let service = setup.browser.serve();
    assert!(setup.hub.default_browser().await);
    let listed = setup.listed().await;
    assert_eq!((listed.body.as_str(), listed.browser), ("[]", true));
    // Nobody but a device learns of it.
    let refused = request(setup.harness.addr(), "GET", "/api/nodes", &[]).await;
    assert_eq!((refused.status, refused.browser), (401, false));

    // The whole session runs without anything paired but the device, and the
    // service is gone after it.
    one_side_acts_at_a_time(&setup, Target::Default, Backend::Default(service)).await;
    let paired: Vec<String> = sqlx::query_scalar("SELECT kind FROM croffle.devices")
        .fetch_all(&setup.harness.pool)
        .await
        .expect("read devices");
    assert_eq!(paired, ["device"]);
    let listed = setup.listed().await;
    assert_eq!((listed.body.as_str(), listed.browser), ("[]", false));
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
    let page = json!({ "seen": "a", "url": URL, "tabs": tabs });
    let mut other = setup.view(target).await;
    other.watch().await;
    let call = link.look(bot, "").await;
    link.reply(call, &page.to_string(), false, &JPEG).await;
    assert_eq!(
        other.answer().await,
        json!({ "type": "frame", "url": URL, "tabs": tabs })
    );
    assert_eq!(other.0.bytes().await, JPEG);
    // It looks on all the time from here, without an answer.
    let mut looks = vec![link.look(bot, "a").await];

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
    let (call, action) = link.action(bot, &mut looks).await;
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

    // One viewer has control; another may only watch.
    assert_eq!(
        other.ask(&json!({ "type": "take" })).await,
        error("conflict")
    );
    drop(other);

    for request in [json!({ "type": "type", "text": "hi" }), zoom.clone()] {
        viewer.send(&request).await;
        let (call, action) = link.action(bot, &mut looks).await;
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
    let (call, _) = link.action(bot, &mut looks).await;
    link.reply(call, "unknown action type", true, &[]).await;
    assert_eq!(viewer.answer().await, error("unavailable"));
    assert!(setup.held(target));

    // Leaving gives control back, once the viewer's own action has ended.
    viewer
        .send(&json!({ "type": "press", "key": "Enter" }))
        .await;
    let (call, _) = link.action(bot, &mut looks).await;
    drop(viewer);
    tokio::time::sleep(QUIET).await;
    assert!(setup.held(target), "the viewer's action still runs");
    link.reply(call, "", false, &[]).await;
    setup.until_held(target, false).await;

    // The default profile now requires proof of a live turn, even to look. A
    // raw hub call cannot supply that proof.
    if target == Target::Default {
        for (action, fault) in [
            (json!({ "type": "snapshot" }), Fault::Forbidden),
            (click, Fault::Conflict),
        ] {
            assert_eq!(
                setup.agent(target, action).await.expect("joined"),
                Err(fault)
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
        let (call, sent) = link.action(bot, &mut looks).await;
        assert_eq!(sent, action);
        link.reply(call, "done", false, &[]).await;
        let output = running.await.expect("joined").expect("answered");
        assert_eq!((output.text.as_str(), output.images), ("done", Vec::new()));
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
        let ours = async {
            let side = setup.hub.browser_side(pool, access, look.clone()).await?;
            let hub = &setup.hub;
            hub.browser(pool, device, side, None, ready(())).await
        };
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
    assert_eq!(handshake(addr, "/rpc/media", &[]).await.err(), Some(400));
    for (node, bot) in [(node, 0), (node, -1), (-1, bot)] {
        let mut ws = handshake(addr, "/rpc/media", &[(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)])
            .await
            .expect("upgrade accepted");
        ws.send(unchecked_open(
            &setup.device.key,
            Some(MediaStream::Browser(v1::RpcBrowserOpen { node, bot })),
        ))
        .await
        .expect("send invalid target");
        Viewer(ws).refused("invalid", INVALID).await;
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
    let mut link = Backend::Node(Box::new(link));
    let busy = json!({ "type": "reload" });
    let mut hasty = setup.view(target).await;
    assert_eq!(hasty.ask(&json!({ "type": "take" })).await, ok());
    hasty.send(&busy).await;
    let (call, _) = link.task(bot).await;
    hasty.send(&busy).await;
    hasty.ended("invalid", INVALID).await;
    link.reply(call, "", false, &[]).await;
    setup.until_held(target, false).await;
    // So does confirming a picture that never came.
    let mut hasty = setup.view(target).await;
    hasty.send(&json!({ "type": "shown" })).await;
    hasty.ended("invalid", INVALID).await;

    // A withdrawn grant ends the view and its control.
    let mut viewer = setup.view(target).await;
    assert_eq!(viewer.ask(&json!({ "type": "take" })).await, ok());
    nodes::grant(&setup.harness.pool, node, SCREEN)
        .await
        .expect("withdraw the browser");
    viewer.ended("forbidden", POLICY).await;
    setup.until_held(target, false).await;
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
    viewer.watch().await;
    let call = link.look(bot, "").await;
    setup.open_to(node, &[]).await;
    link.show(call, "a", &JPEG).await;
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
    assert_eq!(handshake(addr, "/rpc/media", &[]).await.err(), Some(400));
    for bot in [0, -1] {
        let mut ws = handshake(addr, "/rpc/media", &[(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)])
            .await
            .expect("upgrade accepted");
        ws.send(unchecked_open(
            &setup.device.key,
            Some(MediaStream::Browser(v1::RpcBrowserOpen { node: 0, bot })),
        ))
        .await
        .expect("send invalid target");
        Viewer(ws).refused("invalid", INVALID).await;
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

    // Losing the service fails looks and actions, not the view; revoking the
    // device ends both the view and its control.
    let mut viewer = setup.view(target).await;
    assert_eq!(viewer.ask(&json!({ "type": "take" })).await, ok());
    service.idle().await;
    drop(service);
    assert_eq!(
        viewer.ask(&json!({ "type": "reload" })).await,
        error("unavailable")
    );
    viewer.watch().await;
    for _ in 0..2 {
        assert_eq!(viewer.answer().await, missed("unavailable"));
    }
    viewer.send(&json!({ "type": "pause" })).await;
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

/// A viewer of the default browser in control that watches, with its service.
async fn in_control(setup: &Setup) -> (Watcher, Backend) {
    let service = Backend::Default(setup.browser.serve());
    let mut viewer = setup.view(Target::Default).await;
    assert_eq!(viewer.ask(&json!({ "type": "take" })).await, ok());
    viewer.watch().await;
    (viewer, service)
}

#[tokio::test]
async fn pictures_go_on_while_an_action_runs_and_none_of_them_outlives_it() {
    let setup = Setup::start().await;
    let bot = setup.bot;
    let (mut viewer, mut service) = in_control(&setup).await;
    let call = service.look(bot, "").await;
    service.show(call, "a", &JPEG).await;
    viewer.sees(&JPEG).await;

    let open = json!({ "type": "open", "url": URL });
    viewer.send(&open).await;
    let mut looks = Vec::new();
    let (opening, action) = service.action(bot, &mut looks).await;
    assert_eq!(action, open);
    let look = match looks.pop() {
        Some(look) => look,
        None => service.look(bot, "a").await,
    };
    service.show(look, "b", &LATER).await;
    viewer.sees(&LATER).await;
    viewer.send(&json!({ "type": "shown" })).await;
    // A new address or tab is told without a picture, and once.
    let moved = json!({ "seen": "b", "url": "https://example.com/new", "tabs": [] });
    for _ in 0..2 {
        let look = service.look(bot, "b").await;
        service.reply(look, &moved.to_string(), false, &[]).await;
    }
    assert_eq!(
        viewer.answer().await,
        json!({ "type": "page", "url": "https://example.com/new", "tabs": [] })
    );
    let old = service.look(bot, "b").await;
    viewer.hears_nothing().await;

    // The look under way could still bring the page from before the answer.
    service.reply(opening, "", false, &[]).await;
    assert_eq!(viewer.answer().await, ok());
    let new = service.look(bot, "").await;
    service.show(old, "c", &LATER).await;
    viewer.hears_nothing().await;
    // Even one that looks the same is sent, so that the viewer may go on.
    service.show(new, "d", &JPEG).await;
    viewer.sees(&JPEG).await;

    // Input for the same page interrupts no look, unless it fails.
    let scroll = json!({ "type": "scroll", "delta": 10 });
    let look = service.look(bot, "d").await;
    for (failed, answer) in [(false, ok()), (true, error("unavailable"))] {
        viewer.send(&scroll).await;
        let (call, action) = service.task(bot).await;
        assert_eq!(action, scroll);
        service.reply(call, "", failed, &[]).await;
        assert_eq!(viewer.answer().await, answer);
    }
    service.look(bot, "").await;
    drop(look);
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_slow_viewer_gets_the_latest_picture_and_a_paused_one_none() {
    let setup = Setup::start().await;
    let bot = setup.bot;
    let mut service = Backend::Default(setup.browser.serve());
    let mut viewer = setup.view(Target::Default).await;
    // Nothing is asked of the browser before the viewer wants it.
    assert!(
        tokio::time::timeout(QUIET, service.task(bot))
            .await
            .is_err()
    );
    viewer.watch().await;
    let mut seen = "";
    for next in ["a", "b", "c"] {
        let look = service.look(bot, seen).await;
        service.show(look, next, &JPEG).await;
        viewer.sees(&JPEG).await;
        seen = next;
    }
    assert!(
        tokio::time::timeout(QUIET, service.task(bot))
            .await
            .is_err(),
        "no look before a picture was shown"
    );
    viewer.send(&json!({ "type": "shown" })).await;
    let look = service.look(bot, "c").await;

    // What comes during a pause is not sent, but not lost either.
    viewer.send(&json!({ "type": "pause" })).await;
    // Answered after the pause was taken in.
    assert_eq!(
        viewer.ask(&json!({ "type": "release" })).await,
        error("conflict")
    );
    service.show(look, "d", &JPEG).await;
    viewer.hears_nothing().await;
    viewer.watch().await;
    let look = service.look(bot, "").await;
    service.show(look, "e", &LATER).await;
    viewer.sees(&LATER).await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_browser_from_before_watch_is_asked_for_single_pictures() {
    let setup = Setup::start().await;
    let bot = setup.bot;
    let node = setup.node().await;
    let (link, _) = MockNode::connect(setup.harness.addr(), &node.key).await;
    let mut link = Backend::Node(Box::new(link));
    let mut viewer = setup.view(Target::Node(node.id)).await;
    viewer.watch().await;
    let look = link.look(bot, "").await;
    link.reply(look, UNKNOWN, true, &[]).await;
    let page = json!({ "url": URL, "tabs": [] }).to_string();
    // The same picture again is not sent again.
    for (image, sent) in [(&JPEG[..], true), (&JPEG, false), (&LATER, true)] {
        let (call, action) = link.task(bot).await;
        assert_eq!(action, json!({ "type": "frame" }));
        link.reply(call, &page, false, image).await;
        if sent {
            viewer.sees(image).await;
            viewer.send(&json!({ "type": "shown" })).await;
        }
    }
    // After a failure it may be a newer one.
    let (call, _) = link.task(bot).await;
    link.reply(call, "no browser", true, &[]).await;
    assert_eq!(viewer.answer().await, missed("unavailable"));
    link.look(bot, "").await;
    setup.harness.finish().await;
}

/// The page data of a browser whose active tab is `t1`, with `t2` open too.
/// The width of a page at 100 % goes to the viewer as the browser says it.
#[tokio::test]
async fn a_picture_comes_with_the_width_of_its_page_if_that_is_known() {
    let setup = Setup::start().await;
    let mut service = Backend::Default(setup.browser.serve());
    let mut viewer = setup.view(Target::Default).await;
    viewer.watch().await;
    let mut seen = "";
    for (next, width) in [("a", None), ("b", Some(1536))] {
        let call = service.look(setup.bot, seen).await;
        let mut page = json!({ "url": URL, "tabs": [] });
        if let Some(width) = width {
            page["width"] = json!(width);
        }
        let text = self::seen(&page, next);
        service.reply(call, &text, false, &JPEG).await;
        assert_eq!(viewer.answer().await, framed(&page));
        assert_eq!(viewer.0.bytes().await, JPEG);
        viewer.send(&json!({ "type": "shown" })).await;
        seen = next;
    }
    setup.harness.finish().await;
}

fn two_tabs() -> Value {
    json!({ "url": URL, "back": true, "forward": false, "tabs": [
        { "index": 0, "title": "One", "active": true, "id": "t1", "url": URL },
        { "index": 1, "title": "Two", "active": false, "id": "t2", "url": URL },
    ] })
}

/// What a browser answers for `page` to a look that has `seen` then.
fn seen(page: &Value, seen: &str) -> String {
    let mut answer = page.clone();
    answer["seen"] = seen.into();
    answer.to_string()
}

fn framed(page: &Value) -> Value {
    let mut frame = page.clone();
    frame["type"] = "frame".into();
    frame
}

fn view(tab: Option<&str>) -> Value {
    json!({ "type": "view", "tab": tab })
}

#[tokio::test]
async fn a_viewer_looks_at_another_tab_until_it_is_gone_or_control_is_taken() {
    let setup = Setup::start().await;
    let bot = setup.bot;
    let mut service = Backend::Default(setup.browser.serve());
    let mut viewer = setup.view(Target::Default).await;
    viewer.watch().await;
    let active = two_tabs();
    let call = service.look(bot, "").await;
    service.reply(call, &seen(&active, "a"), false, &JPEG).await;
    // What the browser tells of its tabs reaches the app as it is.
    assert_eq!(viewer.answer().await, framed(&active));
    assert_eq!(viewer.0.bytes().await, JPEG);
    let old = service.look(bot, "a").await;

    // Without control, and nothing from before is shown after it.
    let elsewhere = |seen: &str| json!({ "type": "watch", "seen": seen, "tab": "t2" });
    viewer.send(&view(Some("t2"))).await;
    let (call, action) = service.task(bot).await;
    assert_eq!(action, elsewhere(""));
    service.reply(old, &seen(&active, "b"), false, &LATER).await;
    viewer.hears_nothing().await;
    let mut other = active.clone();
    other["shown"] = "t2".into();
    service.reply(call, &seen(&other, "c"), false, &LATER).await;
    assert_eq!(viewer.answer().await, framed(&other));
    assert_eq!(viewer.0.bytes().await, LATER);

    // A tab that is gone is not asked for again.
    let (call, action) = service.task(bot).await;
    assert_eq!(action, elsewhere("c"));
    let left = json!({ "url": URL, "tabs": [active["tabs"][0]] });
    service.reply(call, &seen(&left, "d"), false, &JPEG).await;
    assert_eq!(viewer.answer().await, framed(&left));
    assert_eq!(viewer.0.bytes().await, JPEG);
    for _ in 0..3 {
        viewer.send(&json!({ "type": "shown" })).await;
    }
    let old = service.look(bot, "d").await;

    // Whoever takes control sees what the input goes to.
    viewer.send(&view(Some("t2"))).await;
    let (elsewhere, _) = service.task(bot).await;
    assert_eq!(viewer.ask(&json!({ "type": "take" })).await, ok());
    let call = service.look(bot, "").await;
    drop((old, elsewhere));

    // Closing a tab the viewer does not see is an action like any other.
    let close = json!({ "type": "close_tab", "tab": "t2" });
    viewer.send(&close).await;
    let (closing, action) = service.task(bot).await;
    assert_eq!(action, close);
    service.reply(closing, "", false, &[]).await;
    assert_eq!(viewer.answer().await, ok());
    drop(call);
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_thumbnail_needs_no_control_and_changes_nothing() {
    let setup = Setup::start().await;
    let bot = setup.bot;
    let node = setup.node().await;
    let (link, _) = MockNode::connect(setup.harness.addr(), &node.key).await;
    let service = Backend::Default(setup.browser.serve());
    let thumbnail = json!({ "type": "thumbnail", "tab": "t2" });
    let mut bots = vec![bot];
    for n in 1..nodes::MAX_TASKS {
        let name = format!("Browser {n}");
        bots.push(add_bot(&setup.harness.pool, setup.device.id, &name).await);
    }
    for (target, mut link) in [
        (Target::Node(node.id), Backend::Node(Box::new(link))),
        (Target::Default, service),
    ] {
        let mut viewer = setup.view(target).await;
        viewer.watch().await;
        let call = link.look(bot, "").await;
        link.show(call, "a", &JPEG).await;
        viewer.sees(&JPEG).await;
        let look = link.look(bot, "a").await;

        // As many calls as there are places for the bots, each of which has
        // one at a time.
        let snapshot = json!({ "type": "snapshot" });
        let mut running = Vec::new();
        for &bot in &bots {
            let agent = setup.agent_of(bot, target, snapshot.clone());
            running.push((agent, link.task(bot).await.0));
        }
        viewer.send(&thumbnail).await;
        let (call, action) = link.task(bot).await;
        assert_eq!(action, thumbnail);
        link.reply(call, r#"{"tab":"t2"}"#, false, &LATER).await;
        assert_eq!(viewer.answer().await, thumbnail);
        assert_eq!(viewer.0.bytes().await, LATER);
        for (agent, call) in running {
            link.reply(call, "@e1", false, &[]).await;
            agent.await.expect("joined").expect("answered");
        }

        // Neither did it, nor one that fails, make the picture too old.
        viewer.send(&thumbnail).await;
        let (call, _) = link.task(bot).await;
        link.reply(call, "that tab is not open any more", true, &[])
            .await;
        assert_eq!(viewer.answer().await, error("unavailable"));
        link.show(look, "b", &LATER).await;
        viewer.sees(&LATER).await;
        link.look(bot, "b").await;
    }
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_lock_withholds_a_thumbnail_even_when_it_is_lifted() {
    let setup = Setup::start().await;
    let mut service = Backend::Default(setup.browser.serve());
    let mut viewer = setup.view(Target::Default).await;
    // Which protects the browser from now on.
    for request in ["take", "release"] {
        assert_eq!(viewer.ask(&json!({ "type": request })).await, ok());
    }
    viewer
        .send(&json!({ "type": "thumbnail", "tab": "t2" }))
        .await;
    let (call, _) = service.task(setup.bot).await;
    sqlx::query("UPDATE croffle.vault_control SET epoch = epoch + 1")
        .execute(&setup.harness.pool)
        .await
        .expect("lock and unlock");
    service.reply(call, r#"{"tab":"t2"}"#, false, &JPEG).await;
    viewer.ended("forbidden", POLICY).await;
    setup.harness.finish().await;
}

/// Its app offers none of this, since it names no tab, but may be asked by
/// another one.
#[tokio::test]
async fn a_browser_without_other_tabs_goes_on_with_the_active_one() {
    let setup = Setup::start().await;
    let bot = setup.bot;
    let mut service = Backend::Default(setup.browser.serve());
    let mut viewer = setup.view(Target::Default).await;
    viewer.send(&view(Some("t2"))).await;
    viewer.watch().await;
    let (call, action) = service.task(bot).await;
    assert_eq!(action, json!({ "type": "watch", "seen": "", "tab": "t2" }));
    let refusal = "seen must be the text of at most 64 bytes from the last answer, or empty";
    service.reply(call, refusal, true, &[]).await;
    let call = service.look(bot, "").await;
    service.show(call, "a", &JPEG).await;
    viewer.sees(&JPEG).await;
    let look = service.look(bot, "a").await;
    viewer
        .send(&json!({ "type": "thumbnail", "tab": "t2" }))
        .await;
    let (call, _) = service.task(bot).await;
    service.reply(call, UNKNOWN, true, &[]).await;
    assert_eq!(viewer.answer().await, error("unavailable"));
    service.show(look, "b", &LATER).await;
    viewer.sees(&LATER).await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn pictures_alone_do_not_keep_the_views_of_a_browser() {
    let setup = Setup::start().await;
    let bot = setup.bot;
    let (mut viewer, mut service) = in_control(&setup).await;
    let mut other = setup.view(Target::Default).await;
    let used = Instant::now();
    let mut look = service.look(bot, "").await;
    let mut pictures = 0;
    while used.elapsed() + STEP + MARGIN < INACTIVE_AFTER {
        pictures += 1;
        let seen = pictures.to_string();
        service.show(look, &seen, &JPEG).await;
        viewer.sees(&JPEG).await;
        viewer.send(&json!({ "type": "shown" })).await;
        look = service.look(bot, &seen).await;
        pass(STEP).await;
        viewer.hears_the_engine().await;
        other.hears_the_engine().await;
    }
    assert!(setup.held(Target::Default));

    // Control given back with the one view does not keep the other.
    pass(STEP + MARGIN).await;
    viewer.ended(IDLE, NORMAL).await;
    other.ended(IDLE, NORMAL).await;
    setup.until_held(Target::Default, false).await;
    drop(look);
    let next = tokio::time::timeout(QUIET, service.task(bot)).await;
    assert!(next.is_err(), "nobody looks any more");
    setup.harness.finish().await;
}

#[tokio::test]
async fn what_the_bot_and_a_viewer_do_keeps_a_view() {
    let setup = Setup::start().await;
    let bot = setup.bot;
    let mut service = Backend::Default(setup.browser.serve());
    let mut viewer = setup.view(Target::Default).await;

    // An action counts for as long as it runs, and the time starts at its end.
    viewer.nears_the_end(Instant::now()).await;
    let running = setup.agent(Target::Default, json!({ "type": "snapshot" }));
    let (call, _) = service.task(bot).await;
    for _ in 0..2 {
        pass(STEP).await;
        viewer.hears_the_engine().await;
    }
    service.reply(call, "@e1", false, &[]).await;
    running.await.expect("joined").expect("answered");

    for request in [
        json!({ "type": "take" }),
        json!({ "type": "type", "text": "hi" }),
        json!({ "type": "release" }),
    ] {
        viewer.nears_the_end(Instant::now()).await;
        viewer.send(&request).await;
        if request["type"] == "type" {
            let (call, action) = service.task(bot).await;
            assert_eq!(action, request);
            service.reply(call, "", false, &[]).await;
        }
        assert_eq!(viewer.answer().await, ok());
    }
    viewer.nears_the_end(Instant::now()).await;
    pass(STEP + MARGIN).await;
    viewer.ended(IDLE, NORMAL).await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn many_viewers_look_without_taking_the_bots_places() {
    let setup = Setup::start().await;
    let bot = setup.bot;
    let node = setup.node().await;
    let (link, _) = MockNode::connect(setup.harness.addr(), &node.key).await;
    let service = Backend::Default(setup.browser.serve());
    for (target, mut link) in [
        (Target::Node(node.id), Backend::Node(Box::new(link))),
        (Target::Default, service),
    ] {
        let mut viewers = Vec::new();
        let mut looks = Vec::new();
        for _ in 0..=nodes::MAX_TASKS {
            let mut viewer = setup.view(target).await;
            viewer.watch().await;
            looks.push(link.look(bot, "").await);
            viewers.push(viewer);
        }
        let snapshot = json!({ "type": "snapshot" });
        let running = setup.agent(target, snapshot.clone());
        let (call, action) = link.task(bot).await;
        assert_eq!(action, snapshot);
        link.reply(call, "@e1", false, &[]).await;
        running.await.expect("joined").expect("answered");
        for (look, viewer) in looks.into_iter().zip(&mut viewers) {
            link.show(look, "a", &JPEG).await;
            viewer.sees(&JPEG).await;
        }
    }
    setup.harness.finish().await;
}
