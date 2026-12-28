//! `/browser@<node-id>` of AI turns against real node links and `/browser`
//! against the default browser's service: an approval holds for the browser
//! it was asked for and shows no private text, page text reaches the CLI
//! alone and an image also the devices that watch the chat, live and beside
//! its call, each bot acts only in its own browser, an action waits
//! while the user controls that browser, and an `ai_screen` event names the
//! browser once it has the agent's action, never for what a viewer does.
//! Neither the default browser nor a node ever stands in for the other.

use croffle_engine::ai::tools::{BROWSE_FAILED, BROWSED};
use croffle_engine::node_wire::BROWSER;
use croffle_engine::nodes::browser::Target;
use croffle_engine::socket::PROTOCOL;
use croffle_engine::viewer::READY;
use croffle_proto::encode_envelope;
use croffle_proto::v1::envelope::Payload;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::SEC_WEBSOCKET_PROTOCOL;

use super::screenshot_socket::Shots;
use super::*;
use crate::support::{BrowserCall, BrowserService};

/// Actions in the default browser; [`on`] names a node's instead.
const SNAPSHOT: &str = r#"/browser {"type":"snapshot"}"#;
const CLICK: &str = r#"/browser {"type":"click","ref":"@e1"}"#;

/// The `/browser` action `action`, in the bot's browser on `node`.
fn on(node: i64, action: &str) -> String {
    let body = action.strip_prefix("/browser ").expect("a browser action");
    format!("/browser@{node} {body}")
}

/// Pairs and links a node granted and offering only the browser.
async fn browser_node(setup: &Setup, host: u8) -> (i64, Node) {
    let node = pair(setup.pool(), Kind::Node, host).await;
    nodes::grant(setup.pool(), node.id, BROWSER)
        .await
        .expect("grant");
    let (ws, _) = connect_async(format!("ws://{}/node", setup.harness.addr()))
        .await
        .expect("upgrade accepted");
    let mut link = Node(ws);
    link.send(Frame {
        kind: "auth".to_owned(),
        text: node.key,
        scopes: BROWSER,
        ..Frame::default()
    })
    .await;
    let ready = link.next().await;
    assert_eq!((ready.kind.as_str(), ready.scopes), ("ready", BROWSER));
    (node.id, link)
}

/// The next task of `node`, which must be a browser call for `bot`;
/// answers its ID and action.
async fn browser_task(node: &mut Node, bot: i64) -> (u64, Value) {
    let (id, name, arguments) = node.task().await;
    assert_eq!(name, "browser");
    let action = arguments["action"].clone();
    assert_eq!(arguments, json!({ "bot_id": bot, "action": action }));
    (id, action)
}

/// The next call of the default browser, which must be for `bot`.
async fn service_call(service: &BrowserService, bot: i64) -> BrowserCall {
    let call = service.next().await;
    assert_eq!(call.bot, bot);
    call
}

/// A viewer of one bot's browser.
pub(super) struct Viewer(Ws);

impl Viewer {
    pub(super) async fn connect(setup: &Setup, target: Target) -> Self {
        let path = match target {
            Target::Default => format!("/api/browser/{}", setup.bot),
            Target::Node(node) => format!("/api/nodes/{node}/browser/{}", setup.bot),
        };
        let mut request = format!("ws://{}{path}", setup.harness.addr())
            .into_client_request()
            .expect("valid client request");
        request
            .headers_mut()
            .insert(SEC_WEBSOCKET_PROTOCOL, HeaderValue::from_static(PROTOCOL));
        let (ws, _) = connect_async(request).await.expect("viewer upgrade");
        let mut viewer = Self(ws);
        let envelope = v1::Envelope {
            payload: Some(Payload::Authenticate(v1::Authenticate {
                key: setup.other.key.clone(),
                cursor: 0,
            })),
        };
        let bytes = encode_envelope(&envelope).expect("valid envelope");
        viewer
            .0
            .send(Message::Binary(bytes.into()))
            .await
            .expect("authenticate");
        viewer
    }

    pub(super) async fn open(setup: &Setup, target: Target) -> Self {
        let mut viewer = Self::connect(setup, target).await;
        assert_eq!(viewer.next().await, Message::Binary(READY.into()));
        viewer
    }

