//! `/browser@<node-id>` of AI turns against real node links and `/browser`
//! against the default browser's service: an approval holds for the browser
//! it was asked for and shows no private text, page text reaches the CLI
//! alone and an image also the devices that watch the chat, live and beside
//! its call, each bot acts only in its own browser, an action waits
//! while the user controls that browser, and an `ai_screen` event names the
//! browser once it has the agent's action, never for what a viewer does.
//! Neither the default browser nor a node ever stands in for the other.
//!
//! On Auto the engine reads the page after an action that worked, under the
//! same checks and without an event of its own, and runs several steps in one
//! call only as far as they still fit the page they were planned for.

use croffle_engine::ai::tools::{BROWSE_FAILED, BROWSED};
use croffle_engine::node_wire::BROWSER;
use croffle_engine::nodes::browser::{INACTIVE_AFTER, Target};
use croffle_engine::viewer::{PROTOCOL, READY};
use croffle_proto::encode_media;
use croffle_proto::v1::rpc_media_open::Stream as MediaStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::SEC_WEBSOCKET_PROTOCOL;

use super::screenshot_socket::Shots;
use super::*;
use crate::support::{BrowserCall, BrowserService, MARGIN, STEP, VIEWER_ALIVE, pass};

#[path = "browser_tools/chats.rs"]
mod chats;
#[path = "browser_tools/script.rs"]
mod script;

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

/// Answers the engine's look after an action as a browser from before it.
pub(super) async fn unobserved(service: &BrowserService, bot: i64) {
    let call = service_call(service, bot).await;
    assert_eq!(call.action["type"], "observe");
    call.answer("unknown action type", true, &[]).await;
}

/// The same for the browser on a node.
async fn unobserved_on(node: &mut Node, bot: i64) {
    let (id, action) = browser_task(node, bot).await;
    assert_eq!(action["type"], "observe");
    node.answer(id, "unknown action type", true).await;
}

/// Expects the answer `text` of an action that worked, with the engine's note
/// that the page after it is not shown.
#[track_caller]
pub(super) fn unseen(answer: Result<String, Fault>, text: &str) {
    let answer = answer.expect("the action worked");
    let note = answer.strip_prefix(text).expect("the action's own answer");
    assert!(
        note.starts_with("\n\n[Croffle] ") && note.contains("take a snapshot"),
        "{answer}"
    );
}

/// A viewer of one bot's browser.
pub(super) struct Viewer(Ws);

