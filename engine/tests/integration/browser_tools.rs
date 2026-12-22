//! `/browser` of AI turns against real node links: an approval holds for
//! the node it was asked for and shows no private text, page text and
//! images reach the CLI alone, each bot acts only in its own browser, an
//! action waits while the user controls that browser, and an `ai_screen`
//! event names the browser once its node has the agent's action, never for
//! what a viewer does.

use croffle_engine::ai::tools::{BROWSE_FAILED, BROWSED};
use croffle_engine::node_wire::BROWSER;
use croffle_engine::socket::PROTOCOL;
use croffle_engine::viewer::READY;
use croffle_proto::encode_envelope;
use croffle_proto::v1::envelope::Payload;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::SEC_WEBSOCKET_PROTOCOL;

use super::*;

const SNAPSHOT: &str = r#"/browser {"type":"snapshot"}"#;
const CLICK: &str = r#"/browser {"type":"click","ref":"@e1"}"#;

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

/// A viewer of one bot's browser on a node.
struct Viewer(Ws);

impl Viewer {
    async fn open(setup: &Setup, node: i64) -> Self {
        let path = format!("/api/nodes/{node}/browser/{}", setup.bot);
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
        assert_eq!(viewer.next().await, Message::Binary(READY.into()));
        viewer
    }

    async fn next(&mut self) -> Message {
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

    async fn send(&mut self, kind: &str) {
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
    async fn ask(&mut self, kind: &str) {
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

    let fill = r#"/browser {"type":"fill","ref":"@e2","text":"my diagnosis"}"#;
    let task = setup.spawn(setup.turn, fill);
    let filled = setup.pending(setup.turn, 0).await;
    // A second browser that links meanwhile makes the choice ambiguous for
    // later calls, never for the one already asked for.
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
    assert_eq!(setup.execute(SNAPSHOT).await, Err(Fault::Conflict));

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
    assert_eq!(output.text, "Private page");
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
    let task = setup.spawn_in(second, session, turn, SNAPSHOT);
    let (id, _) = browser_task(&mut link, second).await;
    assert_eq!(
        setup.screen_shown(1).await,
        (second, session, device, 0, format!("{turn}:{node}:browser"))
    );
    link.answer(id, "second", false).await;
    assert_eq!(finished(task).await, Ok("second".to_owned()));

    // One credential-shaped line does not cost the agent the whole page.
    let task = setup.spawn(setup.turn, r#"/browser {"type":"read"}"#);
    let (id, _) = browser_task(&mut link, bot).await;
    let page = format!("Welcome\nkey {}\nBye", fake_credential());
    link.answer(id, &page, false).await;
    let text = finished(task).await.expect("read");
    assert!(
        text.starts_with("Welcome\n") && text.ends_with("\nBye"),
        "{text}"
    );
    assert!(!text.contains(&fake_credential()), "{text}");

    let task = setup.spawn(setup.turn, CLICK);
    let (id, _) = browser_task(&mut link, bot).await;
    link.answer(id, "stale ref", true).await;
    assert_eq!(finished(task).await, Ok("error: stale ref".to_owned()));

    // A node without the browser grant, and one that does not exist.
    let desktop = format!(r#"/browser@{} {{"type":"snapshot"}}"#, setup.node.id);
    assert_eq!(setup.execute(&desktop).await, Err(Fault::Forbidden));
    let unknown = format!(r#"/browser@{} {{"type":"snapshot"}}"#, node + 100);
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
    let mut viewer = Viewer::open(&setup, node).await;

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
    let task = setup.spawn(ended, SNAPSHOT);
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(!task.is_finished(), "the user has control");
    setup.update(ended, true, HOUR).await;
    assert_eq!(finished(task).await, Err(Fault::Conflict));
    setup.update(setup.turn, false, HOUR).await;

    // A click aimed at the page before the takeover is refused once control
    // is returned; a new snapshot runs, and then a click does.
    let task = setup.spawn(setup.turn, CLICK);
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(!task.is_finished(), "the user has control");
    viewer.ask("release").await;
    assert_eq!(finished(task).await, Err(Fault::Conflict));
    let open = r#"/browser {"type":"open","url":"https://example.com/search?q=coffee"}"#;
    let new_tab = r#"/browser {"type":"new_tab","url":"https://example.com/"}"#;
    assert_eq!(setup.execute(open).await, Err(Fault::Conflict));
    assert_eq!(setup.execute(new_tab).await, Err(Fault::Conflict));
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
        let task = setup.spawn(setup.turn, action);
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

    let task = setup.spawn(setup.turn, open);
    let (id, _) = browser_task(&mut link, bot).await;
    link.answer(id, "opened", false).await;
    assert_eq!(finished(task).await, Ok("opened".to_owned()));
    let answer = setup.execute(CLICK).await.expect("a reason");
    assert!(
        answer.starts_with("error: conflict. Nothing was sent."),
        "{answer}"
    );
    let task = setup.spawn(setup.turn, new_tab);
    let (id, action) = browser_task(&mut link, bot).await;
    assert_eq!(action["type"], "new_tab");
    link.answer(id, "opened", false).await;
    assert_eq!(finished(task).await, Ok("opened".to_owned()));

    let refused: Vec<_> = setup
        .log()
        .await
        .into_iter()
        .filter(|(kind, ..)| kind == "ai_tool" || kind == "error")
        .collect();
    assert_eq!(
        refused,
        [
            entry("ai_tool", 0, device, &format!("/browser@{node} open")),
            entry("ai_tool", 0, device, &format!("/browser@{node} click")),
            entry("error", 0, device, "conflict"),
            entry("ai_tool", 0, device, &format!("/browser@{node} new_tab")),
        ]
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

    let task = setup.spawn(setup.turn, SNAPSHOT);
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