    pub(super) async fn next(&mut self) -> Message {
        loop {
            let message = tokio::time::timeout(WAIT, self.0.next())
                .await
                .expect("viewer frame in time")
                .expect("viewer stays open")
                .expect("viewer frame");
            if !matches!(message, Message::Ping(_) | Message::Pong(_)) {
                return message;
            }
        }
    }

    pub(super) async fn send(&mut self, kind: &str) {
        self.0
            .send(Message::Text(json!({ "type": kind }).to_string().into()))
            .await
            .expect("send request");
    }

    /// The next message, which must be a text answer of type `kind`.
    async fn answered(&mut self, kind: &str) {
        let Message::Text(answer) = self.next().await else {
            panic!("{kind}: expected a text answer");
        };
        let answer: Value = serde_json::from_str(&answer).expect("answer is JSON");
        assert_eq!(answer["type"], kind, "{answer}");
    }

    /// Sends a request that must be answered `ok`.
    pub(super) async fn ask(&mut self, kind: &str) {
        self.send(kind).await;
        self.answered("ok").await;
    }
}

#[tokio::test]
async fn an_approval_holds_for_its_node_and_shows_no_private_text() {
    let setup = Setup::start().await;
    let (device, other, bot) = (setup.device.id, setup.other.id, setup.bot);
    let (node, mut link) = browser_node(&setup, 4).await;
    let browser = format!("{}:{node}:browser", setup.turn);

    let fill = on(
        node,
        r#"/browser {"type":"fill","ref":"@e2","text":"my diagnosis"}"#,
    );
    let task = setup.spawn(setup.turn, &fill);
    let filled = setup.pending(setup.turn, 0).await;
    // A second browser that links meanwhile changes nothing for the call
    // already asked for.
    let (second, _second_link) = browser_node(&setup, 5).await;
    assert_eq!(setup.screens().await, [], "a pending action uses no screen");
    assert_eq!(setup.chat.decide(other, filled, true).await, Ok(None));
    let (id, action) = browser_task(&mut link, bot).await;
    assert_eq!(
        setup.screen_shown(1).await,
        (bot, setup.session, other, 0, browser.clone())
    );
    assert!(!task.is_finished(), "the node has not answered yet");
    assert_eq!(
        action,
        json!({ "type": "fill", "ref": "@e2", "text": "my diagnosis" })
    );
    link.answer(id, "filled my diagnosis", false).await;
    assert_eq!(finished(task).await, Ok("filled my diagnosis".to_owned()));

    // Looking needs an approval as well; a denied one reaches no node.
    let open =
        format!(r#"/browser@{second} {{"type":"open","url":"https://example.com/a?q=illness"}}"#);
    let task = setup.spawn(setup.turn, &open);
    let denied = setup.pending(setup.turn, filled).await;
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    let screenshot = format!(r#"/browser@{node} {{"type":"screenshot"}}"#);
    let task = setup.spawn_output(&screenshot);
    let shot = setup.pending(setup.turn, denied).await;
    assert_eq!(setup.chat.decide(other, shot, true).await, Ok(None));
    let (id, action) = browser_task(&mut link, bot).await;
    assert_eq!(action, json!({ "type": "screenshot" }));
    let image = png();
    link.answer_with(id, "Private page", false, image.clone())
        .await;
    let output = finished(task).await.expect("screenshot");
    let asked = setup.newest("approval_requested").await;
    offers(&output.text, "Private page", asked);
    assert_eq!(
        output.image,
        Some(Image {
            mime: "image/png",
            data: STANDARD.encode(&image),
        })
    );

    let filled_text = format!(
        "/browser@{node} {}",
        json!({ "type": "fill", "ref": "@e2", "text": "(12 characters, not shown)" })
    );
    let opened_text = format!(
        "/browser@{second} {}",
        json!({ "type": "open", "url": "https://example.com/a?(not shown)" })
    );
    assert_eq!(
        setup.log().await,
        [
            entry("approval_requested", filled, device, &filled_text),
            entry("approval_approved", filled, other, ""),
            entry(AI_SCREEN, 0, other, &browser),
            entry("result", filled, other, BROWSED),
            entry("approval_requested", denied, device, &opened_text),
            entry("approval_denied", denied, other, ""),
            entry("approval_requested", shot, device, &screenshot),
            entry("approval_approved", shot, other, ""),
            entry(AI_SCREEN, 0, other, &browser),
            entry("result", shot, other, BROWSED),
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn each_bot_acts_in_its_own_browser_and_only_the_action_type_is_logged() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, bot) = (setup.device.id, setup.bot);
    let (node, mut link) = browser_node(&setup, 4).await;
    let browser = format!("{}:{node}:browser", setup.turn);

    // Another bot's turn reaches the same node as itself.
    let (second, session, turn) = setup.chat_of("second").await;
    let task = setup.spawn_in(second, session, turn, &on(node, SNAPSHOT));
    let (id, _) = browser_task(&mut link, second).await;
    assert_eq!(
        setup.screen_shown(1).await,
        (second, session, device, 0, format!("{turn}:{node}:browser"))
    );
    link.answer(id, "second", false).await;
    assert_eq!(finished(task).await, Ok("second".to_owned()));

    // One credential-shaped line does not cost the agent the whole page.
    let task = setup.spawn(setup.turn, &on(node, r#"/browser {"type":"read"}"#));
    let (id, _) = browser_task(&mut link, bot).await;
    let page = format!("Welcome\nkey {}\nBye", fake_credential());
    link.answer(id, &page, false).await;
    let text = finished(task).await.expect("read");
    assert!(
        text.starts_with("Welcome\n") && text.ends_with("\nBye"),
        "{text}"
    );
    assert!(!text.contains(&fake_credential()), "{text}");

    let task = setup.spawn(setup.turn, &on(node, CLICK));
    let (id, _) = browser_task(&mut link, bot).await;
    link.answer(id, "stale ref", true).await;
    assert_eq!(finished(task).await, Ok("error: stale ref".to_owned()));

    // A node without the browser grant, and one that does not exist.
    let desktop = on(setup.node.id, SNAPSHOT);
    assert_eq!(setup.execute(&desktop).await, Err(Fault::Forbidden));
    let unknown = on(node + 100, SNAPSHOT);
    assert_eq!(setup.execute(&unknown).await, Err(Fault::Invalid));
    setup.probe().await;

    let mut log = setup.log().await;
    log.truncate(log.len() - 2);
    assert_eq!(
        log,
        [
            entry("ai_tool", 0, device, &format!("/browser@{node} read")),
            entry(AI_SCREEN, 0, device, &browser),
            entry("result", 0, device, BROWSED),
            entry("ai_tool", 0, device, &format!("/browser@{node} click")),
            entry(AI_SCREEN, 0, device, &browser),
            entry("result", 0, device, BROWSE_FAILED),
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn an_action_waits_while_the_user_controls_the_browser() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let bot = setup.bot;
    let (node, mut link) = browser_node(&setup, 4).await;
    let mut viewer = Viewer::open(&setup, Target::Node(node)).await;

    // What the user watches and does is no use by the turn.
    viewer.send("frame").await;
    let (id, action) = browser_task(&mut link, bot).await;
    assert_eq!(action, json!({ "type": "frame" }));
    let page = json!({ "url": "https://example.com/", "tabs": [] }).to_string();
    link.answer_with(id, &page, false, png()).await;
    viewer.answered("frame").await;
    assert_eq!(viewer.next().await, Message::Binary(png().into()));
    viewer.ask("take").await;
    viewer.send("reload").await;
    let (id, action) = browser_task(&mut link, bot).await;
    assert_eq!(action, json!({ "type": "reload" }));
    link.answer(id, "", false).await;
    viewer.answered("ok").await;

    // Another turn ends while its action waits: nothing is ever sent.
    let ended = setup.turn + 1;
    setup.update(ended, false, HOUR).await;
    let task = setup.spawn(ended, &on(node, SNAPSHOT));
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(!task.is_finished(), "the user has control");
    setup.update(ended, true, HOUR).await;
    assert_eq!(finished(task).await, Err(Fault::Conflict));
    setup.update(setup.turn, false, HOUR).await;

    // A click aimed at the page before the takeover is refused once control
    // is returned; a new snapshot runs, and then a click does.
    let task = setup.spawn(setup.turn, &on(node, CLICK));
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(!task.is_finished(), "the user has control");
    viewer.ask("release").await;
    assert_eq!(finished(task).await, Err(Fault::Conflict));
    let open = r#"/browser {"type":"open","url":"https://example.com/search?q=coffee"}"#;
    let new_tab = r#"/browser {"type":"new_tab","url":"https://example.com/"}"#;
    for action in [open, new_tab] {
        assert_eq!(
            setup.execute(&on(node, action)).await,
            Err(Fault::Conflict),
            "{action}"
        );
    }
    assert_eq!(setup.screens().await, [], "no action of the turn was sent");
    for (count, action, sent) in [
        (1, r#"/browser {"type":"tabs"}"#, json!({ "type": "tabs" })),
        (
            2,
            open,
            json!({ "type": "resume", "url": "https://example.com/search?q=coffee" }),
        ),
        (3, SNAPSHOT, json!({ "type": "snapshot" })),
        (4, CLICK, json!({ "type": "click", "ref": "@e1" })),
    ] {
        let task = setup.spawn(setup.turn, &on(node, action));
        let (id, action) = browser_task(&mut link, bot).await;
        assert_eq!(action, sent);
        assert_eq!(
            setup.screen_shown(count).await.4,
            format!("{}:{node}:browser", setup.turn)
        );
        link.answer(id, "done", false).await;
        assert_eq!(finished(task).await, Ok("done".to_owned()));
    }
    setup.harness.finish().await;
}

/// Refs from before the turn moved to another page reach no node; a second
/// tab of the same address, asked for as such, always opens.
#[tokio::test]
async fn refs_of_an_earlier_page_are_refused_and_new_tabs_are_not() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, bot) = (setup.device.id, setup.bot);
    let (node, mut link) = browser_node(&setup, 4).await;
    let open = r#"/browser {"type":"open","url":"https://example.com/search?q=coffee"}"#;
    let new_tab = r#"/browser {"type":"new_tab","url":"https://example.com/search?q=coffee"}"#;

    let task = setup.spawn(setup.turn, &on(node, open));
    let (id, _) = browser_task(&mut link, bot).await;
    link.answer(id, "opened", false).await;
    assert_eq!(finished(task).await, Ok("opened".to_owned()));
    let answer = setup.execute(&on(node, CLICK)).await.expect("a reason");
    assert!(
        answer.starts_with("error: conflict. Nothing was sent."),
        "{answer}"
    );
    let task = setup.spawn(setup.turn, &on(node, new_tab));
    let (id, action) = browser_task(&mut link, bot).await;
    assert_eq!(action["type"], "new_tab");
    link.answer(id, "opened", false).await;
    assert_eq!(finished(task).await, Ok("opened".to_owned()));

    let calls: Vec<_> = setup
        .log()
        .await
        .into_iter()
        .filter(|(kind, ..)| kind == "ai_tool" || kind == "error")
        .collect();
    let site = r#"{"host":"example.com"}"#;
    assert_eq!(
        calls,
        [
            entry(
                "ai_tool",
                0,
                device,
                &format!("/browser@{node} open {site}")
            ),
            entry("ai_tool", 0, device, &format!("/browser@{node} click")),
            entry("error", 0, device, "conflict"),
            entry(
                "ai_tool",
                0,
                device,
                &format!("/browser@{node} new_tab {site}")
            ),
        ]
    );
    setup.harness.finish().await;
}

/// The log names the public site of an opened page and nothing else of its
/// address. A page whose host it leaves out is opened all the same.
#[tokio::test]
async fn an_opened_page_is_logged_by_its_public_host_alone() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, bot) = (setup.device.id, setup.bot);
    let service = setup.browser.serve();
    let public = "https://www.example.com:8443/me/a?q=illness#top";
    let subdomain = "https://docs.example.com/me/a?q=illness";
    let private = "http://192.168.0.7:8080/me?q=illness";

    // The agent's `open` goes to a browser as `resume`.
    for (kind, sent, url) in [
        ("open", "resume", public),
        ("new_tab", "new_tab", public),
        ("new_tab", "new_tab", subdomain),
        ("open", "resume", private),
    ] {
        let action = json!({ "type": kind, "url": url });
        let task = setup.spawn(setup.turn, &format!("/browser {action}"));
        let call = service_call(&service, bot).await;
        assert_eq!(call.action, json!({ "type": sent, "url": url }));
        call.answer("opened", false, &[]).await;
        assert_eq!(finished(task).await, Ok("opened".to_owned()));
    }

    let log = setup.log().await;
    for private in ["://", "8443", "/me", "illness", "docs.", "192.168"] {
        assert!(
            log.iter().all(|(.., text)| !text.contains(private)),
            "{private}: {log:?}"
        );
    }
    let labels: Vec<_> = log
        .into_iter()
        .filter(|(kind, ..)| kind == "ai_tool")
        .collect();
    assert_eq!(
        labels,
        [
            r#"/browser open {"host":"www.example.com"}"#,
            r#"/browser new_tab {"host":"www.example.com"}"#,
            "/browser new_tab",
            "/browser open",
        ]
        .map(|label| entry("ai_tool", 0, device, label))
    );
    setup.harness.finish().await;
}

/// A turn cancelled while its action is on the way to the node logs the
/// outcome, but no browser after its ending.
#[tokio::test]
async fn a_turn_that_ended_meanwhile_names_no_browser() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let device = setup.device.id;
    let (node, mut link) = browser_node(&setup, 4).await;
    // Cancels the turn right after its last check before the dispatch, in
    // the transaction that logs the action.
    sqlx::raw_sql(
        "CREATE FUNCTION croffle.cancel_turn() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN \
             UPDATE croffle.sessions SET cancel_requested = true WHERE id = NEW.session_id; \
             RETURN NULL; \
         END $$; \
         CREATE TRIGGER cancel_turn AFTER INSERT ON croffle.events \
         FOR EACH ROW WHEN (NEW.kind = 'ai_tool') \
         EXECUTE FUNCTION croffle.cancel_turn()",
    )
    .execute(setup.pool())
    .await
    .expect("cancel turns that act");

    let task = setup.spawn(setup.turn, &on(node, SNAPSHOT));
    let (id, _) = browser_task(&mut link, setup.bot).await;
    link.answer(id, "page", false).await;
    assert_eq!(finished(task).await, Ok("page".to_owned()));
    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, &format!("/browser@{node} snapshot")),
            entry("result", 0, device, BROWSED),
        ]
    );
    setup.harness.finish().await;
}