impl Viewer {
    pub(super) async fn connect(setup: &Setup, target: Target) -> Self {
        let node = match target {
            Target::Default => 0,
            Target::Node(node) => node,
        };
        let mut request = format!("ws://{}/rpc/media", setup.harness.addr())
            .into_client_request()
            .expect("valid client request");
        request
            .headers_mut()
            .insert(SEC_WEBSOCKET_PROTOCOL, HeaderValue::from_static(PROTOCOL));
        let (ws, _) = connect_async(request).await.expect("viewer upgrade");
        let mut viewer = Self(ws);
        let open = v1::RpcMediaOpen {
            key: setup.other.key.clone(),
            stream: Some(MediaStream::Browser(v1::RpcBrowserOpen {
                bot: setup.bot,
                node,
            })),
        };
        let bytes = encode_media(&open).expect("valid media opening");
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
            let alive = matches!(&message, Message::Text(text) if text.as_str() == VIEWER_ALIVE);
            if !alive && !matches!(message, Message::Ping(_) | Message::Pong(_)) {
                return message;
            }
        }
    }

    /// Waits until the engine says that it is there.
    async fn alive(&mut self) {
        let alive = Message::Text(VIEWER_ALIVE.into());
        let heard = async { while self.0.next().await.expect("open").expect("frame") != alive {} };
        tokio::time::timeout(WAIT, heard)
            .await
            .expect("viewer frame in time");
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
        output.images,
        vec![Image {
            mime: "image/png",
            data: STANDARD.encode(&image),
        }]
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

    // The agent gets the page as it is; the log below holds none of it.
    let task = setup.spawn(setup.turn, &on(node, r#"/browser {"type":"read"}"#));
    let (id, _) = browser_task(&mut link, bot).await;
    let page = format!("Welcome\nkey {}\nBye", fake_credential());
    link.answer(id, &page, false).await;
    assert_eq!(finished(task).await, Ok(page));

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
    viewer.send("watch").await;
    let (id, action) = browser_task(&mut link, bot).await;
    assert_eq!(action, json!({ "type": "watch", "seen": "" }));
    let page = json!({ "seen": "a", "url": "https://example.com/", "tabs": [] }).to_string();
    link.answer_with(id, &page, false, png()).await;
    viewer.answered("frame").await;
    assert_eq!(viewer.next().await, Message::Binary(png().into()));
    // The next look stays under way.
    let (_, action) = browser_task(&mut link, bot).await;
    assert_eq!(action, json!({ "type": "watch", "seen": "a" }));
    viewer.send("pause").await;
    viewer.ask("take").await;
    viewer.send("reload").await;
    let (id, action) = browser_task(&mut link, bot).await;
    assert_eq!(action, json!({ "type": "reload" }));
    link.answer(id, "", false).await;
    viewer.answered("ok").await;

    // Another turn ends while its action waits: nothing is ever sent.
    let ended = setup.start_turn(bot, setup.session).await;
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
        if matches!(sent["type"].as_str(), Some("resume" | "click")) {
            unobserved_on(&mut link, bot).await;
            unseen(finished(task).await, "done");
        } else {
            assert_eq!(finished(task).await, Ok("done".to_owned()));
        }
    }
    setup.harness.finish().await;
}

/// A user who took control and left keeps the bot waiting only until the view
/// ends because nobody used the browser.
#[tokio::test]
async fn an_action_goes_on_once_the_view_of_a_user_who_left_has_ended() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    setup.turn = super::manage_tools::caused(&setup, setup.session, &[setup.bot], "user").await[0];
    let service = setup.browser.serve();
    let mut viewer = Viewer::open(&setup, Target::Default).await;
    viewer.ask("take").await;
    let used = tokio::time::Instant::now();
    while used.elapsed() + STEP + MARGIN < INACTIVE_AFTER {
        pass(STEP).await;
        viewer.alive().await;
    }
    // From here on the action waits, across the end of the view.
    let task = setup.spawn(setup.turn, SNAPSHOT);
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(!task.is_finished(), "the user has control");

    pass(STEP + MARGIN).await;
    viewer.answered("error").await;
    let call = service_call(&service, setup.bot).await;
    assert_eq!(call.action, json!({ "type": "snapshot" }));
    call.answer("@e1", false, &[]).await;
    assert_eq!(finished(task).await, Ok("@e1".to_owned()));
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
    unobserved_on(&mut link, bot).await;
    unseen(finished(task).await, "opened");
    let answer = setup.execute(&on(node, CLICK)).await.expect("a reason");
    assert!(
        answer.starts_with("error: conflict. Nothing was sent."),
        "{answer}"
    );
    let task = setup.spawn(setup.turn, &on(node, new_tab));
    let (id, action) = browser_task(&mut link, bot).await;
    assert_eq!(action["type"], "new_tab");
    link.answer(id, "opened", false).await;
    unobserved_on(&mut link, bot).await;
    unseen(finished(task).await, "opened");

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
        unobserved(&service, bot).await;
        unseen(finished(task).await, "opened");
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
    let admin = setup.harness.db.pool().await;
    sqlx::raw_sql(
        "CREATE FUNCTION croffle.cancel_turn() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN \
             UPDATE croffle.sessions SET cancel_requested = true WHERE id = NEW.session_id; \
             RETURN NULL; \
         END $$; \
         CREATE TRIGGER cancel_turn AFTER INSERT ON croffle.event_records \
         FOR EACH ROW WHEN (NEW.kind = 'ai_tool') \
         EXECUTE FUNCTION croffle.cancel_turn()",
    )
    .execute(&admin)
    .await
    .expect("cancel turns that act");
    admin.close().await;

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
    // The approval was for the fill alone, not for a look after it.
    assert_eq!(finished(task).await, Ok("filled my diagnosis".to_owned()));
    service.idle().await;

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
        output.images,
        vec![Image {
            mime: "image/png",
            data: STANDARD.encode(&image),
        }]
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
    assert!(!finished(task).await.expect("screenshot").images.is_empty());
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
        assert!(finished(task).await.expect("an answer").images.is_empty());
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
    assert!(!finished(task).await.expect("screenshot").images.is_empty());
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
    setup.store_approvals(bot, &["computer"]).await;
    let waiting = setup.spawn(setup.turn, r#"/browser {"type":"reload"}"#);
    let approval = setup.pending(setup.turn, 0).await;
    assert_eq!(setup.chat.decide(device, approval, true).await, Ok(None));
    setup.store_approvals(bot, &[]).await;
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
        let call = service_call(&service, bot).await;
        assert_eq!(call.action, sent);
        call.answer("on the default", false, &[]).await;
        if action == CLICK {
            unobserved(&service, bot).await;
            unseen(finished(task).await, "on the default");
        } else {
            assert_eq!(finished(task).await, Ok("on the default".to_owned()));
        }
    }
    // Nor did the user's control of the default browser touch the node's.
    let task = setup.spawn(setup.turn, &on(node, CLICK));
    let (id, action) = browser_task(&mut link, bot).await;
    assert_eq!(action, json!({ "type": "click", "ref": "@e1" }));
    link.answer(id, "on the node", false).await;
    unobserved_on(&mut link, bot).await;
    unseen(finished(task).await, "on the node");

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
    // Only the manual reload has approval events. Both the stale and
    // fresh clicks are logged as ordinary tools on Auto.
    assert_eq!(
        labels,
        [
            entry("ai_tool", 0, device, &node_snapshot),
            entry("ai_tool", 0, device, "/browser click"),
            entry("ai_tool", 0, device, "/browser snapshot"),
            entry("ai_tool", 0, device, "/browser click"),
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

const PAGE: &str = "https://example.com/form";

/// What a browser answers to an action that worked, on `url` in tab `tab`.
fn landed(tab: &str, url: &str) -> Value {
    json!({ "ok": true, "url": url, "title": "Form", "tab": tab, "index": 0 })
}

/// What a browser answers to `observe` there.
fn observation(observed: &str, tab: &str, url: &str, body: &str) -> String {
    let mut state = landed(tab, url);
    state["observed"] = observed.into();
    format!("{state}\n\n{body}")
}

impl Setup {
    /// Runs `action` of the turn in the default browser, whose next calls
    /// must be those of `exchange`, each a wire action and its answer.
    async fn browses(
        &self,
        service: &BrowserService,
        action: &str,
        exchange: &[(Value, &str)],
    ) -> Result<String, Fault> {
        let task = self.spawn(self.turn, action);
        for (sent, answer) in exchange {
            let call = service_call(service, self.bot).await;
            assert_eq!(call.action, *sent, "{action}");
            let failure = answer.strip_prefix("error: ");
            call.answer(failure.unwrap_or(answer), failure.is_some(), &[])
                .await;
        }
        finished(task).await
    }

    /// Shows the turn [`PAGE`].
    async fn look(&self, service: &BrowserService) {
        let page = format!("url: {PAGE}\n\n@e1 @e2");
        let looked = self
            .browses(service, SNAPSHOT, &[(json!({ "type": "snapshot" }), &page)])
            .await;
        assert_eq!(looked, Ok(page));
    }

    /// Makes the default profile a protected one, in a turn that may use it.
    async fn protect(&mut self) {
        self.turn = super::manage_tools::caused(self, self.session, &[self.bot], "user").await[0];
        let mut viewer = Viewer::open(self, Target::Default).await;
        viewer.ask("take").await;
        viewer.ask("release").await;
    }

    /// Two turns of the bot side by side in the setup's chat: that of the setup
    /// from now on, and the other one with its session.
    async fn parallel(&mut self) -> (i64, i64) {
        let bots = [self.bot; 2];
        let turns = super::manage_tools::caused(self, self.session, &bots, "user").await;
        self.turn = turns[0];
        (self.session, turns[1])
    }

    /// Another private chat of the bot with a turn of its own; answers both.
    async fn beside(&self) -> (i64, i64) {
        let session: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary) VALUES ($1, false) RETURNING id",
        )
        .bind(self.bot)
        .fetch_one(self.pool())
        .await
        .expect("second chat");
        let turn = super::manage_tools::caused(self, session, &[self.bot], "user").await[0];
        (session, turn)
    }

    /// Looks at the default browser in the turn `turn` of `session`.
    async fn looks_in(&self, service: &BrowserService, (session, turn): (i64, i64)) {
        let look = self.spawn_in(self.bot, session, turn, SNAPSHOT);
        service_call(service, self.bot)
            .await
            .answer("@e1", false, &[])
            .await;
        finished(look).await.expect("their snapshot");
    }

    /// Waits until a viewer has or awaits control of the browser, or not.
    async fn until_held(&self, target: Target, held: bool) {
        tokio::time::timeout(WAIT, async {
            while self.hub.browser_held(target, self.bot) != held {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("control changes in time");
    }

    /// The text of every event of the turn so far, by kind.
    async fn events(&self) -> Vec<(String, String)> {
        let log = self.log().await.into_iter();
        log.map(|(kind, _, _, text)| (kind, text)).collect()
    }

    /// Checks that no event of the turn holds `private`.
    async fn unlogged(&self, private: &str) {
        let events = self.events().await;
        assert!(!events.is_empty());
        for (kind, text) in events {
            assert!(!text.contains(private), "{kind}: {text}");
        }
    }
}

fn observe(fresh: bool) -> Value {
    json!({ "type": "observe", "fresh": fresh })
}

fn conflicts(answer: Result<String, Fault>) {
    let answer = answer.expect("a reason");
    assert!(
        answer.starts_with("error: conflict. Nothing was sent."),
        "{answer}"
    );
}

/// The page is in the answer of the action that led there, so its refs are
/// good for the next one, whose answer then has only what it changed.
#[tokio::test]
async fn an_action_answers_with_the_page_after_it() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, service) = (setup.device.id, setup.browser.serve());
    let open = format!(r#"/browser {{"type":"open","url":"{PAGE}"}}"#);
    let mut opened = landed("t1", PAGE);
    opened["resumed"] = true.into();
    let key = fake_credential();
    let page = observation(
        "page",
        "t1",
        PAGE,
        &format!("url: {PAGE}\n\nkey {key}\n@e1"),
    );
    let text = setup
        .browses(
            &service,
            &open,
            &[
                (
                    json!({ "type": "resume", "url": PAGE }),
                    &opened.to_string(),
                ),
                (observe(false), &page),
            ],
        )
        .await
        .expect("the page");
    let (state, body) = text.split_once("\n\n").expect("a state and a page");
    opened["observed"] = "page".into();
    assert_eq!(serde_json::from_str::<Value>(state).ok(), Some(opened));
    assert_eq!(body, format!("url: {PAGE}\n\nkey {key}\n@e1"));

    let changes = observation("changes", "t1", PAGE, "Controls gone:\n@e1");
    for (action, sent) in [
        (CLICK, json!({ "type": "click", "ref": "@e1" })),
        (
            r#"/browser {"type":"type","text":"my illness"}"#,
            json!({ "type": "keys", "text": "my illness" }),
        ),
        (
            r#"/browser {"type":"select","ref":"@e2","value":"my illness"}"#,
            json!({ "type": "select", "ref": "@e2", "value": "my illness" }),
        ),
        (
            r#"/browser {"type":"wait","text":"my illness"}"#,
            json!({ "type": "wait", "text": "my illness" }),
        ),
    ] {
        let answer = landed("t1", PAGE).to_string();
        let exchange = [(sent, answer.as_str()), (observe(true), &changes)];
        assert_eq!(
            setup.browses(&service, action, &exchange).await,
            Ok(changes.clone()),
            "{action}"
        );
    }

    // Looking is no action, and a failed one leaves nothing to look at.
    let read = r#"/browser {"type":"read","offset":20480}"#;
    let sent = json!({ "type": "read", "offset": 20_480 });
    let rest = setup.browses(&service, read, &[(sent, "the rest")]).await;
    assert_eq!(rest, Ok("the rest".to_owned()));
    let sent = json!({ "type": "click", "ref": "@e1" });
    let failed = setup
        .browses(&service, CLICK, &[(sent, "error: gone")])
        .await;
    assert!(failed.is_ok_and(|text| text.starts_with("error: gone")));
    service.idle().await;

    let log = setup.log().await;
    let screen = format!("{}:browser", setup.turn);
    let mut expected = Vec::new();
    for (label, result) in [
        (r#"open {"host":"example.com"}"#, BROWSED),
        ("click", BROWSED),
        ("type", BROWSED),
        ("select", BROWSED),
        ("wait", BROWSED),
        ("read", BROWSED),
        ("click", BROWSE_FAILED),
    ] {
        expected.push(entry("ai_tool", 0, device, &format!("/browser {label}")));
        expected.push(entry(AI_SCREEN, 0, device, &screen));
        expected.push(entry("result", 0, device, result));
    }
    assert_eq!(log, expected, "one event each, and nothing private");
    setup.harness.finish().await;
}

/// An action that worked stays one when the page after it cannot be read,
/// and a user who took control meanwhile is not waited for.
#[tokio::test]
async fn a_look_that_fails_does_not_undo_the_action() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve());
    setup.look(&service).await;
    let click = json!({ "type": "click", "ref": "@e1" });
    let state = landed("t1", PAGE).to_string();
    for answer in ["error: unknown action type", "error: no page", "gibberish"] {
        let exchange = [(click.clone(), state.as_str()), (observe(true), answer)];
        unseen(setup.browses(&service, CLICK, &exchange).await, &state);
        // The refs from before still work, as they do without such a look.
        setup.look(&service).await;
    }

    let mut viewer = Viewer::open(&setup, Target::Default).await;
    let task = setup.spawn(setup.turn, CLICK);
    let call = service_call(&service, bot).await;
    viewer.send("take").await;
    setup.until_held(Target::Default, true).await;
    call.answer(&state, false, &[]).await;
    unseen(finished(task).await, &state);
    viewer.answered("ok").await;
    service.idle().await;
    viewer.ask("release").await;
    let results = setup.events().await;
    let results = results.iter().filter(|(kind, _)| kind == "result");
    assert_eq!(results.count(), 8, "each call once");
    setup.harness.finish().await;
}

/// In a signed-in profile the look counts as the turn's own snapshot, until
/// another turn uses that browser.
#[tokio::test]
async fn refs_of_a_look_hold_in_a_protected_profile_until_another_turn_acts() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    setup.protect().await;
    let beside = setup.parallel().await;
    let state = landed("t1", PAGE).to_string();
    let page = observation("page", "t1", PAGE, "url: x\n\n@e1");
    let changes = observation("changes", "t1", PAGE, "Controls gone:\n@e2");
    let click = json!({ "type": "click", "ref": "@e1" });

    setup.look(&service).await;
    for _ in 0..2 {
        let exchange = [(click.clone(), state.as_str()), (observe(true), &changes)];
        assert_eq!(
            setup.browses(&service, CLICK, &exchange).await,
            Ok(changes.clone())
        );
    }
    setup.looks_in(&service, beside).await;
    conflicts(setup.execute(CLICK).await);

    // What the browser compares with is now the page the other turn saw.
    let reload = r#"/browser {"type":"press","key":"End"}"#;
    let pressed = json!({ "type": "press", "key": "End" });
    let exchange = [(pressed, state.as_str()), (observe(false), &page)];
    let answer = setup.browses(&service, reload, &exchange).await;
    assert_eq!(answer, Ok(page));
    let exchange = [(click, state.as_str()), (observe(true), &changes)];
    let answer = setup.browses(&service, CLICK, &exchange).await;
    assert_eq!(answer, Ok(changes));
    service.idle().await;
    setup.harness.finish().await;
}

const STEPS: &str = r#"/browser {"type":"steps","steps":[{"type":"fill","ref":"@e1","text":"my illness"},{"type":"type","text":"my illness"},{"type":"click","ref":"@e2"}]}"#;

/// How the engine asks where the browser is, before a step without a ref.
fn check() -> Value {
    json!({ "type": "wait", "ms": 1 })
}

/// The three [`STEPS`] as a browser gets them.
fn stepped() -> [Value; 3] {
    [
        json!({ "type": "fill", "ref": "@e1", "text": "my illness" }),
        json!({ "type": "keys", "text": "my illness" }),
        json!({ "type": "click", "ref": "@e2" }),
    ]
}

#[tokio::test]
async fn steps_run_in_order_as_one_call_with_one_look() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, service) = (setup.device.id, setup.browser.serve());
    let here = landed("t1", PAGE).to_string();
    let [fill, keys, click] = stepped();

    // Which page they were planned for must be known, and each must be valid.
    conflicts(setup.execute(STEPS).await);
    let broken = STEPS.replace("@e2", "#submit");
    assert_eq!(setup.execute(&broken).await, Err(Fault::Invalid));
    service.idle().await;
    setup.look(&service).await;

    // The last one may lead to another page.
    let next = "https://example.com/done";
    let page = observation("page", "t1", next, "url: x\n\nThanks");
    let there = landed("t1", next).to_string();
    let fragment = landed("t1", &format!("{PAGE}#name")).to_string();
    let exchange = [
        (fill, here.as_str()),
        (check(), &here),
        (keys, &fragment),
        (click, &there),
        (observe(true), &page),
    ];
    assert_eq!(
        setup.browses(&service, STEPS, &exchange).await,
        Ok(format!("All 3 steps ran.\n\n{page}"))
    );
    service.idle().await;
    let screen = format!("{}:browser", setup.turn);
    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, "/browser steps"),
            entry("error", 0, device, "conflict"),
            entry("ai_tool", 0, device, "/browser snapshot"),
            entry(AI_SCREEN, 0, device, &screen),
            entry("result", 0, device, BROWSED),
            entry("ai_tool", 0, device, "/browser steps"),
            entry(AI_SCREEN, 0, device, &screen),
            entry("result", 0, device, BROWSED),
        ]
    );
    setup.harness.finish().await;
}

