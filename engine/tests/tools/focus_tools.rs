//! What a turn saw decides its next input, against a real node link: an
//! input without its look asks for no approval and reaches no node, one that
//! failed is not followed by a desktop input, and an image the CLI just got
//! is not sent again. Devices that watch the chat get exactly the images the
//! CLI does, each with the event that shows its call.

use super::screenshot_socket::Shots;
use super::*;

const LOOK: &str = r#"/computer {"type":"get_window_state","pid":42,"window_id":7}"#;
const TYPE: &str = r#"/computer {"type":"type","pid":42,"window_id":7,"text":"hi"}"#;
const HOTKEY: &str = r#"/computer {"type":"hotkey","keys":["cmd","t"]}"#;
const SCREENSHOT: &str = r#"/computer {"type":"screenshot"}"#;

impl Setup {
    /// Runs `action` of the turn, which the node answers with `text` and
    /// `data`.
    async fn answered(
        &mut self,
        action: &str,
        text: &str,
        failed: bool,
        data: Vec<u8>,
    ) -> ToolOutput {
        let task = self.spawn_output(action);
        let (id, ..) = self.link.task().await;
        self.link.answer_with(id, text, failed, data).await;
        finished(task).await.expect("the node's answer")
    }

    /// Runs `action` of the turn, which must be refused with nothing sent.
    async fn unsent(&self, action: &str) {
        let answer = self.execute(action).await.expect("a reason");
        assert!(
            answer.starts_with("error: conflict. Nothing was sent."),
            "{action}: {answer}"
        );
    }
}

#[tokio::test]
async fn a_lost_window_is_never_replaced_by_whatever_is_in_front() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, node) = (setup.device.id, setup.node.id);

    setup.answered(SCREENSHOT, "{}", false, png()).await;
    setup.answered(LOOK, "Bank statement", false, png()).await;
    setup.unsent(HOTKEY).await;
    let typed = setup.answered(TYPE, "typed into Bank", false, vec![]).await;
    assert_eq!(typed.text, "typed into Bank");
    setup.answered(TYPE, "Bank is gone", true, vec![]).await;
    setup.unsent(TYPE).await;
    setup.unsent(HOTKEY).await;
    // The desktop itself takes a look of its own, for one input.
    setup.answered(SCREENSHOT, "{}", false, png()).await;
    setup.answered(HOTKEY, "ok", false, vec![]).await;
    setup.unsent(HOTKEY).await;
    // The node's next task is the probe, so nothing refused was sent.
    setup.probe().await;

    let screen = setup.screen(node);
    let ran = |action: &str, result: &str| {
        [
            entry("ai_tool", 0, device, action),
            entry(AI_SCREEN, 0, device, &screen),
            entry("result", 0, device, result),
        ]
    };
    let refused = |action: &str| {
        [
            entry("ai_tool", 0, device, action),
            entry("error", 0, device, "conflict"),
        ]
    };
    let mut log = setup.log().await;
    log.truncate(log.len() - 2);
    let mut expected = Vec::new();
    expected.extend(ran(SCREENSHOT, OBSERVED));
    expected.extend(ran(LOOK, OBSERVED));
    expected.extend(refused(HOTKEY));
    expected.extend(ran(TYPE, INPUT_DONE));
    expected.extend(ran(TYPE, INPUT_FAILED));
    expected.extend(refused(TYPE));
    expected.extend(refused(HOTKEY));
    expected.extend(ran(SCREENSHOT, OBSERVED));
    expected.extend(ran(HOTKEY, "ok"));
    expected.extend(refused(HOTKEY));
    assert_eq!(log, expected);
    setup.harness.finish().await;
}

#[tokio::test]
async fn an_input_without_its_look_asks_for_no_approval() {
    let mut setup = Setup::start().await;
    setup.unsent(TYPE).await;
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0);
    setup.probe().await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn an_unchanged_image_is_sent_once_to_each_turn() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let first = setup.answered(LOOK, "one", false, png()).await;
    let captured = setup.newest("ai_tool").await;
    offers(&first.text, "one", captured);
    assert!(!first.images.is_empty());
    // The new text, with the number of the picture the CLI has.
    let second = setup.answered(LOOK, "two", false, png()).await;
    offers(&second.text, "two", captured);
    assert!(second.images.is_empty() && second.observation);

    // The same node named, or not, is the same source.
    let named = format!(
        r#"/computer@{} {{"type":"get_window_state","pid":42,"window_id":7}}"#,
        setup.node.id
    );
    let third = setup.answered(&named, "three", false, png()).await;
    assert!(third.images.is_empty());

    // The next turn's CLI has not seen it.
    setup.focus = Arc::default();
    let other = setup.answered(LOOK, "one", false, png()).await;
    offers(&other.text, "one", setup.newest("ai_tool").await);
    assert!(!other.images.is_empty());
    setup.harness.finish().await;
}

/// A frame of a call that must send none would come before the expected one.
#[tokio::test]
async fn watching_devices_get_each_image_the_cli_gets_with_its_call() {
    const TREE: &str =
        r#"/computer {"type":"get_window_state","pid":42,"window_id":7,"screenshot":false}"#;
    const ZOOM: &str =
        r#"/computer {"type":"zoom","pid":42,"window_id":7,"x1":0,"y1":0,"x2":10,"y2":10}"#;
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let mut shots = Shots::open(&setup, setup.session, &setup.other.key).await;

    let output = setup.answered(SCREENSHOT, "{}", false, png()).await;
    assert!(!output.images.is_empty());
    let called = setup.newest("ai_tool").await;
    assert_eq!(shots.next().await, (called, 0, png()));

    let repeated = setup.answered(SCREENSHOT, "{}", false, png()).await;
    assert!(repeated.images.is_empty());
    setup.answered(LOOK, "gone", true, vec![]).await;
    setup.answered(TREE, "a tree", false, vec![]).await;
    setup.answered(TYPE, "typed", false, vec![]).await;
    for action in [LOOK, ZOOM] {
        let output = setup.answered(action, "seen", false, png()).await;
        assert!(!output.images.is_empty(), "{action}");
        let called = setup.newest("ai_tool").await;
        assert_eq!(shots.next().await, (called, 0, png()), "{action}");
    }
    setup.harness.finish().await;
}

#[tokio::test]
async fn an_approved_image_comes_with_its_approval_request() {
    let mut setup = Setup::start().await;
    let other = setup.other.id;
    let mut shots = Shots::open(&setup, setup.session, &setup.other.key).await;

    let task = setup.spawn_output(LOOK);
    let denied = setup.pending(setup.turn, 0).await;
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    // What is withheld from the CLI is not shown either.
    let task = setup.spawn_output(LOOK);
    let leaked = setup.pending(setup.turn, denied).await;
    assert_eq!(setup.chat.decide(other, leaked, true).await, Ok(None));
    let (id, ..) = setup.link.task().await;
    setup
        .link
        .answer_with(id, &fake_credential(), false, png())
        .await;
    assert_eq!(finished(task).await, Err(Fault::Invalid));

    let task = setup.spawn_output(LOOK);
    let approved = setup.pending(setup.turn, leaked).await;
    assert_eq!(setup.chat.decide(other, approved, true).await, Ok(None));
    let (id, ..) = setup.link.task().await;
    setup.link.answer_with(id, "seen", false, png()).await;
    let output = finished(task).await.expect("the window");
    assert!(!output.images.is_empty());
    let asked = setup.newest("approval_requested").await;
    assert_eq!(shots.next().await, (asked, 0, png()));
    setup.harness.finish().await;
}