/// Without any node the default browser asks for the same approvals, shows
/// the same little of them, and names itself without a node.
#[tokio::test]
async fn the_default_browser_needs_an_approval_but_no_node() {
    let setup = Setup::start().await;
    let (device, other, bot) = (setup.device.id, setup.other.id, setup.bot);
    Auth::new(setup.pool().clone())
        .revoke(setup.node.id)
        .await
        .expect("revoke the only node");
    let service = setup.browser.serve();
    assert_eq!(setup.hub.nodes(setup.pool()).await, Ok(vec![]));
    let browser = format!("{}:browser", setup.turn);

    let fill = r#"/browser {"type":"fill","ref":"@e2","text":"my diagnosis"}"#;
    let task = setup.spawn(setup.turn, fill);
    let filled = setup.pending(setup.turn, 0).await;
    service.idle().await;
    assert_eq!(setup.screens().await, [], "a pending action uses no screen");
    assert_eq!(setup.chat.decide(other, filled, true).await, Ok(None));
    let call = service_call(&service, bot).await;
    assert_eq!(
        call.action,
        json!({ "type": "fill", "ref": "@e2", "text": "my diagnosis" })
    );
    assert_eq!(
        setup.screen_shown(1).await,
        (bot, setup.session, other, 0, browser.clone())
    );
    assert!(!task.is_finished(), "the browser has not answered yet");
    call.answer("filled my diagnosis", false, &[]).await;
    assert_eq!(finished(task).await, Ok("filled my diagnosis".to_owned()));

    // A denied action never reaches the service.
    let task = setup.spawn(setup.turn, SNAPSHOT);
    let denied = setup.pending(setup.turn, filled).await;
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    service.idle().await;

    let screenshot = r#"/browser {"type":"screenshot"}"#;
    let task = setup.spawn_output(screenshot);
    let shot = setup.pending(setup.turn, denied).await;
    assert_eq!(setup.chat.decide(other, shot, true).await, Ok(None));
    let call = service_call(&service, bot).await;
    assert_eq!(call.action, json!({ "type": "screenshot" }));
    let image = png();
    call.answer("Private page", false, &image).await;
    let output = finished(task).await.expect("screenshot");
    let asked = setup.newest("approval_requested").await;
    offers(&output.text, "Private page", asked);
    assert_eq!(
        output.image,
        Some(Image {
            mime: "image/png",
            data: STANDARD.encode(&image),
        })
    );

    let filled_text = format!(
        "/browser {}",
        json!({ "type": "fill", "ref": "@e2", "text": "(12 characters, not shown)" })
    );
    assert_eq!(
        setup.log().await,
        [
            entry("approval_requested", filled, device, &filled_text),
            entry("approval_approved", filled, other, ""),
            entry(AI_SCREEN, 0, other, &browser),
            entry("result", filled, other, BROWSED),
            entry("approval_requested", denied, device, SNAPSHOT),
            entry("approval_denied", denied, other, ""),
            entry("approval_requested", shot, device, screenshot),
            entry("approval_approved", shot, other, ""),
            entry(AI_SCREEN, 0, other, &browser),
            entry("result", shot, other, BROWSED),
        ]
    );
    setup.harness.finish().await;
}