/// Whatever no longer fits the plan ends it, and the answer tells what was
/// done, what was not sent, and what may have been done.
#[tokio::test]
async fn steps_stop_where_the_plan_ends() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    let here = landed("t1", PAGE).to_string();
    let elsewhere = landed("t1", "https://example.com/other").to_string();
    let tab = landed("t2", PAGE).to_string();
    let mut dialog = landed("t1", PAGE);
    dialog["note"] = "a dialog is open".into();
    let dialog = dialog.to_string();
    let page = observation("page", "t1", PAGE, "url: x\n\n@e1");

    // The page of the last answer is known; each case starts on `PAGE` anew.
    for (second, fresh, report, result) in [
        (
            "error: that element is covered",
            false,
            "error: 1 of 3 steps ran. Step 2 (type) failed: that element is covered. It may still \
             have had an effect: check before you repeat it. Step 3 was not sent.",
            BROWSE_FAILED,
        ),
        (
            &elsewhere,
            true,
            "2 of 3 steps ran. The page changed, and the rest was planned for the one before. \
             Step 3 was not sent.",
            BROWSED,
        ),
        (
            &tab,
            true,
            "2 of 3 steps ran. The page changed, and the rest was planned for the one before. \
             Step 3 was not sent.",
            BROWSED,
        ),
        (
            &dialog,
            true,
            "2 of 3 steps ran. A dialog is open. Step 3 was not sent.",
            BROWSED,
        ),
    ] {
        setup.look(&service).await;
        let [fill, keys, _] = stepped();
        let exchange = [
            (fill, here.as_str()),
            (check(), &here),
            (keys, second),
            (observe(fresh), &page),
        ];
        assert_eq!(
            setup.browses(&service, STEPS, &exchange).await,
            Ok(format!("{report}\n\n{page}"))
        );
        let last = setup.events().await.pop();
        assert_eq!(last, Some(("result".to_owned(), result.to_owned())));
    }
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_step_that_was_not_answered_may_have_been_done() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve());
    let here = landed("t1", PAGE).to_string();
    let page = observation("page", "t1", PAGE, "url: x\n\n@e1");
    setup.look(&service).await;
    let task = setup.spawn(setup.turn, STEPS);
    let call = service_call(&service, bot).await;
    call.answer(&here, false, &[]).await;
    let asked = service_call(&service, bot).await;
    assert_eq!(asked.action, check());
    asked.answer(&here, false, &[]).await;
    // The browser goes away with the second one.
    drop(service_call(&service, bot).await);
    let call = service_call(&service, bot).await;
    assert_eq!(call.action, observe(false));
    call.answer(&page, false, &[]).await;
    let answer = finished(task).await.expect("a report");
    assert!(
        answer.starts_with("error: 1 of 3 steps ran. The outcome of step 2 (type) is unknown")
            && answer.contains("may have been done")
            && answer.contains("Step 3 was not sent.")
            && answer.ends_with(&page),
        "{answer}"
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn steps_end_when_the_user_takes_control() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve());
    let here = landed("t1", PAGE).to_string();
    setup.look(&service).await;
    let mut viewer = Viewer::open(&setup, Target::Default).await;
    let task = setup.spawn(setup.turn, STEPS);
    let call = service_call(&service, bot).await;
    viewer.send("take").await;
    setup.until_held(Target::Default, true).await;
    call.answer(&here, false, &[]).await;
    unseen(
        finished(task).await,
        &format!(
            "error: 1 of 3 steps ran. The user took control, or the page was changed from \
             elsewhere. Steps 2 to 3 were not sent.\n\n{here}"
        ),
    );
    viewer.answered("ok").await;
    service.idle().await;
    let last = setup.events().await.pop();
    assert_eq!(last, Some(("result".to_owned(), BROWSE_FAILED.to_owned())));
    setup.harness.finish().await;
}

