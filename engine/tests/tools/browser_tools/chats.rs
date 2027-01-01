//! Several chats of one bot in its one browser, which keeps a tab for each:
//! no action of a chat goes to the tab of another one, one that comes while
//! another runs waits for it, and views name the chat in its tab.

use croffle_engine::nodes::browser::QUEUE_TIMEOUT;

use super::*;

const OPEN: &str = r#"/browser {"type":"open","url":"https://example.com/form"}"#;

/// `action` as it is sent for a chat with the tabs `own` beside `others`.
fn pinned(mut action: Value, own: &[&str], others: &[&str]) -> Value {
    action["pin"] = json!({ "own": own, "others": others });
    action
}

/// The answer `text` with the browser's line about its tabs.
fn lined(own: &[&str], open: &[&str], text: &str) -> String {
    let line = json!({ "own": own, "open": open });
    format!("Croffle-tab/1 {line}\n{text}")
}

fn click() -> Value {
    json!({ "type": "click", "ref": "@e1" })
}

/// Answers the next call, which must be `action`.
async fn answers(service: &BrowserService, bot: i64, action: &Value, text: &str) {
    let call = service_call(service, bot).await;
    assert_eq!(call.action, *action);
    call.answer(text, false, &[]).await;
}

/// The setup with a browser where its chat has the tab `t1` and the other one
/// `t2`, both seen; also that other chat and its turn.
async fn two_chats(setup: &Setup, service: &BrowserService) -> (i64, i64) {
    let bot = setup.bot;
    let look = json!({ "type": "snapshot" });
    let page = format!("url: {PAGE}\n\n@e1");
    let task = setup.spawn(setup.turn, SNAPSHOT);
    let sent = pinned(look.clone(), &[], &[]);
    answers(service, bot, &sent, &lined(&["t1.a"], &["t1.a"], &page)).await;
    assert_eq!(finished(task).await, Ok(page.clone()));

    let (session, turn) = setup.beside().await;
    let task = setup.spawn_in(bot, session, turn, OPEN);
    let open = ["t1.a", "t2.b"];
    let sent = pinned(json!({ "type": "resume", "url": PAGE }), &[], &["t1.a"]);
    let state = landed("t2", PAGE).to_string();
    answers(service, bot, &sent, &lined(&["t2.b"], &open, &state)).await;
    let sent = pinned(observe(false), &["t2.b"], &["t1.a"]);
    let seen = observation("page", "t2", PAGE, "@e1");
    answers(service, bot, &sent, &lined(&["t2.b"], &open, &seen)).await;
    assert_eq!(finished(task).await, Ok(seen));
    (session, turn)
}

/// The refs of a chat hold while another one works in its own tab, in a
/// signed-in profile too, and its action waits for the running one.
#[tokio::test]
async fn an_action_waits_for_another_chats_and_then_goes_to_its_own_tab() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve_pins());
    let open = ["t1.a", "t2.b"];
    for protected in [false, true] {
        if protected {
            setup.protect().await;
        }
        // After a takeover both look at their tabs again.
        let (session, turn) = if protected {
            let beside = setup.beside().await;
            let task = setup.spawn(setup.turn, SNAPSHOT);
            let look = json!({ "type": "snapshot" });
            let sent = pinned(look, &["t1.a"], &["t2.b"]);
            let page = lined(&["t1.a"], &open, "@e1");
            answers(&service, bot, &sent, &page).await;
            finished(task).await.expect("a look");
            beside
        } else {
            two_chats(&setup, &service).await
        };

        let read = r#"/browser {"type":"read"}"#;
        let theirs = setup.spawn_in(bot, session, turn, read);
        let running = service_call(&service, bot).await;
        let ours = setup.spawn(setup.turn, CLICK);
        service.idle().await;
        assert!(!ours.is_finished(), "it waits");
        running
            .answer(&lined(&["t2.b"], &open, "text"), false, &[])
            .await;
        // A third chat in the protected round has no tab: it took on `t2`.
        assert_eq!(finished(theirs).await, Ok("text".to_owned()));

        let state = landed("t1", PAGE).to_string();
        let sent = pinned(click(), &["t1.a"], &["t2.b"]);
        answers(&service, bot, &sent, &lined(&["t1.a"], &open, &state)).await;
        let sent = pinned(observe(true), &["t1.a"], &["t2.b"]);
        let same = observation("same", "t1", PAGE, "Nothing changed.");
        answers(&service, bot, &sent, &lined(&["t1.a"], &open, &same)).await;
        assert_eq!(finished(ours).await, Ok(same));
        if !protected {
            // As that chat has ended, nobody has its tab any more.
            sqlx::query(
                "UPDATE croffle.sessions SET archived = true, ai_turn = NULL WHERE id = $1",
            )
            .bind(session)
            .execute(setup.pool())
            .await
            .expect("archive");
        }
    }
    service.idle().await;
    setup.harness.finish().await;
}

