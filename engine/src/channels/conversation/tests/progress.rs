//! What Slack shows of an answer that takes a while: the session status, the
//! plan with its steps, the lookup an AI run may make, and the stop button.

use super::*;
use crate::ai::lookup::Request;

const ANSWER: &str = "Release 7 shipped.";
const POST: &str = "chat.postMessage";
/// The only action a run may take.
const LOOKUP: &str = "/channel-context";
/// All a step may say.
const TITLES: [&str; 5] = [
    "대화 내용 확인",
    "답변 작성",
    "최근 대화 다시 확인",
    "새 소식 반영",
    "답변 점검",
];

/// What Slack refuses and why, what follows the start of the plan, the
/// outcome, and how the last event of the chat begins, or the way of one that
/// names the question.
type Case<'a> = (
    &'a [(&'a str, &'a str)],
    &'a [&'a str],
    Result<(), Fault>,
    &'a str,
);

/// What the calls did, in order: a session status by its name, everything
/// else by its method. Renewals, progress within a plan, and reactions are
/// left out.
fn story(calls: &[(String, Value)]) -> Vec<String> {
    let mut busy = false;
    let mut told = Vec::new();
    for (method, body) in calls {
        let step = match method.as_str() {
            SESSION => {
                let status = body["status"].as_str().expect("a status");
                let renewed = busy && status == "processing";
                busy = status == "processing";
                if renewed {
                    continue;
                }
                status
            }
            STATUS if body["status"] == "" => "status off",
            STATUS => "status on",
            STOP if body["blocks"].is_array() => "stop with answer",
            APPEND | "reactions.add" | "reactions.remove" => continue,
            method => method.trim_start_matches("chat."),
        };
        told.push(step.to_owned());
    }
    told
}

/// Adds to `calls` what is still to come and checks that the story is
/// `expected`, and that nothing follows it.
async fn tells(
    live: &Live,
    mut calls: Vec<(String, Value)>,
    expected: &[&str],
) -> Vec<(String, Value)> {
    let ended = async {
        while story(&calls).len() < expected.len() {
            sleep(Duration::from_millis(5)).await;
            calls.extend(live.calls());
        }
    };
    // The comparison says more than a timeout would.
    let _ = timeout(Duration::from_secs(5), ended).await;
    sleep(typing::RENEW * 2).await;
    calls.extend(live.calls());
    assert_eq!(story(&calls), expected);
    calls
}

/// How many calls hold `text`.
fn holding(calls: &[(String, Value)], text: &str) -> usize {
    calls
        .iter()
        .filter(|(_, body)| body.to_string().contains(text))
        .count()
}

/// The last state of each step of the plan, in the order they came up.
fn rows(calls: &[(String, Value)]) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = Vec::new();
    for (method, body) in calls {
        if ![START, APPEND, STOP].contains(&method.as_str()) {
            continue;
        }
        for chunk in body["chunks"].as_array().into_iter().flatten() {
            if chunk["type"] == "plan_update" {
                continue;
            }
            assert_eq!(chunk["type"], "task_update");
            let known = ["type", "id", "title", "status"];
            let fields = chunk.as_object().expect("a chunk");
            assert!(fields.keys().all(|key| known.contains(&key.as_str())));
            let field = |name: &str| chunk[name].as_str().expect("text").to_owned();
            assert!(TITLES.contains(&field("title").as_str()));
            let (id, status) = (field("id"), field("status"));
            match rows.iter_mut().find(|(at, _)| *at == id) {
                Some(row) => row.1 = status,
                None => rows.push((id, status)),
            }
        }
    }
    rows
}

/// A person's question on Slack whose AI may look things up, and does so.
async fn curious(answer: &str) -> Live {
    let mut live = Live::with(answer, "slack", typing_rules("thread")).await;
    live.follow_updates();
    live.look_up(&[LOOKUP]);
    live
}

/// Processes `m` with an AI that, once it looked things up, thinks until
/// `meanwhile` is done; returns the calls up to then and the outcome.
async fn work(
    live: &Live,
    state: &AppState,
    m: &Incoming,
    meanwhile: impl Future<Output = ()>,
) -> (Vec<(String, Value)>, Result<(), Fault>) {
    let pause = live.dir.path().join("pause");
    fs::write(&pause, "").expect("make it pause");
    let working = async {
        meanwhile.await;
        let calls = live.calls();
        fs::remove_file(&pause).expect("let it go on");
        calls
    };
    tokio::join!(working, live.process(state, m))
}