/// In a signed-in profile the rest relies on refs that only the turn's own
/// steps may have outlived.
#[tokio::test]
async fn steps_in_a_protected_profile_end_when_another_turn_acts() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve());
    setup.protect().await;
    let (session, turn) = setup.beside().await;
    let here = landed("t1", PAGE).to_string();
    let page = observation("page", "t1", PAGE, "url: x\n\n@e1");
    setup.look(&service).await;
    let [fill, keys, click] = stepped();
    let exchange = [
        (fill, here.as_str()),
        (check(), here.as_str()),
        (keys, &here),
        (click, &here),
        (observe(true), &page),
    ];
    assert_eq!(
        setup.browses(&service, STEPS, &exchange).await,
        Ok(format!("All 3 steps ran.\n\n{page}"))
    );

    let task = setup.spawn(setup.turn, STEPS);
    let call = service_call(&service, bot).await;
    setup.screen_shown(3).await;
    // Holds the engine between its first and second step.
    let mut lock = setup.pool().begin().await.expect("begin");
    sqlx::query("SELECT 1 FROM croffle.sessions WHERE id = $1 FOR UPDATE")
        .bind(setup.session)
        .execute(&mut *lock)
        .await
        .expect("lock the chat");
    call.answer(&here, false, &[]).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    // In a browser from before tabs of their own that may concern any chat.
    let tabs = setup.spawn_in(bot, session, turn, r#"/browser {"type":"tabs"}"#);
    let call = service_call(&service, bot).await;
    call.answer("0: Form", false, &[]).await;
    finished(tabs).await.expect("their tabs");
    let new = r#"/browser {"type":"new_tab","url":"https://example.com/"}"#;
    let theirs = setup.spawn_in(bot, session, turn, new);
    let call = service_call(&service, bot).await;
    call.answer("opened", false, &[]).await;
    unseen(finished(theirs).await, "opened");
    lock.commit().await.expect("unlock the chat");
    let call = service_call(&service, bot).await;
    assert_eq!(call.action, observe(false), "no second step");
    call.answer(&page, false, &[]).await;
    let answer = finished(task).await.expect("a report");
    assert!(
        answer.contains("1 of 3 steps ran.") && answer.ends_with(&page),
        "{answer}"
    );
    setup.harness.finish().await;
}