/// A frame of a call that must send none would come before the expected one.
#[tokio::test]
async fn watching_devices_get_the_screenshots_of_both_browsers_with_their_calls() {
    const SCREENSHOT: &str = r#"/browser {"type":"screenshot"}"#;
    /// Start of image, a marker, end of image.
    const JPEG: [u8; 6] = [0xff, 0xd8, 0xff, 0xe0, 0xff, 0xd9];
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let bot = setup.bot;
    let service = setup.browser.serve();
    let (node, mut link) = browser_node(&setup, 4).await;
    let mut shots = Shots::open(&setup, setup.session, &setup.other.key).await;

    let task = setup.spawn_output(SCREENSHOT);
    let call = service_call(&service, bot).await;
    call.answer("page", false, &png()).await;
    assert!(finished(task).await.expect("screenshot").image.is_some());
    let called = setup.newest("ai_tool").await;
    assert_eq!(shots.next().await, (called, 1, png()));

    // The same picture again, a failure, and text alone show nothing.
    for (action, failed, image) in [
        (SCREENSHOT, false, png()),
        (SCREENSHOT, true, vec![]),
        (SNAPSHOT, false, vec![]),
    ] {
        let task = setup.spawn_output(action);
        let call = service_call(&service, bot).await;
        call.answer("page", failed, &image).await;
        assert_eq!(finished(task).await.expect("an answer").image, None);
    }

    setup.store_approvals(bot, &["computer"]).await;
    let task = setup.spawn_output(&on(node, SCREENSHOT));
    let approval = setup.pending(setup.turn, 0).await;
    assert_eq!(
        setup.chat.decide(setup.other.id, approval, true).await,
        Ok(None)
    );
    let (id, _) = browser_task(&mut link, bot).await;
    link.answer_with(id, "page", false, JPEG.to_vec()).await;
    assert!(finished(task).await.expect("screenshot").image.is_some());
    let asked = setup.newest("approval_requested").await;
    assert_eq!(shots.next().await, (asked, 1, JPEG.to_vec()));
    setup.harness.finish().await;
}