async fn owner(live: &Live) -> String {
    bot_name(&live.db.pool, live.c.config.owner)
        .await
        .expect("bot")
}

#[tokio::test]
async fn a_slow_answer_ends_the_plan_that_showed_its_steps() {
    let live = Live::with(ANSWER, "slack", typing_rules("thread")).await;
    let m = asked("what shipped?");
    let (during, done) = live.think(&live.state, &m, START, 1).await;
    assert_eq!(done, Ok(()));
    let calls = tells(
        &live,
        during,
        &["processing", "startStream", "stop with answer"],
    )
    .await;

    let body = |method: &str| {
        let found = calls.iter().find(|(name, _)| name == method);
        &found.expect("a call").1
    };
    assert_eq!(
        *body(SESSION),
        json!({ "channel_id": LIVE_ROOM, "thread_ts": MESSAGE, "status": "processing" })
    );
    let start = body(START);
    assert_eq!(start["channel"], LIVE_ROOM);
    assert_eq!(start["thread_ts"], MESSAGE);
    assert_eq!(start["recipient_user_id"], USER);
    assert_eq!(start["recipient_team_id"], TEAM);
    assert_eq!(start["task_display_mode"], "plan");
    let stop = body(STOP);
    assert_eq!(stop["ts"], STREAM);
    assert_eq!(stop["session_status"], "active");
    assert_eq!(stop["blocks"][0]["text"]["text"], ANSWER);
    // The answer comes whole and once, the question never.
    assert_eq!(holding(&calls, ANSWER), 1);
    assert_eq!(holding(&calls, "what shipped?"), 0);

    let rows = rows(&calls);
    assert!(rows.iter().any(|(id, _)| id == "answer"));
    assert!(!rows.iter().any(|(id, _)| id.starts_with("lookup")));
    assert!(rows.iter().all(|(_, status)| status == "complete"));
    let last = shown(&live.db).await.pop().expect("an event");
    assert_eq!(
        last.1,
        format!("slack {STREAM} out {}\n{ANSWER}", owner(&live).await)
    );
    assert_eq!(live.modes(), ["isolated"]);
    live.db.drop().await;
}

#[tokio::test]
async fn a_direct_message_needs_no_team_for_its_plan() {
    let mut live = Live::with(ANSWER, "slack", typing_rules("same")).await;
    live.c.config.rules.dm = true;
    let m = within(
        MESSAGE,
        Incoming {
            room: "D0TESTROOM".to_owned(),
            dm: true,
            team: None,
            ..asked_as("1700000000.000300")
        },
    );
    let (during, done) = live.think(&live.state, &m, START, 1).await;
    assert_eq!(done, Ok(()));
    let calls = tells(
        &live,
        during,
        &["processing", "startStream", "stop with answer"],
    )
    .await;
    let (_, start) = calls
        .iter()
        .find(|(name, _)| name == START)
        .expect("a start");
    assert_eq!(start["thread_ts"], MESSAGE);
    assert!(start.get("recipient_team_id").is_none());
    live.db.drop().await;
}

