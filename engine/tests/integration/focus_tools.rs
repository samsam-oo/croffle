//! What a turn saw decides its next input, against a real node link: an
//! input without its look asks for no approval and reaches no node, one that
//! failed is not followed by a desktop input, and an image the CLI just got
//! is not sent again.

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
    assert_eq!((first.text.as_str(), first.image.is_some()), ("one", true));
    let second = setup.answered(LOOK, "two", false, png()).await;
    assert!(second.text.starts_with("two\n\n[croffle] "), "the new text");
    assert!(second.image.is_none() && second.observation);

    // The same node named, or not, is the same source.
    let named = format!(
        r#"/computer@{} {{"type":"get_window_state","pid":42,"window_id":7}}"#,
        setup.node.id
    );
    let third = setup.answered(&named, "three", false, png()).await;
    assert!(third.image.is_none());

    // The next turn's CLI has not seen it.
    setup.focus = Arc::default();
    let other = setup.answered(LOOK, "one", false, png()).await;
    assert_eq!((other.text.as_str(), other.image.is_some()), ("one", true));
    setup.harness.finish().await;
}
