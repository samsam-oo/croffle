//! The `ai_screen` event of AI turns against real node links: a computer
//! action names the turn and the node that runs it once that node has it,
//! before it answers; a call that waits, is refused, or reaches no node
//! names none; and failing to store the event neither fails nor repeats
//! the action.

use super::*;

const CLICK: &str = r#"/computer {"type":"click","x":1,"y":2}"#;
const WINDOWS: &str = r#"/computer {"type":"list_windows"}"#;

impl Setup {
    /// Bot, session, actor, approval ID, and text of every [`AI_SCREEN`]
    /// event, in order.
    pub(super) async fn screens(&self) -> Vec<(i64, i64, i64, i64, String)> {
        sqlx::query_as(
            "SELECT bot_id, session_id, actor_id, approval_id, text \
             FROM croffle.events WHERE kind = $1 ORDER BY cursor",
        )
        .bind(AI_SCREEN)
        .fetch_all(self.pool())
        .await
        .expect("read screen events")
    }

    /// Waits until `count` [`AI_SCREEN`] events are stored and answers the
    /// last one.
    pub(super) async fn screen_shown(&self, count: usize) -> (i64, i64, i64, i64, String) {
        tokio::time::timeout(WAIT, async {
            loop {
                let mut screens = self.screens().await;
                if screens.len() >= count {
                    assert_eq!(screens.len(), count);
                    return screens.pop().expect("a screen event");
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("screen event in time")
    }
}

#[tokio::test]
async fn an_approved_action_names_its_screen_before_the_node_answers() {
    let mut setup = Setup::start().await;
    let (other, node) = (setup.other.id, setup.node.id);
    // The chat that runs the action is not the first one.
    let (bot, session, turn) = setup.chat_of("second").await;

    let mut approval = 0;
    for (count, action) in [(1, CLICK), (2, WINDOWS)] {
        let task = setup.spawn_in(bot, session, turn, action);
        approval = setup.pending(turn, approval).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(
            setup.screens().await.len(),
            count - 1,
            "a pending action uses no screen"
        );

        assert_eq!(setup.chat.decide(other, approval, true).await, Ok(None));
        let (id, ..) = setup.link.task().await;
        assert_eq!(
            setup.screen_shown(count).await,
            (bot, session, other, 0, format!("{turn}:{node}"))
        );
        assert!(!task.is_finished(), "the node has not answered yet");
        setup.link.answer(id, "done", false).await;
        assert_eq!(finished(task).await, Ok("done".to_owned()));
        assert_eq!(setup.screens().await.len(), count);
    }
    setup.harness.finish().await;
}

#[tokio::test]
async fn the_event_names_the_node_that_ran_the_action() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let first = setup.node.id;
    let node = pair(setup.pool(), Kind::Node, 4).await;
    let second = node.id;
    nodes::grant(setup.pool(), second, SHELL | FILES | SCREEN)
        .await
        .expect("grant");
    let mut link = Node::connect(setup.harness.addr(), &node.key).await;

    // Two screens qualify: without a selector none is used.
    assert_eq!(setup.execute(CLICK).await, Err(Fault::Conflict));
    assert_eq!(setup.screens().await, []);

    let named = format!(r#"/computer@{second} {{"type":"screenshot"}}"#);
    let task = setup.spawn(setup.turn, &named);
    let (id, ..) = link.task().await;
    assert_eq!(setup.screen_shown(1).await.4, setup.screen(second));
    link.answer(id, "no display", true).await;
    assert_eq!(finished(task).await, Ok("error: no display".to_owned()));

    // Once the first node loses its screen, the other is the only choice.
    setup
        .hub
        .set_scopes(setup.pool(), setup.device.id, first, SHELL | FILES, 0, None)
        .await
        .expect("withdraw the screen");
    let closed = tokio::time::timeout(WAIT, setup.link.0.next())
        .await
        .expect("link closes in time");
    assert!(matches!(closed, Some(Ok(Message::Close(_)))), "{closed:?}");
    let task = setup.spawn(setup.turn, r#"/computer {"type":"screenshot"}"#);
    let (id, ..) = link.task().await;
    assert_eq!(setup.screen_shown(2).await.4, setup.screen(second));
    link.answer_with(id, "{}", false, png()).await;
    let answer = finished(task).await.expect("screenshot");
    offers(&answer, "{}", setup.newest("ai_tool").await);
    let task = setup.spawn(setup.turn, CLICK);
    let (id, ..) = link.task().await;
    assert_eq!(setup.screen_shown(3).await.4, setup.screen(second));
    link.answer(id, "clicked", false).await;
    assert_eq!(finished(task).await, Ok("clicked".to_owned()));
    setup.harness.finish().await;
}

#[tokio::test]
async fn calls_without_a_dispatched_computer_action_name_no_screen() {
    let mut setup = Setup::start().await;
    let (device, other, node) = (setup.device.id, setup.other.id, setup.node.id);

    // Denied, and expired with its turn.
    let task = setup.spawn(setup.turn, CLICK);
    let denied = setup.pending(setup.turn, 0).await;
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    let task = setup.spawn(setup.turn, WINDOWS);
    setup.pending(setup.turn, denied).await;
    setup.expire(setup.turn).await;
    assert_eq!(finished(task).await, Err(Fault::Forbidden));

    // Other node actions, and the same action typed in chat.
    setup.store_approvals(setup.bot, &[]).await;
    setup.probe().await;
    let typed = tokio::spawn({
        let (hub, pool, bot) = (setup.hub.clone(), setup.pool().clone(), setup.bot);
        async move { hub.execute(&pool, device, bot, CLICK).await }
    });
    let (id, name, _) = setup.link.task().await;
    assert_eq!(name, "computer");
    setup.link.answer(id, "clicked", false).await;
    assert_eq!(finished(typed).await, Ok("clicked".to_owned()));

    // Malformed, without the screen grant, and to an unknown node.
    assert_eq!(
        setup.execute(r#"/computer {"type":"zoom"}"#).await,
        Err(Fault::Invalid)
    );
    nodes::grant(setup.pool(), node, SHELL | FILES)
        .await
        .expect("grant");
    let named = format!("/computer@{node} {{\"type\":\"list_windows\"}}");
    assert_eq!(setup.execute(&named).await, Err(Fault::Forbidden));
    let unknown = format!(r#"/computer@{} {{"type":"screenshot"}}"#, node + 100);
    assert_eq!(setup.execute(&unknown).await, Err(Fault::Invalid));

    // A granted node that is offline.
    let offline = pair(setup.pool(), Kind::Node, 4).await.id;
    nodes::grant(setup.pool(), offline, SCREEN)
        .await
        .expect("grant");
    let named = format!(r#"/computer@{offline} {{"type":"list_windows"}}"#);
    assert_eq!(setup.execute(&named).await, Err(Fault::Unavailable));

    assert_eq!(setup.screens().await, []);
    setup.harness.finish().await;
}

/// A turn cancelled while its action is on the way to the node logs the
/// outcome, but no screen after its ending.
#[tokio::test]
async fn a_turn_that_ended_meanwhile_names_no_screen() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let device = setup.device.id;
    // Names its node, since choosing one would read the grants earlier.
    let click = format!(
        r#"/computer@{} {{"type":"click","x":1,"y":2}}"#,
        setup.node.id
    );
    // Holds the call between its turn check and its dispatch, at the read
    // of the node's grant.
    let mut held = setup.pool().begin().await.expect("begin");
    sqlx::query("LOCK TABLE croffle.node_grants IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *held)
        .await
        .expect("lock grants");
    let task = setup.spawn(setup.turn, &click);
    tokio::time::timeout(WAIT, async {
        while setup.log().await.is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("action logged in time");
    setup.update(setup.turn, true, HOUR).await;
    held.rollback().await.expect("release grants");

    let (id, ..) = setup.link.task().await;
    setup.link.answer(id, "clicked", false).await;
    assert_eq!(finished(task).await, Ok("clicked".to_owned()));
    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, &click),
            entry("result", 0, device, "clicked"),
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn failing_to_store_the_event_neither_fails_nor_repeats_the_action() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let device = setup.device.id;
    let admin = setup.harness.db.pool().await;
    sqlx::query(
        "ALTER TABLE croffle.event_records \
         ADD CONSTRAINT no_screens CHECK (kind <> 'ai_screen')",
    )
    .execute(&admin)
    .await
    .expect("refuse screen events");
    admin.close().await;

    let task = setup.spawn(setup.turn, CLICK);
    let (id, name, _) = setup.link.task().await;
    assert_eq!(name, "computer");
    setup.link.answer(id, "clicked", false).await;
    assert_eq!(finished(task).await, Ok("clicked".to_owned()));
    // The node's next task is the probe, so the click was sent once.
    setup.probe().await;
    let mut log = setup.log().await;
    log.truncate(log.len() - 2);
    assert_eq!(
        log,
        [
            entry("ai_tool", 0, device, CLICK),
            entry("result", 0, device, "clicked"),
        ]
    );
    setup.harness.finish().await;
}