#[tokio::test]
async fn a_plan_that_fails_neither_costs_nor_repeats_the_answer() {
    let live = curious(ANSWER).await;
    let bot = owner(&live).await;
    let ambiguous = "internal_error";
    let ended = "message_not_in_streaming_state";
    let posted = format!("slack {POSTED} out {bot}\n");
    let streamed = format!("slack {STREAM} out {bot}\n");
    let cases: [Case<'_>; 10] = [
        // No answer was ever in a plan that may not be there.
        (
            &[(START, ambiguous)],
            &["postMessage", "active"],
            Ok(()),
            &posted,
        ),
        (
            &[(START, "feature_disabled")],
            &["postMessage", "active"],
            Ok(()),
            &posted,
        ),
        // It may have the answer, so it has to go first.
        (
            &[(STOP, ambiguous)],
            &["stop with answer", "delete", "postMessage", "active"],
            Ok(()),
            &posted,
        ),
        (
            &[
                (STOP, ambiguous),
                ("chat.delete", ambiguous),
                ("chat.delete", ambiguous),
                ("chat.delete", ambiguous),
            ],
            &[
                "stop with answer",
                "delete",
                "delete",
                "delete",
                "stopStream",
            ],
            Err(Fault::Unavailable),
            "failed",
        ),
        (
            &[(STOP, "invalid_chunks")],
            &["stop with answer", "postMessage", "stopStream"],
            Ok(()),
            &posted,
        ),
        // Closed, whatever the reason, it took nothing.
        (
            &[(STOP, ended)],
            &["stop with answer", "active", "postMessage"],
            Ok(()),
            &posted,
        ),
        (
            &[(STOP, "stopped_by_user")],
            &["stop with answer", "active", "postMessage"],
            Ok(()),
            &posted,
        ),
        (
            &[(APPEND, "invalid_chunks")],
            &["stop with answer"],
            Ok(()),
            &streamed,
        ),
        (
            &[(APPEND, ended)],
            &["active", "postMessage"],
            Ok(()),
            &posted,
        ),
        (
            &[(APPEND, "stopped_by_user")],
            &["active", "postMessage"],
            Ok(()),
            &posted,
        ),
    ];
    for (at, (refused, expected, outcome, event)) in cases.into_iter().enumerate() {
        for (method, error) in refused {
            live.fake.refuse(method, error);
        }
        let m = asked_as(&format!("17000001{at:02}.000100"));
        let meanwhile = async {
            live.fake.until(START, 1).await;
            if refused[0].0 == APPEND {
                // News makes it start over, which is one more step.
                let news = alert(asked_as(&format!("17000001{at:02}.000200")));
                hear(&live.db.pool, &live.c, &news).await;
                live.fake.until(APPEND, 1).await;
            }
        };
        let (during, done) = work(&live, &live.state, &m, meanwhile).await;
        assert_eq!(done, outcome, "case {at}");
        let expected: Vec<&str> = ["processing", "startStream"]
            .into_iter()
            .chain(expected.iter().copied())
            .collect();
        let calls = tells(&live, during, &expected).await;
        let tries = expected
            .iter()
            .filter(|step| ["stop with answer", "postMessage"].contains(step))
            .count();
        assert_eq!(holding(&calls, ANSWER), tries, "case {at}");
        let last = shown(&live.db).await.pop().expect("an event").1;
        if event.contains(' ') {
            assert!(last.starts_with(event), "case {at}: {last}");
        } else {
            assert!(
                last.starts_with(&format!("slack {} {event} {bot}\n", m.id)),
                "case {at}: {last}"
            );
        }
    }
    live.db.drop().await;
}