/// An approval is for one action, so several in one call have none to get.
#[tokio::test]
async fn steps_are_refused_where_each_action_is_approved() {
    let setup = Setup::start().await;
    let (device, service) = (setup.device.id, setup.browser.serve());
    let answer = setup.execute(STEPS).await.expect("a reason");
    assert!(
        answer.starts_with("error: ") && answer.contains("one at a time"),
        "{answer}"
    );
    service.idle().await;
    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, "/browser steps"),
            entry("error", 0, device, "invalid"),
        ]
    );
    setup.harness.finish().await;
}

/// A page behind a dialog was not shown, so its refs are not known either.
#[tokio::test]
async fn a_dialog_after_an_action_is_no_look_at_the_page() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    let open = format!(r#"/browser {{"type":"open","url":"{PAGE}"}}"#);
    let mut state = landed("t1", PAGE);
    state["note"] = "a dialog is open".into();
    let opened = state.to_string();
    state["observed"] = "page".into();
    let hidden = format!("{state}\n\nThe page cannot be read while the dialog is open.");
    let resume = json!({ "type": "resume", "url": PAGE });
    let exchange = [(resume, opened.as_str()), (observe(false), &hidden)];
    let answer = setup.browses(&service, &open, &exchange).await;
    assert_eq!(answer, Ok(hidden));
    conflicts(setup.execute(CLICK).await);

    let here = landed("t1", PAGE).to_string();
    let page = observation("page", "t1", PAGE, "url: x\n\n@e1");
    let escape = json!({ "type": "press", "key": "Escape" });
    let exchange = [(escape, here.as_str()), (observe(false), &page)];
    let press = r#"/browser {"type":"press","key":"Escape"}"#;
    assert_eq!(setup.browses(&service, press, &exchange).await, Ok(page));
    setup.harness.finish().await;
}

/// Pixels are those of a screenshot of the page as it is.
#[tokio::test]
async fn a_click_at_a_pixel_needs_a_screenshot_of_the_same_page() {
    const AT: &str = r#"/browser {"type":"click_at","x":3,"y":4}"#;
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve());
    let here = landed("t1", PAGE).to_string();
    let changes = observation("changes", "t1", PAGE, "Text that appeared:\nhi");
    let shoot = async || {
        let task = setup.spawn_output(r#"/browser {"type":"screenshot"}"#);
        let call = service_call(&service, bot).await;
        call.answer("{}", false, &png()).await;
        finished(task).await.expect("screenshot");
    };
    let point = json!({ "type": "pointer", "x": 3, "y": 4 });

    setup.look(&service).await;
    let refused = setup.execute(AT).await.expect("a reason");
    assert!(
        refused.starts_with("error: conflict.") && refused.contains("take a screenshot"),
        "{refused}"
    );
    shoot().await;
    // It holds while nothing on the page changed.
    let same = observation("same", "t1", PAGE, "Nothing on the page changed.");
    for answer in [&same, &changes] {
        let exchange = [(point.clone(), here.as_str()), (observe(true), answer)];
        let seen = setup.browses(&service, AT, &exchange).await;
        assert_eq!(seen.as_ref(), Ok(answer));
    }
    conflicts(setup.execute(AT).await);
    // A snapshot is asked for after a look, and may follow another page's.
    shoot().await;
    setup.look(&service).await;
    conflicts(setup.execute(AT).await);
    shoot().await;
    let scroll = r#"/browser {"type":"scroll","delta":9}"#;
    let sent = json!({ "type": "scroll", "delta": 9 });
    // What a browser reads does not tell where the page was scrolled to.
    let exchange = [(sent, here.as_str()), (observe(true), &same)];
    let scrolled = setup.browses(&service, scroll, &exchange).await;
    assert!(
        scrolled.is_ok_and(|text| text.contains("Scrolled; no new content")
            && !text.contains("Nothing on the page changed"))
    );
    conflicts(setup.execute(AT).await);
    service.idle().await;
    setup.harness.finish().await;
}