/// The default browser and one on a node are two browsers of the bot, each
/// with its own page and its own control.
#[tokio::test]
async fn control_of_the_default_browser_leaves_the_one_on_a_node_alone() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    setup.turn = super::manage_tools::caused(&setup, setup.session, &[setup.bot], "user").await[0];
    let (device, bot) = (setup.device.id, setup.bot);
    let service = setup.browser.serve();
    let (node, mut link) = browser_node(&setup, 4).await;
    let mut viewer = Viewer::open(&setup, Target::Default).await;
    viewer.ask("take").await;

    // The turn waits for the default browser and works on the node meanwhile.
    let waiting = setup.spawn(setup.turn, r#"/browser {"type":"reload"}"#);
    let approval = setup.pending(setup.turn, 0).await;
    assert_eq!(setup.chat.decide(device, approval, true).await, Ok(None));
    let task = setup.spawn(setup.turn, &on(node, SNAPSHOT));
    let (id, _) = browser_task(&mut link, bot).await;
    link.answer(id, "on the node", false).await;
    assert_eq!(finished(task).await, Ok("on the node".to_owned()));
    service.idle().await;
    assert!(!waiting.is_finished(), "the user has control");
    viewer.ask("release").await;
    assert_eq!(finished(waiting).await, Err(Fault::Conflict));

    // The node's snapshot does not count as a look at the default browser.
    let answer = setup.execute(CLICK).await.expect("a reason");
    assert!(
        answer.starts_with("error: conflict. Nothing was sent."),
        "{answer}"
    );
    for (action, sent) in [
        (SNAPSHOT, json!({ "type": "snapshot" })),
        (CLICK, json!({ "type": "click", "ref": "@e1" })),
    ] {
        let task = setup.spawn(setup.turn, action);
        if action == CLICK {
            let next = setup.pending(setup.turn, approval).await;
            assert_eq!(setup.chat.decide(device, next, true).await, Ok(None));
        }
        let call = service_call(&service, bot).await;
        assert_eq!(call.action, sent);
        call.answer("on the default", false, &[]).await;
        assert_eq!(finished(task).await, Ok("on the default".to_owned()));
    }
    // Nor did the user's control of the default browser touch the node's.
    let task = setup.spawn(setup.turn, &on(node, CLICK));
    let (id, action) = browser_task(&mut link, bot).await;
    assert_eq!(action, json!({ "type": "click", "ref": "@e1" }));
    link.answer(id, "on the node", false).await;
    assert_eq!(finished(task).await, Ok("on the node".to_owned()));

    let on_default = format!("{}:browser", setup.turn);
    let on_node = format!("{}:{node}:browser", setup.turn);
    let screens: Vec<String> = setup
        .screens()
        .await
        .into_iter()
        .map(|(.., text)| text)
        .collect();
    assert_eq!(
        screens,
        [&on_node, &on_default, &on_default, &on_node].map(String::as_str)
    );
    let labels: Vec<_> = setup
        .log()
        .await
        .into_iter()
        .filter(|(kind, ..)| kind == "ai_tool")
        .collect();
    let node_click = format!("/browser@{node} click");
    let node_snapshot = format!("/browser@{node} snapshot");
    // The default reload and fresh click have approval events instead;
    // the refused stale ref remains an ordinary tool failure.
    assert_eq!(
        labels,
        [
            entry("ai_tool", 0, device, &node_snapshot),
            entry("ai_tool", 0, device, "/browser click"),
            entry("ai_tool", 0, device, "/browser snapshot"),
            entry("ai_tool", 0, device, &node_click),
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn an_approval_does_not_outlast_the_choice_of_a_nodes_bots() {
    let setup = Setup::start().await;
    let (node, mut link) = browser_node(&setup, 4).await;
    let snapshot = on(node, SNAPSHOT);
    let task = setup.spawn(setup.turn, &snapshot);
    let asked = setup.pending(setup.turn, 0).await;
    sqlx::query("UPDATE croffle.node_grants SET bot_ids = '{}' WHERE node_id = $1")
        .bind(node)
        .execute(setup.pool())
        .await
        .expect("close the node to every bot");
    assert_eq!(
        setup.chat.decide(setup.other.id, asked, true).await,
        Ok(None)
    );
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    // From then on it is refused before anyone is asked.
    assert_eq!(setup.execute(&snapshot).await, Err(Fault::Forbidden));
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals");
    assert_eq!(approvals, 1);
    assert_eq!(setup.screens().await, []);
    assert!(
        tokio::time::timeout(Duration::from_millis(300), link.next())
            .await
            .is_err(),
        "nothing reached the node"
    );
    setup.harness.finish().await;
}

/// An unusable browser fails the call and leaves no trace; the other one is
/// never used instead.
#[tokio::test]
async fn an_unavailable_browser_is_never_replaced_by_the_other() {
    let setup = Setup::start().await;
    let (_, mut link) = browser_node(&setup, 4).await;
    // Nobody serves the default browser yet.
    assert_eq!(setup.execute(SNAPSHOT).await, Err(Fault::Unavailable));

    let service = setup.browser.serve();
    let offline = pair(setup.pool(), Kind::Node, 5).await;
    nodes::grant(setup.pool(), offline.id, BROWSER)
        .await
        .expect("grant");
    for (node, fault) in [
        (offline.id, Fault::Unavailable),
        (setup.node.id, Fault::Forbidden),
    ] {
        assert_eq!(setup.execute(&on(node, SNAPSHOT)).await, Err(fault));
    }
    service.idle().await;

    // The service went away.
    drop(service);
    assert_eq!(setup.execute(SNAPSHOT).await, Err(Fault::Unavailable));
    assert!(
        tokio::time::timeout(Duration::from_millis(300), link.next())
            .await
            .is_err(),
        "nothing reached the node"
    );
    assert_eq!(setup.log().await, []);
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0);
    setup.harness.finish().await;
}