#[tokio::test]
async fn a_plan_closed_early_is_no_stop_unless_the_asker_says_so() {
    let rules = json!({
        "receive_only": false, "reply": "thread", "processing": "eyes",
        "completed": "white_check_mark", "failed": "x",
    });
    let mut live = Live::with(ANSWER, "slack", rules).await;
    live.follow_updates();
    live.look_up(&[LOOKUP]);
    let bot = owner(&live).await;
    let press = |thread: &str, user: &str| {
        stop::received(
            &live.state.channels,
            &live.c,
            LIVE_ROOM,
            thread,
            user,
            "1800000000.000000",
        );
    };
    // Closes the plan of `id` while the AI thinks, as the button of `user`.
    let closed = async |id: &str, user: &str| {
        live.fake.until(START, 1).await;
        let news = alert(asked_as(&format!("{id}9")));
        hear(&live.db.pool, &live.c, &news).await;
        live.fake.until(APPEND, 1).await;
        // At work, then not any more.
        live.fake.until(SESSION, 2).await;
        press(id, user);
        sleep(Duration::from_millis(100)).await;
    };

    // Someone else's button closes the plan, but not the turn.
    live.fake.refuse(APPEND, "message_not_in_streaming_state");
    let m = asked("what shipped?");
    let (during, done) = work(&live, &live.state, &m, closed(MESSAGE, "U0STRANGER")).await;
    assert_eq!(done, Ok(()));
    assert_eq!(story(&during), ["processing", "startStream", "active"]);
    assert_eq!(holding(&during, ANSWER), 0);
    let expected = ["processing", "startStream", "active", "postMessage"];
    let mut calls = tells(&live, during, &expected).await;
    assert_eq!(holding(&calls, ANSWER), 1);
    let (_, post) = calls.iter().find(|(name, _)| name == POST).expect("a post");
    assert_eq!(post["channel"], LIVE_ROOM);
    assert_eq!(post["thread_ts"], MESSAGE);
    assert_eq!(post["text"], ANSWER);
    calls.retain(|(method, _)| method.starts_with("reactions."));
    assert_eq!(
        steps(&calls),
        [
            "reactions.add eyes",
            "reactions.remove eyes",
            "reactions.add white_check_mark",
        ]
    );
    let events = shown(&live.db).await;
    assert_eq!(events.len(), 2);
    assert_eq!(events[1].1, format!("slack {POSTED} out {bot}\n{ANSWER}"));
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    assert!(live.calls().is_empty());

    // The asker's own ends both, though the plan closed before it came.
    live.fake.refuse(APPEND, "stopped_by_user");
    let m = asked_as("1700000100.000100");
    let (during, done) = work(&live, &live.state, &m, closed(&m.id, USER)).await;
    assert_eq!(done, Ok(()));
    let calls = tells(&live, during, &["processing", "startStream", "active"]).await;
    assert_eq!(holding(&calls, ANSWER), 0);
    let last = shown(&live.db).await.pop().expect("an event");
    assert_eq!(last.1, format!("slack {} stopped {bot}\n", m.id));

    // Pressed while Slack is refusing the answer for the closed plan.
    for (id, user, posted) in [
        ("1700000200.000100", "U0STRANGER", true),
        ("1700000300.000100", USER, false),
    ] {
        let refused = json!({ "ok": false, "error": "message_not_in_streaming_state" });
        live.fake.answer(STOP, Duration::from_millis(300), refused);
        let m = asked_as(id);
        let started = live.fake.until(START, 1);
        let pressed = async {
            live.fake.until(STOP, 1).await;
            press(id, user);
        };
        let ((during, done), ()) = tokio::join!(work(&live, &live.state, &m, started), pressed);
        assert_eq!(done, Ok(()), "{id}");
        let mut expected = vec!["processing", "startStream", "stop with answer", "active"];
        if posted {
            expected.push("postMessage");
        }
        tells(&live, during, &expected).await;
        let last = shown(&live.db).await.pop().expect("an event").1;
        let recorded = if posted {
            format!("slack {POSTED} out {bot}\n{ANSWER}")
        } else {
            format!("slack {id} stopped {bot}\n")
        };
        assert_eq!(last, recorded);
    }
    live.db.drop().await;
}

#[tokio::test]
async fn a_changed_connection_never_falls_back_to_a_message() {
    // While the AI thinks, and while Slack refuses the answer for a closed
    // plan: the same conflict, but nobody may be answered any more.
    for (method, expected) in [
        (START, &["processing", "startStream"][..]),
        (STOP, &["processing", "startStream", "stop with answer"][..]),
    ] {
        let live = Live::with(ANSWER, "slack", typing_rules("thread")).await;
        let refused = json!({ "ok": false, "error": "message_not_in_streaming_state" });
        live.fake.answer(STOP, Duration::from_millis(500), refused);
        let hold = live.hold();
        let changed = async {
            live.fake.until(START, 1).await;
            if method == STOP {
                fs::remove_file(&hold).expect("let it answer");
                live.fake.until(STOP, 1).await;
            }
            sqlx::query(
                "UPDATE croffle.channel_connections \
                 SET revision = revision + 1, config = jsonb_set(config, '{users}', '[]')",
            )
            .execute(&live.db.pool)
            .await
            .expect("let nobody in");
            if method == START {
                fs::remove_file(&hold).expect("let it answer");
            }
        };
        let m = asked("what shipped?");
        let (done, ()) = tokio::join!(live.process(&live.state, &m), changed);
        assert_eq!(done, Err(Fault::Conflict), "{method}");
        tells(&live, Vec::new(), expected).await;
        // Neither stopped nor failed: nothing is stored for it any more.
        let events = shown(&live.db).await;
        assert_eq!(events.len(), 1, "{method}");
        assert!(events[0].1.starts_with(&format!("slack {MESSAGE} in ")));
        live.db.drop().await;
    }
}