/// A receipt can look like a sign-in code: the bot reads it as it is, and the
/// event log holds nothing of it.
#[tokio::test]
async fn a_page_that_looks_like_a_credential_arrives_whole_and_unlogged() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    setup.look(&service).await;
    let here = landed("t1", PAGE).to_string();
    let receipt = "Thank you\nAuthorization code\nWDJB-MJHT";
    let page = observation("page", "t1", PAGE, receipt);
    let click = json!({ "type": "click", "ref": "@e1" });
    let exchange = [(click, here.as_str()), (observe(true), &page)];
    let answer = setup.browses(&service, CLICK, &exchange).await;
    let answer = answer.expect("the click worked");
    let (state, body) = answer.split_once("\n\n").expect("a state and a page");
    let mut told = landed("t1", PAGE);
    told["observed"] = "page".into();
    assert_eq!(serde_json::from_str::<Value>(state).ok(), Some(told));
    assert_eq!(body, receipt);

    let [fill, keys, click] = stepped();
    let exchange = [
        (fill, here.as_str()),
        (check(), here.as_str()),
        (keys, &here),
        (click, &here),
        (observe(true), &page),
    ];
    let ran = setup.browses(&service, STEPS, &exchange).await;
    assert_eq!(ran, Ok(format!("All 3 steps ran.\n\n{answer}")));
    setup.unlogged("WDJB").await;
    setup.harness.finish().await;
}

/// The address that tells arrives whole, and a later part of a text only
/// starts like one that names it.
#[tokio::test]
async fn a_page_that_stops_a_sign_in_is_followed_by_one_notice() {
    const NOTICE: &str = "\n\n[Croffle] Sign-in blocked, from Croffle: ";
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    let key = fake_credential();
    let url = format!("https://accounts.google.com/v3/signin/rejected?continue={key}");
    let shown = format!("url: {url}\n\n- link \"Help\" [ref=e1]");
    let here = landed("t1", &url).to_string();
    let page = observation("page", "t1", &url, &shown);
    let [fill, keys, submit] = stepped();
    let look = (json!({ "type": "snapshot" }), shown.as_str());
    let click = (json!({ "type": "click", "ref": "@e1" }), here.as_str());
    let seen = (observe(true), page.as_str());
    let steps = [
        (fill, here.as_str()),
        (check(), &here),
        (keys, &here),
        (submit, &here),
        seen.clone(),
    ];
    for (action, exchange, start) in [
        (SNAPSHOT, &[look][..], ""),
        (CLICK, &[click, seen], "{"),
        (STEPS, &steps, "All 3 steps ran.\n\n{"),
    ] {
        let answer = setup.browses(&service, action, exchange).await;
        let answer = answer.expect("the page");
        let (page, notice) = answer.split_once(NOTICE).expect("a notice");
        assert!(
            page.starts_with(start) && page.ends_with("[ref=e1]") && !notice.contains(NOTICE),
            "{answer}"
        );
        assert!(page.contains(&shown), "{answer}");
    }
    setup.unlogged(&key).await;

    let rest = json!({ "type": "snapshot", "offset": 20_480 });
    let action = format!("/browser {rest}");
    let fake = "url: https://accounts.google.com/v3/signin/rejected";
    let answer = setup.browses(&service, &action, &[(rest, fake)]).await;
    assert_eq!(answer, Ok(fake.to_owned()));
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_later_part_of_a_snapshot_does_not_renew_the_refs_of_its_start() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    setup.protect().await;
    let beside = setup.parallel().await;
    setup.look(&service).await;
    setup.looks_in(&service, beside).await;
    let rest = json!({ "type": "snapshot", "offset": 20_480 });
    let action = format!("/browser {rest}");
    let answer = setup.browses(&service, &action, &[(rest, "@e9")]).await;
    assert_eq!(answer, Ok("@e9".to_owned()));
    conflicts(setup.execute(CLICK).await);
    service.idle().await;
    setup.harness.finish().await;
}

/// The browser gives up on an action it may have begun.
#[tokio::test]
async fn an_action_that_ran_out_of_time_may_still_have_had_an_effect() {
    const SLOW: &str = "error: the browser did not finish in time; look at it again";
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    setup.look(&service).await;
    let wait = r#"/browser {"type":"wait","ms":5}"#;
    for (action, sent, answer, perhaps) in [
        (wait, json!({ "type": "wait", "ms": 5 }), SLOW, false),
        (
            CLICK,
            json!({ "type": "click", "ref": "@e1" }),
            "error: that element is covered",
            false,
        ),
        (
            r#"/browser {"type":"press","key":"Enter"}"#,
            json!({ "type": "press", "key": "Enter" }),
            SLOW,
            true,
        ),
    ] {
        let failed = setup.browses(&service, action, &[(sent, answer)]).await;
        let failed = failed.expect("a failure");
        assert!(failed.starts_with(answer), "{failed}");
        assert_eq!(
            failed.contains("may still have had an effect"),
            perhaps,
            "{failed}"
        );
    }
    setup.harness.finish().await;
}

/// `unauthorized` would say that nothing was done.
#[tokio::test]
async fn an_action_sent_before_its_device_was_revoked_may_have_been_done() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve());
    setup.look(&service).await;
    let task = setup.spawn(setup.turn, CLICK);
    let call = service_call(&service, bot).await;
    setup.screen_shown(2).await;
    Auth::new(setup.pool().clone())
        .revoke(setup.device.id)
        .await
        .expect("revoke the turn's device");
    call.answer(&landed("t1", PAGE).to_string(), false, &[])
        .await;
    let answer = finished(task).await.expect("an answer");
    assert!(
        answer.starts_with("error: outcome unknown.") && !answer.contains("example.com"),
        "{answer}"
    );
    assert_eq!(setup.execute(CLICK).await, Err(Fault::Unauthorized));
    service.idle().await;
    setup.harness.finish().await;
}

