//! The replay fence precedes even a queued node write, and an unknown
//! report's read-only boundary does not trust its caller's classification.

use super::*;

#[tokio::test]
async fn restart_fences_a_node_call_before_delivery_and_keeps_unknown_on_drop() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let action = "/run echo recovery-fence";
    let task = setup.spawn(setup.turn, action);
    let (_, name, _) = setup.link.task().await;
    assert_eq!(name, "shell");
    // We have deliberately not replied. Delivery cannot precede this commit.
    let (blocked, calls): (bool, Vec<u8>) = sqlx::query_as(
        "SELECT restart_blocked, restart_calls FROM croffle.event_records WHERE cursor = $1",
    )
    .bind(setup.turn)
    .fetch_one(setup.pool())
    .await
    .expect("durable fence");
    assert!(blocked);
    assert!(
        calls
            .chunks_exact(tools::identity(action).len())
            .any(|id| id == tools::identity(action))
    );
    task.abort();
    assert!(task.await.expect_err("aborted").is_cancelled());
    croffle_engine::chat::recover(setup.pool())
        .await
        .expect("recover");
    let state: String =
        sqlx::query_scalar("SELECT restart_state FROM croffle.event_records WHERE cursor = $1")
            .bind(setup.turn)
            .fetch_one(setup.pool())
            .await
            .expect("recovery disposition");
    assert_eq!(state, "notice");
    setup.harness.finish().await;
}

#[tokio::test]
async fn restart_read_only_report_blocks_every_mutating_route_even_when_misclassified() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let mut focus = Focus::default();
    focus.recovery_read_only();
    for action in [
        "/run echo duplicate",
        "/write report.txt\nduplicate",
        "/say slack duplicate",
        "/react slack 1 eyes",
        r#"/manage {"op":"settings_set","key":"anything","value":true}"#,
        r#"/ask {"questions":[]}"#,
        r#"/notify {"op":"send","text":"duplicate"}"#,
        r#"/bots {"op":"delegate","jobs":[]}"#,
        r#"/acp {"op":"start","node":1,"text":"duplicate"}"#,
        r#"/mcp {"op":"call","id":"test","name":"read_labeled_but_untrusted"}"#,
        r#"/mcp {"op":"tools","id":"test"}"#,
        r#"/browser {"type":"snapshot"}"#,
        r#"/secrets {"op":"login"}"#,
        r#"/doc {"op":"edit","id":1,"content":"duplicate"}"#,
        r#"/schedule {"op":"create","body":"duplicate"}"#,
        r#"/images {"op":"generate","prompt":"duplicate"}"#,
        "/room call all",
    ] {
        let result = tools::execute_classified(&setup.context(), &focus, action, None).await;
        assert_eq!(
            result.map(|output| output.text),
            Err(Fault::Conflict),
            "{action}"
        );
    }
    assert!(setup.slack.sent().is_empty());
    assert!(
        setup.log().await.is_empty(),
        "not even an approval is created"
    );
    // A real permitted evidence read still reaches the node.
    let (pool, hub, ai, events, channels) = (
        setup.pool().clone(),
        setup.hub.clone(),
        setup.ai.clone(),
        setup.events.clone(),
        setup.channels.clone(),
    );
    let (device, session, bot, turn) = (setup.device.id, setup.session, setup.bot, setup.turn);
    let read = tokio::spawn(async move {
        let context = Context {
            pool: &pool,
            ai: &ai,
            events: &events,
            nodes: &hub,
            channels: &channels,
            device,
            session,
            bot,
            turn,
            approval_mode: ApprovalMode::Auto,
            calls: None,
            question_cursor: None,
            reaction_room: None,
            call: None,
        };
        tools::execute(&context, &focus, "/read report.txt").await
    });
    let (id, name, _) = setup.link.task().await;
    assert_eq!(name, "read_file");
    setup.link.answer(id, "already finished", false).await;
    assert_eq!(
        read.await
            .expect("read joined")
            .expect("evidence read")
            .text,
        "already finished"
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn restart_fences_read_labeled_shell_calls_before_execution() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let task = setup.spawn(setup.turn, "/run git status --short");
    let (id, name, _) = setup.link.task().await;
    assert_eq!(name, "shell");
    let blocked: bool =
        sqlx::query_scalar("SELECT restart_blocked FROM croffle.event_records WHERE cursor = $1")
            .bind(setup.turn)
            .fetch_one(setup.pool())
            .await
            .expect("fenced external program");
    assert!(blocked);
    setup.link.answer(id, "\n[exit status 0]", false).await;
    assert!(finished(task).await.is_ok());
    setup.harness.finish().await;
}