#[tokio::test]
async fn a_plan_open_too_long_makes_way_for_a_message() {
    let live = curious(ANSWER).await;
    let expired = live.fake.until("chat.delete", 1);
    let (during, done) = work(&live, &live.state, &asked("what shipped?"), expired).await;
    assert_eq!(done, Ok(()));
    let expected = [
        "processing",
        "startStream",
        "delete",
        "postMessage",
        "active",
    ];
    let calls = tells(&live, during, &expected).await;
    assert_eq!(holding(&calls, ANSWER), 1);
    live.db.drop().await;
}

#[tokio::test]
async fn sessions_that_never_answer_clearly_give_way_to_the_status() {
    let live = Live::with(ANSWER, "slack", typing_rules("thread")).await;
    for _ in 0..2 {
        live.fake.refuse(SESSION, "internal_error");
    }
    let m = asked("what shipped?");
    let (during, done) = live.think(&live.state, &m, STATUS, 1).await;
    assert_eq!(done, Ok(()));
    // Either may have started one, so it is ended.
    let expected = ["processing", "active", "status on", "postMessage"];
    tells(&live, during, &expected).await;
    live.db.drop().await;
}

#[tokio::test]
async fn an_answer_no_plan_can_show_is_posted_beside_it() {
    // Slack would unfurl a link in a plan.
    let answer = "See https://example.com/7";
    let live = curious(answer).await;
    let started = live.fake.until(START, 1);
    let (during, done) = work(&live, &live.state, &asked("where?"), started).await;
    assert_eq!(done, Ok(()));
    let expected = ["processing", "startStream", "postMessage", "stopStream"];
    let calls = tells(&live, during, &expected).await;
    assert_eq!(holding(&calls, answer), 1);
    live.db.drop().await;
}

#[tokio::test]
async fn a_plan_without_an_answer_is_closed_without_a_word_of_it() {
    let live = curious(SENSITIVE).await;
    let manual = live.state.clone().with_approval_mode(ApprovalMode::Manual);
    let expected = ["processing", "startStream", "stopStream"];
    let started = live.fake.until(START, 1);
    let (during, done) = work(&live, &manual, &asked("when?"), started).await;
    assert_eq!(done, Err(Fault::Forbidden));
    let calls = tells(&live, during, &expected).await;
    assert_eq!(holding(&calls, SENSITIVE), 0);

    fs::write(live.dir.path().join("fail"), "").expect("make the AI fail");
    let m = asked_as("1700000000.000300");
    let started = live.fake.until(START, 1);
    let (during, done) = work(&live, &live.state, &m, started).await;
    assert!(done.is_err());
    let rows = rows(&tells(&live, during, &expected).await);
    assert!(rows.iter().any(|(_, status)| status == "error"));
    assert!(!rows.iter().any(|(_, status)| status == "in_progress"));
    live.db.drop().await;
}