/// A call let through on Auto waits for the user, who sets Manual meanwhile.
#[tokio::test]
async fn an_action_that_waited_follows_the_approval_setting_of_now() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, other, bot) = (setup.device.id, setup.other.id, setup.bot);
    let (node, mut link) = browser_node(&setup, 4).await;
    let snapshot = on(node, SNAPSHOT);
    let page = format!("url: {PAGE}\n\n@e1 @e2");
    let task = setup.spawn(setup.turn, &snapshot);
    let (id, _) = browser_task(&mut link, bot).await;
    link.answer(id, &page, false).await;
    assert_eq!(finished(task).await, Ok(page.clone()));

    let mut viewer = Viewer::open(&setup, Target::Node(node)).await;
    viewer.ask("take").await;
    let steps = setup.spawn(setup.turn, &on(node, STEPS));
    let look = setup.spawn(setup.turn, &snapshot);
    // Both are let through, beside the first snapshot, before the setting
    // changes.
    tokio::time::timeout(WAIT, async {
        while setup
            .log()
            .await
            .iter()
            .filter(|event| event.0 == "ai_tool")
            .count()
            < 3
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("both calls let through in time");
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!steps.is_finished() && !look.is_finished());
    setup.store_approvals(bot, &["computer"]).await;
    viewer.ask("release").await;

    let answer = finished(steps).await.expect("a reason");
    assert!(answer.contains("one at a time"), "{answer}");
    let asked = setup.pending(setup.turn, 0).await;
    assert!(!look.is_finished(), "nothing is sent before the decision");
    assert_eq!(setup.screens().await.len(), 1);
    assert_eq!(setup.chat.decide(other, asked, true).await, Ok(None));
    let (id, action) = browser_task(&mut link, bot).await;
    assert_eq!(action, json!({ "type": "snapshot" }));
    link.answer(id, &page, false).await;
    assert_eq!(finished(look).await, Ok(page));
    let log = setup.log().await;
    let screen = format!("{}:{node}:browser", setup.turn);
    for expected in [
        entry("error", 0, device, "invalid"),
        entry("error", 0, device, "conflict"),
        entry("approval_requested", asked, device, &snapshot),
    ] {
        let count = log.iter().filter(|event| **event == expected).count();
        assert_eq!(count, 1, "{expected:?} in {log:?}");
    }
    assert!(log.ends_with(&[
        entry("approval_approved", asked, other, ""),
        entry(AI_SCREEN, 0, other, &screen),
        entry("result", asked, other, BROWSED),
    ]));
    setup.harness.finish().await;
}