/// Nothing is sent for an action whose turn ended, that waited too long, or
/// that the user came before.
#[tokio::test]
async fn a_waiting_action_ends_with_its_turn_its_time_or_the_users_control() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve_pins());
    let (session, turn) = two_chats(&setup, &service).await;
    let theirs = setup.spawn_in(bot, session, turn, SNAPSHOT);
    let running = service_call(&service, bot).await;

    // The call logs its start just before it queues behind the running one.
    // The closure hands the queued call back still running, for the caller to end.
    #[allow(clippy::async_yields_async)]
    let queued = async |session, turn| {
        let after = setup.events.latest().await.expect("latest cursor");
        let mut changes = setup.events.subscribe();
        let waiting = setup.spawn_in(bot, session, turn, OPEN);
        tokio::time::timeout(WAIT, async {
            loop {
                changes.recv().await.expect("event");
                let events = setup.events.page(after).await.expect("read events");
                if events
                    .iter()
                    .any(|event| event.session_id == session && event.kind == "ai_tool")
                {
                    break;
                }
            }
        })
        .await
        .expect("the action starts");
        waiting
    };
    let ended = setup.beside().await;
    let waiting = queued(ended.0, ended.1).await;
    sqlx::query("UPDATE croffle.sessions SET ai_turn = NULL WHERE id = $1")
        .bind(ended.0)
        .execute(setup.pool())
        .await
        .expect("end the turn");
    let start = tokio::time::Instant::now();
    assert_eq!(finished(waiting).await, Err(Fault::Conflict));
    assert!(start.elapsed() < QUEUE_TIMEOUT / 2);

    let start = tokio::time::Instant::now();
    let waiting = queued(setup.session, setup.turn).await;
    // Leave the end of the wait to the queue's own timer.
    pass(QUEUE_TIMEOUT - MARGIN).await;
    let waited = finished(waiting).await;
    assert_eq!(waited, Err(Fault::Limited));
    assert!(start.elapsed() >= QUEUE_TIMEOUT);

    let mut viewer = Viewer::open(&setup, Target::Default).await;
    let waiting = queued(setup.session, setup.turn).await;
    let start = tokio::time::Instant::now();
    viewer.send("take").await;
    assert_eq!(finished(waiting).await, Err(Fault::Conflict));
    assert!(start.elapsed() < QUEUE_TIMEOUT / 2);
    running
        .answer(&lined(&["t2.b"], &["t1.a", "t2.b"], "@e1"), false, &[])
        .await;
    finished(theirs).await.expect("their look");
    viewer.answered("ok").await;
    service.idle().await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_tab_is_chosen_from_the_chats_own_list_and_never_another_chats() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve_pins());
    let (session, turn) = two_chats(&setup, &service).await;
    let tab = |index: u32| format!(r#"/browser {{"type":"tab","index":{index}}}"#);
    conflicts(setup.execute(&tab(0)).await);

    let task = setup.spawn(setup.turn, r#"/browser {"type":"tabs"}"#);
    let sent = pinned(json!({ "type": "tabs" }), &["t1.a"], &["t2.b"]);
    let open = ["t0.z", "t1.a", "t2.b"];
    let list = "0: z\n1 (active): a\n2 (another chat): b\n";
    answers(&service, bot, &sent, &lined(&["t1.a"], &open, list)).await;
    assert_eq!(finished(task).await, Ok(list.to_owned()));
    conflicts(setup.execute(&tab(2)).await);

    // The user's tab in front of the others closes, which moves them.
    let task = setup.spawn_in(bot, session, turn, SNAPSHOT);
    let page = lined(&["t2.b"], &["t1.a", "t2.b"], "@e1");
    service_call(&service, bot)
        .await
        .answer(&page, false, &[])
        .await;
    finished(task).await.expect("their look");
    let task = setup.spawn(setup.turn, &tab(1));
    let mut sent = pinned(json!({ "type": "tab", "index": 1 }), &["t1.a"], &["t2.b"]);
    sent["pin"]["to"] = "t1.a".into();
    let state = landed("t1", PAGE).to_string();
    let open = ["t1.a", "t2.b"];
    answers(&service, bot, &sent, &lined(&["t1.a"], &open, &state)).await;
    let sent = pinned(observe(false), &["t1.a"], &["t2.b"]);
    let page = observation("page", "t1", PAGE, "@e1");
    answers(&service, bot, &sent, &lined(&["t1.a"], &open, &page)).await;
    assert_eq!(finished(task).await, Ok(page));
    service.idle().await;
    setup.harness.finish().await;
}

/// A browser from before `pin` is sent nothing it does not know, and still no
/// chat acts in the tab another one opened.
#[tokio::test]
async fn an_older_browser_gives_the_second_chat_a_new_tab() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve());
    let state = landed("t1", PAGE).to_string();
    let seen = observation("page", "t1", PAGE, "@e1");
    let opened = [
        (json!({ "type": "resume", "url": PAGE }), state.as_str()),
        (observe(false), seen.as_str()),
    ];
    let answer = setup.browses(&service, OPEN, &opened).await;
    assert_eq!(answer, Ok(seen));

    let (session, turn) = setup.beside().await;
    for action in [SNAPSHOT, r#"/browser {"type":"press","key":"Enter"}"#] {
        let task = setup.spawn_in(bot, session, turn, action);
        conflicts(finished(task).await);
    }
    let task = setup.spawn_in(bot, session, turn, OPEN);
    let sent = json!({ "type": "new_tab", "url": PAGE });
    let state = landed("t2", PAGE).to_string();
    answers(&service, bot, &sent, &state).await;
    let seen = observation("page", "t2", PAGE, "@e1");
    answers(&service, bot, &observe(false), &seen).await;
    assert_eq!(finished(task).await, Ok(seen));

    // Now the first chat is the one that has to go back to its own tab.
    let press = r#"/browser {"type":"press","key":"Enter"}"#;
    conflicts(setup.execute(press).await);
    let task = setup.spawn(setup.turn, r#"/browser {"type":"tab","index":0}"#);
    let state = landed("t1", PAGE).to_string();
    answers(&service, bot, &json!({ "type": "tab", "index": 0 }), &state).await;
    let seen = observation("page", "t1", PAGE, "@e1");
    answers(&service, bot, &observe(false), &seen).await;
    assert_eq!(finished(task).await, Ok(seen));
    service.idle().await;
    setup.harness.finish().await;
}