#[tokio::test]
async fn an_answer_looks_up_its_own_context_and_nothing_else() {
    let mut live = curious(ANSWER).await;
    live.c.config.blocked_users = vec!["U0BLOCKED0".to_owned()];
    live.look_up(&[LOOKUP, "/run ls", "/memory", LOOKUP]);
    let pool = &live.db.pool;
    let down = alert(Incoming {
        id: "1699999999.000100".to_owned(),
        ..asked("checkout is down")
    });
    hear(pool, &live.c, &down).await;
    let blocked = Incoming {
        sender: "U0BLOCKED0".to_owned(),
        ..asked_as("1699999999.000200")
    };
    hear(pool, &live.c, &blocked).await;
    let elsewhere = within("1699999000.000100", asked_as("1699999999.000300"));
    hear(pool, &live.c, &elsewhere).await;

    let replied = async |count: usize| {
        let replied = async {
            while live.replies().len() < count {
                sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(Duration::from_secs(10), replied)
            .await
            .unwrap_or_else(|_| panic!("not {count} replies"));
    };
    let m = asked("is checkout still down?");
    let meanwhile = async {
        replied(4).await;
        // The news makes it start over, but gives it no more lookups.
        hear(pool, &live.c, &edit(&down, "checkout is resolved")).await;
        replied(8).await;
    };
    let (during, done) = work(&live, &live.state, &m, meanwhile).await;
    assert_eq!(done, Ok(()));

    let replies = live.replies();
    let refused = |code: &str| Err(code.to_owned());
    for at in [1, 2, 5, 6] {
        assert_eq!(replies[at], refused("forbidden"));
    }
    for at in [4, 7] {
        assert_eq!(replies[at], refused("limited"));
    }
    for at in [0, 3] {
        let text = replies[at].as_ref().expect("the context");
        let (warning, data) = text.split_once('\n').expect("two lines");
        assert_eq!(warning, UNTRUSTED);
        let data: Value = serde_json::from_str(data).expect("JSON");
        assert_eq!(texts(&data["history"]), ["checkout is down"]);
        let known = ["history", "updates", "message"];
        let fields = data.as_object().expect("an object");
        assert!(fields.keys().all(|key| known.contains(&key.as_str())));
    }
    assert_eq!(live.modes(), ["scoped", "scoped"]);
    let asked = live.asked();
    assert_eq!(texts(&asked[1]["history"]), ["checkout is resolved"]);

    // Shown are the lookups there were, not those that were refused, and
    // nothing of what they were about.
    let expected = ["processing", "startStream", "stop with answer"];
    let calls = tells(&live, during, &expected).await;
    let rows = rows(&calls);
    let lookups = rows.iter().filter(|(id, _)| id.starts_with("lookup-"));
    assert_eq!(lookups.count(), 2);
    assert!(rows.iter().all(|(_, status)| status == "complete"));
    for text in ["checkout", LOOKUP, "/run"] {
        assert_eq!(holding(&calls, text), 0, "{text}");
    }
    live.db.drop().await;
}

#[tokio::test]
async fn what_a_lookup_returned_is_no_news_any_more() {
    let db = Database::create().await;
    let state = AppState::new(db.pool.clone());
    let rules = json!({
        "receive_only": false, "retention": 600, "live_updates": true, "typing": false,
    });
    let c = slack(&db, &state, rules).await;
    let pool = &db.pool;
    let m = message("2", "U1", "what is wrong?");
    let turn = started(&state, &c, &m, Some("2")).await;
    let source = Source {
        pool,
        c: &c,
        m: &m,
        rules: policy::rules(&c, &m),
        thread: Some("2"),
        opens: None,
        turn: &turn,
    };
    let typing = Typing::start(pool, &c, &m, source.rules, source.thread);
    let mut lookups = Lookups::new(&source);
    let ask = || {
        let (reply, answer) = tokio::sync::oneshot::channel();
        let action = LOOKUP.to_owned();
        (Request { action, reply }, answer)
    };
    let mut known = source.read().await.expect("context");
    let aside = |id: &str, text: &str| Incoming {
        mentioned: false,
        ..message(id, "U2", text)
    };
    hear(pool, &c, &aside("3", "after")).await;
    assert!(known.outdated(&source.read().await.expect("context")));

    // One that nobody waits for any more does not count.
    let (gone, reply) = ask();
    drop(reply);
    let served = lookups.serve(&source, &typing, &mut known, gone).await;
    assert_eq!(served, Ok(()));
    assert!(known.outdated(&source.read().await.expect("context")));
    for _ in 0..2 {
        let (request, reply) = ask();
        let served = lookups.serve(&source, &typing, &mut known, request).await;
        assert_eq!(served, Ok(()));
        let text = reply.await.expect("a reply").expect("the context");
        assert!(text.contains("after"));
        assert!(!known.outdated(&source.read().await.expect("context")));
    }

    // Past the limit nothing is read, so what is new stays news.
    hear(pool, &c, &aside("4", "later")).await;
    let (request, reply) = ask();
    let served = lookups.serve(&source, &typing, &mut known, request).await;
    assert_eq!(served, Ok(()));
    assert_eq!(reply.await.expect("a reply"), Err(Fault::Limited));
    assert!(known.outdated(&source.read().await.expect("context")));

    // A changed connection ends the turn and tells the AI nothing.
    sqlx::query(
        "UPDATE croffle.channel_connections SET revision = revision + 1, \
         config = jsonb_set(config, '{enabled}', 'false')",
    )
    .execute(pool)
    .await
    .expect("change the connection");
    let (request, reply) = ask();
    let served = Lookups::new(&source)
        .serve(&source, &typing, &mut known, request)
        .await;
    assert_eq!(served, Err(Fault::Conflict));
    assert!(!matches!(reply.await, Ok(Ok(_))));
    db.drop().await;
}

#[tokio::test]
async fn only_a_person_in_a_thread_gets_a_plan_and_only_live_updates_a_lookup() {
    let mut live = curious(ANSWER).await;
    live.c.config.rules.read_bots = true;
    live.c.config.rules.answer_bots = true;
    let base = live.c.config.rules.clone();
    let mut broadcast = base.clone();
    broadcast.broadcast = true;
    let mut same = base.clone();
    same.reply = "same".to_owned();
    let mut quiet = base.clone();
    quiet.typing = false;
    let mut bare = base.clone();
    bare.context = 0;
    let mut settled = base.clone();
    settled.live_updates = false;
    let session: &[&str] = &["processing", "postMessage", "active"];
    // The rules, the message, the call that lets the AI go on, the story, and
    // whether there is a lookup.
    let cases = [
        (
            broadcast,
            asked_as("1700000001.000100"),
            Some(SESSION),
            session,
            true,
        ),
        (
            base.clone(),
            Incoming {
                team: None,
                ..asked_as("1700000002.000100")
            },
            Some(SESSION),
            session,
            true,
        ),
        (
            base,
            Incoming {
                sender: "U0OTHERBOT".to_owned(),
                bot: true,
                ..asked_as("1700000003.000100")
            },
            Some(STATUS),
            &["status on", "postMessage"][..],
            true,
        ),
        (
            same,
            asked_as("1700000004.000100"),
            Some(POST),
            &["postMessage", "update"][..],
            true,
        ),
        (
            quiet,
            asked_as("1700000005.000100"),
            None,
            &["postMessage"][..],
            true,
        ),
        (
            bare,
            asked_as("1700000006.000100"),
            Some(SESSION),
            session,
            false,
        ),
        (
            settled,
            asked_as("1700000007.000100"),
            Some(SESSION),
            session,
            false,
        ),
    ];
    for (at, (rules, m, first, expected, scoped)) in cases.into_iter().enumerate() {
        live.c.config.rules = rules;
        let before = live.replies().len();
        let (during, done) = match first {
            Some(first) => live.think(&live.state, &m, first, 1).await,
            None => (Vec::new(), live.process(&live.state, &m).await),
        };
        assert_eq!(done, Ok(()), "case {at}");
        let calls = tells(&live, during, expected).await;
        assert_eq!(holding(&calls, ANSWER), 1, "case {at}");
        let mode = if scoped { "scoped" } else { "isolated" };
        assert_eq!(live.modes().last().expect("a run"), mode, "case {at}");
        let replies = live.replies();
        assert_eq!(replies.len(), before + 1, "case {at}");
        assert_eq!(replies[before].is_ok(), scoped, "case {at}");
        if at == 0 {
            let (_, post) = calls.iter().find(|(name, _)| name == POST).expect("a post");
            assert_eq!(post["reply_broadcast"], true);
        }
    }
    live.db.drop().await;

    // Discord has neither.
    let mut live = Live::with(ANSWER, "discord", typing_rules("same")).await;
    live.follow_updates();
    live.look_up(&[LOOKUP]);
    let m = Incoming {
        room: GUILD_ROOM.to_owned(),
        ..message("201", GUILD_USER, "what shipped?")
    };
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    assert_eq!(live.modes(), ["isolated"]);
    assert!(live.replies()[0].is_err());
    live.db.drop().await;
}

#[tokio::test]
async fn name_only_and_identical_saves_keep_slack_stop_working() {
    for rename in [false, true] {
        let live = Live::with(ANSWER, "slack", typing_rules("thread")).await;
        let _hold = live.hold();
        let m = asked("what shipped?");
        let pressed = async {
            live.fake.until(SESSION, 1).await;
            let mut config = live.c.config.clone();
            if rename {
                config.name = "Renamed".to_owned();
            }
            let saved = registry::save(
                &live.db.pool,
                live.c.sponsor,
                Some(&live.c.id),
                Some(live.c.revision),
                config,
                None,
            )
            .await
            .expect("save connection");
            stop::received(
                &live.state.channels,
                &saved,
                LIVE_ROOM,
                MESSAGE,
                USER,
                "1700000001.000000",
            );
        };
        let ((), done) = tokio::join!(pressed, live.process(&live.state, &m));
        assert_eq!(done, Ok(()));
        assert_eq!(holding(&live.calls(), ANSWER), 0);
        let last = shown(&live.db).await.pop().expect("stop event");
        assert_eq!(
            last.1,
            format!("slack {MESSAGE} stopped {}\n", owner(&live).await),
        );
        live.db.drop().await;
    }
}

#[tokio::test]
async fn only_who_asked_can_stop_an_answer_and_only_the_running_one() {
    let rules = json!({
        "receive_only": false, "reply": "thread", "processing": "eyes",
        "completed": "white_check_mark", "failed": "x",
    });
    let live = Live::with(ANSWER, "slack", rules).await;
    let bot = owner(&live).await;
    let press = |thread: &str, user: &str, at: &str| {
        stop::received(&live.state.channels, &live.c, LIVE_ROOM, thread, user, at);
    };
    let hold = live.hold();

    let m = asked("what shipped?");
    let pressed = async {
        live.fake.until(SESSION, 1).await;
        press(MESSAGE, "U0STRANGER", "1700000001.000000");
        press("1700000000.000900", USER, "1700000001.000000");
        // From before the question.
        press(MESSAGE, USER, "1700000000.000050");
        sleep(Duration::from_millis(100)).await;
        let calls = live.calls();
        assert_eq!(story(&calls), ["processing"]);
        press(MESSAGE, USER, "1700000001.000000");
        calls
    };
    let (during, done) = tokio::join!(pressed, live.process(&live.state, &m));
    assert_eq!(done, Ok(()));
    let mut calls = tells(&live, during, &["processing", "active"]).await;
    // Neither done nor failed.
    calls.retain(|(method, _)| method.starts_with("reactions."));
    assert_eq!(
        steps(&calls),
        ["reactions.add eyes", "reactions.remove eyes"]
    );
    let last = shown(&live.db).await.pop().expect("an event");
    assert_eq!(last.1, format!("slack {MESSAGE} stopped {bot}\n"));
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    assert!(live.calls().is_empty());

    // With a plan open.
    let root = "1700000002.000100";
    let pressed = async {
        live.fake.until(START, 1).await;
        let calls = live.calls();
        press(root, USER, "1700000003.000000");
        calls
    };
    let m = asked_as(root);
    let (during, done) = tokio::join!(pressed, live.process(&live.state, &m));
    assert_eq!(done, Ok(()));
    let expected = ["processing", "startStream", "stopStream", "active"];
    let calls = tells(&live, during, &expected).await;
    assert_eq!(holding(&calls, ANSWER), 0);
    let rows = rows(&calls);
    assert!(rows.iter().any(|(_, status)| status == "error"));
    assert!(!rows.iter().any(|(_, status)| status == "in_progress"));

    // Slack may deliver a stop again, during the next answer in the thread.
    let next = within(root, asked_as("1700000002.900000"));
    let repeated = async {
        live.fake.until(SESSION, 1).await;
        press(root, USER, "1700000003.000000");
        sleep(Duration::from_millis(100)).await;
        fs::remove_file(&hold).expect("let it answer");
        live.calls()
    };
    let (during, done) = tokio::join!(repeated, live.process(&live.state, &next));
    assert_eq!(done, Ok(()));
    let calls = tells(&live, during, &["processing", "postMessage", "active"]).await;
    assert_eq!(holding(&calls, ANSWER), 1);
    live.db.drop().await;
}