/// Also where no profile is protected: the user may have scrolled the page.
#[tokio::test]
async fn a_screenshot_from_before_the_user_had_control_is_used_up() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let bot = setup.bot;
    let (node, mut link) = browser_node(&setup, 4).await;
    let task = setup.spawn_output(&on(node, r#"/browser {"type":"screenshot"}"#));
    let (id, _) = browser_task(&mut link, bot).await;
    link.answer_with(id, "{}", false, png()).await;
    finished(task).await.expect("screenshot");
    let mut viewer = Viewer::open(&setup, Target::Node(node)).await;
    viewer.ask("take").await;
    viewer.ask("release").await;
    let task = setup.spawn(setup.turn, &on(node, r#"/browser {"type":"tabs"}"#));
    let (id, _) = browser_task(&mut link, bot).await;
    link.answer(id, "0 (active): Form", false).await;
    finished(task).await.expect("tabs");
    let at = on(node, r#"/browser {"type":"click_at","x":3,"y":4}"#);
    conflicts(setup.execute(&at).await);
    setup.harness.finish().await;
}

/// After a secure fill a snapshot of an older browser service names only the
/// site, an action the page.
#[tokio::test]
async fn steps_run_on_after_a_snapshot_that_names_only_the_site() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    let limited = "url: https://example.com\n\nSecure fill: page text and input values hidden.";
    let look = [(json!({ "type": "snapshot" }), limited)];
    let looked = setup.browses(&service, SNAPSHOT, &look).await;
    assert_eq!(looked, Ok(limited.to_owned()));
    let here = landed("t1", PAGE).to_string();
    let page = observation("page", "t1", PAGE, limited);
    let [fill, keys, click] = stepped();
    let exchange = [
        (fill, here.as_str()),
        (check(), here.as_str()),
        (keys, &here),
        (click, &here),
        (observe(true), &page),
    ];
    let answer = setup.browses(&service, STEPS, &exchange).await;
    assert_eq!(answer, Ok(format!("All 3 steps ran.\n\n{page}")));
    setup.harness.finish().await;
}

/// Whatever a browser answers in one page reaches the agent to its last line,
/// which names the next one.
#[tokio::test]
async fn a_long_page_arrives_whole() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve());
    let more = "\n[more: use offset 20400]";
    let mut long = format!("url: {PAGE}\n\n");
    while long.len() + more.len() < 20 * 1024 {
        long.push_str("- link \"Next\" [ref=e1]\n");
    }
    long.push_str(more);
    let read = r#"/browser {"type":"read"}"#;
    for (action, sent) in [
        (SNAPSHOT, json!({ "type": "snapshot" })),
        (read, json!({ "type": "read" })),
    ] {
        let answer = setup.browses(&service, action, &[(sent, &long)]).await;
        assert!(answer.is_ok_and(|text| text == long), "{action}");
    }
    let here = landed("t1", PAGE).to_string();
    let page = observation("page", "t1", PAGE, &long);
    let click = json!({ "type": "click", "ref": "@e1" });
    let exchange = [(click, here.as_str()), (observe(true), &page)];
    let answer = setup.browses(&service, CLICK, &exchange).await;
    assert!(answer.is_ok_and(|text| text == page), "a look");
    let [fill, keys, click] = stepped();
    let exchange = [
        (fill, here.as_str()),
        (check(), here.as_str()),
        (keys, &here),
        (click, &here),
        (observe(true), &page),
    ];
    let answer = setup.browses(&service, STEPS, &exchange).await;
    let whole = format!("All 3 steps ran.\n\n{page}");
    assert!(answer.is_ok_and(|text| text == whole), "steps");

    let (node, mut link) = browser_node(&setup, 4).await;
    let task = setup.spawn(setup.turn, &on(node, SNAPSHOT));
    let (id, _) = browser_task(&mut link, bot).await;
    link.answer(id, &long, false).await;
    assert!(finished(task).await.is_ok_and(|text| text == long));
    setup.harness.finish().await;
}

/// `body` in a run of steps that begins with a click, which may lead to
/// another page.
fn after_a_click(body: &str) -> String {
    format!(
        r#"/browser {{"type":"steps","steps":[{{"type":"click","ref":"@e1"}},{body},{{"type":"press","key":"Enter"}}]}}"#
    )
}

/// The answer to a click still names the page it was on. No step may type on
/// the page it led to, which nobody has looked at.
#[tokio::test]
async fn steps_learn_where_a_click_led_before_the_next_one() {
    const TYPED: &str = r#"{"type":"type","text":"hi"}"#;
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    // In a protected profile the waits count as the turn's own calls.
    setup.protect().await;
    let next = "https://example.com/next";
    let here = landed("t1", PAGE).to_string();
    let there = landed("t1", next).to_string();
    let page = observation("page", "t1", next, "url: x\n\nWelcome");
    let click = json!({ "type": "click", "ref": "@e1" });
    let settle = json!({ "type": "wait", "ms": 300 });
    let keys = json!({ "type": "keys", "text": "hi" });
    let enter = json!({ "type": "press", "key": "Enter" });
    let typing = after_a_click(TYPED);
    let moved = |done: usize, rest: &str| {
        format!(
            "{done} of 3 steps ran. The page changed, and the rest was planned for the one \
             before. {rest} not sent.\n\n{page}"
        )
    };

    setup.look(&service).await;
    let exchange = [
        (click.clone(), here.as_str()),
        (settle.clone(), &there),
        (observe(true), &page),
    ];
    let answer = setup.browses(&service, &typing, &exchange).await;
    assert_eq!(answer, Ok(moved(1, "Steps 2 to 3 were")));

    // Where the page stays, the run goes on, without a wait after the last.
    setup.look(&service).await;
    let exchange = [
        (click.clone(), here.as_str()),
        (settle.clone(), &here),
        (keys, &here),
        (check(), &here),
        (enter.clone(), &here),
        (observe(true), &page),
    ];
    let answer = setup.browses(&service, &typing, &exchange).await;
    assert_eq!(answer, Ok(format!("All 3 steps ran.\n\n{page}")));

    // A wait of the run's own takes its place and is compared all the same.
    setup.look(&service).await;
    let exchange = [
        (click.clone(), here.as_str()),
        (json!({ "type": "wait", "text": "Welcome" }), &there),
        (observe(true), &page),
    ];
    let waiting = after_a_click(r#"{"type":"wait","text":"Welcome"}"#);
    let answer = setup.browses(&service, &waiting, &exchange).await;
    assert_eq!(answer, Ok(moved(2, "Step 3 was")));

    // An older browser cannot wait, and is asked once.
    setup.look(&service).await;
    let twice = after_a_click(r#"{"type":"press","key":"Tab"}"#);
    let exchange = [
        (click.clone(), here.as_str()),
        (settle.clone(), "error: unknown action type"),
        (json!({ "type": "press", "key": "Tab" }), &here),
        (enter, &here),
        (observe(true), "error: unknown action type"),
    ];
    unseen(
        setup.browses(&service, &twice, &exchange).await,
        &format!("All 3 steps ran.\n\n{here}"),
    );

    // Any other failure leaves open where the next step would go.
    setup.look(&service).await;
    let exchange = [
        (click, here.as_str()),
        (settle, "error: the browser did not finish in time"),
        (observe(true), &page),
    ];
    let answer = setup.browses(&service, &typing, &exchange).await;
    let answer = answer.expect("a report");
    assert!(
        answer.starts_with("1 of 3 steps ran. The browser did not answer where it is now.")
            && answer.ends_with(&page),
        "{answer}"
    );
    service.idle().await;
    setup.harness.finish().await;
}

/// Enter must never press a button of a page that opened under it, however
/// late that page came.
#[tokio::test]
async fn no_key_is_pressed_on_a_page_that_steps_were_not_planned_for() {
    const KEYS: &str = r#"/browser {"type":"steps","steps":[{"type":"click","ref":"@e1"},{"type":"press","key":"Enter"},{"type":"fill","ref":"@e2","text":"a"},{"type":"press","key":"Tab"}]}"#;
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    let pay = "https://example.com/pay";
    let here = landed("t1", PAGE).to_string();
    let there = landed("t1", pay).to_string();
    let page = observation("page", "t1", pay, "url: x\n\nPay 500");
    let run = [
        (json!({ "type": "click", "ref": "@e1" }), &here),
        (json!({ "type": "wait", "ms": 300 }), &here),
        (json!({ "type": "press", "key": "Enter" }), &here),
        (json!({ "type": "wait", "ms": 300 }), &here),
        (json!({ "type": "fill", "ref": "@e2", "text": "a" }), &here),
        (check(), &here),
        (json!({ "type": "press", "key": "Tab" }), &here),
    ];
    // The page comes up at one of the looks between the steps.
    for (at, done) in [(1, 1), (3, 2), (5, 3)] {
        setup.look(&service).await;
        let mut exchange: Vec<_> = run[..at]
            .iter()
            .map(|(sent, answer)| (sent.clone(), answer.as_str()))
            .collect();
        exchange.push((run[at].0.clone(), &there));
        exchange.push((observe(true), &page));
        let answer = setup.browses(&service, KEYS, &exchange).await;
        let answer = answer.expect("a report");
        assert!(
            answer.starts_with(&format!("{done} of 4 steps ran. The page changed,")),
            "{answer}"
        );
    }

    // Or before the first of them, which then is not sent either.
    setup.look(&service).await;
    let keys = r#"/browser {"type":"steps","steps":[{"type":"press","key":"Enter"},{"type":"press","key":"Tab"}]}"#;
    let exchange = [(check(), there.as_str()), (observe(true), &page)];
    let answer = setup.browses(&service, keys, &exchange).await;
    let answer = answer.expect("a report");
    assert!(
        answer.starts_with("error: 0 of 2 steps ran. The page changed,")
            && answer.contains("Steps 1 to 2 were not sent."),
        "{answer}"
    );
    // Nor does one accept a dialog that came up meanwhile.
    setup.look(&service).await;
    let blocked = "error: a dialog is open on the page; press Enter to accept it";
    let exchange = [(check(), blocked), (observe(true), &page)];
    let answer = setup.browses(&service, keys, &exchange).await;
    assert!(answer.is_ok_and(|text| text.contains("0 of 2 steps ran. A dialog is open.")));
    let last = setup.events().await.pop();
    assert_eq!(last, Some(("result".to_owned(), BROWSE_FAILED.to_owned())));
    service.idle().await;
    setup.harness.finish().await;
}

/// A dialog only stands in front of the page: once it is answered, the turn
/// is told what that changed.
#[tokio::test]
async fn an_answered_dialog_tells_what_it_changed() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    setup.protect().await;
    setup.look(&service).await;
    let mut state = landed("t1", PAGE);
    state["note"] = "a dialog is open".into();
    let clicked = state.to_string();
    state["observed"] = "page".into();
    let hidden = format!("{state}\n\nThe page cannot be read while the dialog is open.");
    let click = json!({ "type": "click", "ref": "@e1" });
    let exchange = [(click.clone(), clicked.as_str()), (observe(true), &hidden)];
    let answer = setup.browses(&service, CLICK, &exchange).await;
    assert_eq!(answer, Ok(hidden));
    conflicts(setup.execute(CLICK).await);

    let here = landed("t1", PAGE).to_string();
    let deleted = "Text that appeared:\nDeleted everything";
    let changes = observation("changes", "t1", PAGE, deleted);
    let press = r#"/browser {"type":"press","key":"Enter"}"#;
    let enter = json!({ "type": "press", "key": "Enter" });
    for (action, sent) in [(press, enter), (CLICK, click)] {
        let exchange = [(sent, here.as_str()), (observe(true), &changes)];
        let answer = setup.browses(&service, action, &exchange).await;
        assert_eq!(answer, Ok(changes.clone()), "{action}");
    }
    setup.harness.finish().await;
}