/// The view learns which chat works in which tab, and that it is at work, also
/// when the picture stays as it is.
#[tokio::test]
async fn a_view_names_the_chat_that_works_in_a_tab() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve_pins());
    let mut viewer = Viewer::open(&setup, Target::Default).await;
    viewer.send("watch").await;
    let look = service_call(&service, bot).await;
    let tab = |index: u32, id: &str, pin: &str| json!({ "index": index, "title": id, "active": index == 0, "id": id, "pin": pin });
    let tabs = [tab(0, "t1", "t1.a"), tab(1, "t2", "t2.b")];
    let page = json!({ "seen": "a", "url": PAGE, "tabs": tabs, "width": 1536 });
    look.answer(&page.to_string(), false, &png()).await;
    let shown = async |viewer: &mut Viewer| {
        let Message::Text(text) = viewer.next().await else {
            panic!("expected a page");
        };
        let page: Value = serde_json::from_str(&text).expect("JSON");
        assert!(page["tabs"][0].get("pin").is_none(), "{page}");
        let named = |at: usize| {
            let tab = &page["tabs"][at];
            (tab["chat"].clone(), tab["busy"].clone())
        };
        (page["type"].clone(), named(0), named(1))
    };
    let nobody = (Value::Null, Value::Null);
    assert_eq!(
        shown(&mut viewer).await,
        (json!("frame"), nobody.clone(), nobody.clone())
    );
    viewer.next().await;
    // The next look stays under way: nothing in the browser changes.
    let _look = service_call(&service, bot).await;

    let task = setup.spawn(setup.turn, SNAPSHOT);
    let page = lined(&["t2.b"], &["t1.a", "t2.b"], "@e1");
    service_call(&service, bot)
        .await
        .answer(&page, false, &[])
        .await;
    finished(task).await.expect("a look");
    let ours = (json!(setup.session.to_string()), json!(true));
    assert_eq!(shown(&mut viewer).await, (json!("page"), nobody, ours));
    setup.harness.finish().await;
}
