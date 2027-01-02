//! What another bot, a webhook of the platform, and an incoming webhook get:
//! the same as a person, but only so many turns per hour.

use super::*;
use crate::chat::channel::MAX_AUTOMATIC;
use crate::chat::channel::Turn as Leased;

const CHANNELS: &str = r#"/manage {"op":"channels"}"#;

/// A Slack connection with app tools that answers bots and webhooks and
/// shares the notes with everyone it answers.
async fn open() -> Live {
    let mut live = Live::with(
        "Done.",
        "slack",
        json!({
            "receive_only": false, "reply": "thread", "typing": false, "app_tools": true,
            "read_bots": true, "read_webhooks": true, "answer_bots": true,
            "memory": true, "user_profile": true, "memory_scope": "all", "memory_in_rooms": true,
        }),
    )
    .await;
    live.c.config.all_users = true;
    sqlx::query(
        "UPDATE croffle.documents SET content = CASE WHEN bot_id IS NULL THEN 'profile-note' \
             ELSE lower(title) || '-note' END",
    )
    .execute(&live.db.pool)
    .await
    .expect("write the notes");
    live
}

fn by_bot(id: &str) -> Incoming {
    Incoming {
        sender: "U0OTHERBOT".to_owned(),
        bot: true,
        ..asked_as(id)
    }
}

fn by_webhook(id: &str) -> Incoming {
    Incoming {
        mentioned: true,
        ..alert(asked_as(id))
    }
}

/// An incoming webhook of the bot that answers `live`.
async fn incoming(live: &Live) -> Connection {
    let config = json!({
        "name": "Builds", "provider": "incoming", "owner": live.c.config.owner, "enabled": true,
        "instructions": "Report every failed build.",
    });
    let secrets = Secrets {
        token: "fake-signing-key".to_owned(),
        app_token: String::new(),
    };
    let config = serde_json::from_value(config).expect("config");
    registry::insert(&live.db.pool, live.c.sponsor, config, secrets, "")
        .await
        .expect("add a webhook")
}

/// Processes the event `m` of the webhook `hook`, whose AI can reach Slack.
async fn deliver(live: &Live, hook: &Connection, m: &Incoming) -> Result<(), Fault> {
    let done = process(&live.state, hook, m);
    slack_adapter::TEST_API.scope(live.api.clone(), done).await
}

/// The place in a chain of each turn, `None` for one that has none.
async fn places(live: &Live) -> Vec<Option<(bool, i16)>> {
    let rows: Vec<(Option<bool>, Option<i16>)> = sqlx::query_as(
        "SELECT c.root = e.cursor, c.depth FROM croffle.events e \
         LEFT JOIN croffle.turn_chains c ON c.turn = e.cursor AND c.person IS NOT TRUE \
         WHERE e.kind = 'ai_started' ORDER BY e.cursor",
    )
    .fetch_all(&live.db.pool)
    .await
    .expect("turns");
    rows.into_iter()
        .map(|(root, depth)| root.zip(depth))
        .collect()
}

async fn last_shown(live: &Live) -> String {
    shown(&live.db).await.pop().expect("an event").1
}

/// Runs `count` turns for bots of the connection `c` to their end.
async fn spend(live: &Live, c: &Connection, session: i64, count: i64) {
    for _ in 0..count {
        let turn = Leased::start(&live.state, c.sponsor, c.config.owner, session, Some(&c.id))
            .await
            .expect("a turn below the limit");
        turn.finish(Ok(())).await.expect("end it");
    }
}

#[tokio::test]
async fn a_bot_and_a_webhook_can_do_what_a_person_can() {
    let mut live = open().await;
    live.look_up(&[NODES, DOC_CONTEXT, CHANNELS]);
    let sent = [
        asked_as("1700000000.000501"),
        by_bot("1700000000.000502"),
        by_webhook("1700000000.000503"),
    ];
    for m in &sent {
        assert_eq!(live.process(&live.state, m).await, Ok(()), "{}", m.id);
    }
    assert_eq!(live.modes(), ["scoped"; 3]);
    let replies = live.replies();
    let calls: Vec<_> = replies.chunks(3).collect();
    let [person, others @ ..] = calls.as_slice() else {
        panic!("three calls each: {replies:?}");
    };
    assert!(person.iter().all(Result::is_ok), "{person:?}");
    assert!(others.iter().all(|other| other == person), "{others:?}");
    for data in live.asked() {
        assert_eq!(data["memory"], "memory-note");
        assert_eq!(data["user_profile"], "profile-note");
        assert_eq!(data["connection_id"], live.c.id);
    }
    // Only what no person asked for is the start of a chain.
    let root = Some((true, 1));
    assert_eq!(places(&live).await, [None, root, root]);

    // The user's switches hold for them as for a person.
    live.c.config.rules.memory_scope = "selected".to_owned();
    live.process(&live.state, &by_bot("1700000000.000504"))
        .await
        .expect("answer");
    let withheld = live.replies().split_off(9);
    let known = withheld[1].as_ref().expect("its own identity");
    assert!(known.contains("soul-note"), "{known}");
    assert!(!known.contains("memory-note") && !known.contains("profile-note"));
    assert!(
        live.asked()
            .pop()
            .expect("a prompt")
            .get("memory")
            .is_none()
    );
    live.c.config.rules.app_tools = false;
    for m in [
        asked_as("1700000000.000505"),
        by_bot("1700000000.000506"),
        by_webhook("1700000000.000507"),
    ] {
        assert_eq!(live.process(&live.state, &m).await, Ok(()));
    }
    assert_eq!(live.modes()[4..], ["isolated"; 3]);
    live.db.drop().await;
}

/// The turn a person asked for keeps where it came from, yet starts as much as
/// one in the app; only what no person asked for is bounded.
#[tokio::test]
async fn only_turns_no_person_asked_for_have_the_limits_of_a_chain() {
    use crate::chat::chain;

    let live = open().await;
    for m in [
        asked_as("1700000000.000601"),
        by_bot("1700000000.000602"),
        by_webhook("1700000000.000603"),
    ] {
        assert_eq!(live.process(&live.state, &m).await, Ok(()), "{}", m.id);
    }
    let turns: Vec<(i64, bool)> = sqlx::query_as(
        "SELECT turn, person IS TRUE FROM croffle.turn_chains \
         WHERE origin IS NOT NULL ORDER BY turn",
    )
    .fetch_all(&live.db.pool)
    .await
    .expect("turns with an origin");
    assert_eq!(
        turns.iter().map(|turn| turn.1).collect::<Vec<_>>(),
        [true, false, false]
    );
    for (turn, person) in turns {
        let expected = if person { Ok(()) } else { Err(Fault::Limited) };
        let mut tx = live.db.pool.begin().await.expect("transaction");
        assert_eq!(chain::check(&mut tx, turn, 25).await, expected);
        let own = chain::own_schedules(&mut tx, turn, live.c.config.owner, 0).await;
        assert_eq!(own, expected);
        for _ in 0..24 {
            assert_eq!(chain::extend(&mut tx, turn, 1).await, Ok(()));
        }
        assert_eq!(chain::extend(&mut tx, turn, 1).await, expected);
    }
    live.db.drop().await;
}

/// An event has the tools of the app but no place: what it tells anyone goes
/// to a channel it names, and a picture without one is only mentioned.
#[tokio::test]
async fn a_webhook_event_is_dealt_with_by_the_tools_of_the_app() {
    let mut live = open().await;
    let grants = json!([{ "bot": live.c.config.owner, "send": true }]);
    configure(&mut live, |config| {
        config.grants = serde_json::from_value(grants).expect("grants");
    })
    .await;
    let hook = incoming(&live).await;
    let send =
        format!(r#"/slack {{"op":"send","channel":"{LIVE_ROOM}","text":"Build 7 failed."}}"#);
    let picture = format!(r#"/images {{"images":["data:image/png;base64,{DRAWN}"]}}"#);
    live.look_up(&[
        &send,
        DOC_CONTEXT,
        CHANNELS,
        &picture,
        r#"/slack {"op":"upload","files":[{"name":"log.txt","text":"lost"}]}"#,
        r#"/images {"op":"generate","prompt":"A dot"}"#,
    ]);
    draw(&live);
    let event = delivery("d-1", r#"{"build":7,"state":"failed"}"#);
    assert_eq!(deliver(&live, &hook, &event).await, Ok(()));

    assert_eq!(live.modes(), ["scoped"]);
    let replies = live.replies();
    assert!(replies[..3].iter().all(Result::is_ok), "{replies:?}");
    assert_eq!(replies[3], Err("forbidden".to_owned()));
    assert!(replies[4].is_err(), "{replies:?}");
    let why = replies[5].as_ref().expect("a reason");
    assert!(why.starts_with("error: forbidden. No picture"), "{why}");
    let calls = live.calls();
    let [(method, post)] = calls.as_slice() else {
        panic!("what it sent itself alone: {calls:?}");
    };
    assert_eq!(method, "chat.postMessage");
    assert_eq!(post["text"], "Build 7 failed.");
    assert!(live.fake.raw.lock().expect("raw").is_empty());
    let data = live.asked().remove(0);
    assert_eq!(data["event"], event.text);
    assert_eq!(data["memory"], "memory-note");
    let bot = bot_name(&live.db.pool, hook.config.owner)
        .await
        .expect("bot");
    assert_eq!(
        last_shown(&live).await,
        format!(
            "incoming d-1 out {bot}\nDone.\n\n(A picture was made, but it cannot be shown here.)"
        )
    );
    assert_eq!(places(&live).await, [Some((true, 1))]);
    live.db.drop().await;
}

#[tokio::test]
async fn a_connection_starts_only_so_many_turns_for_bots_in_an_hour() {
    let live = open().await;
    let bot = bot_name(&live.db.pool, live.c.config.owner)
        .await
        .expect("bot");
    let limited = |id: &str| format!("slack {id} failed {bot}\nlimited");
    let first = started(&live.state, &live.c, &by_bot("1700000000.000601"), None).await;
    let second = started(
        &live.state,
        &live.c,
        &Incoming {
            sender: "U0THIRDBOT".to_owned(),
            ..by_bot("1700000000.000602")
        },
        None,
    )
    .await;
    let (one, two) = (first.place.session_id, second.place.session_id);
    assert_ne!(one, two);
    spend(&live, &live.c, one, MAX_AUTOMATIC - 1).await;

    // Of two that start together only one is the last.
    let begin = |session| {
        let c = &live.c;
        Leased::start(&live.state, c.sponsor, c.config.owner, session, Some(&c.id))
    };
    let (a, b) = tokio::join!(begin(one), begin(two));
    let mut ended = 0;
    for turn in [a, b] {
        match turn {
            Ok(turn) => {
                turn.finish(Ok(())).await.expect("end it");
                ended += 1;
            }
            Err(fault) => assert_eq!(fault, Fault::Limited),
        }
    }
    assert_eq!(ended, 1);

    // It is recorded, runs nothing, and a new engine knows it as well.
    let restarted = AppState::with_ai(live.db.pool.clone(), live.state.ai.clone());
    let over = by_bot("1700000000.000603");
    assert_eq!(live.process(&restarted, &over).await, Err(Fault::Limited));
    assert_eq!(last_shown(&live).await, limited(&over.id));
    assert!(live.modes().is_empty() && live.calls().is_empty());
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.sessions WHERE ai_turn IS NOT NULL OR lease IS NOT NULL",
    )
    .fetch_one(&live.db.pool)
    .await
    .expect("open turns");
    assert_eq!(open, 0);

    // People and other connections go on.
    let person = asked_as("1700000000.000604");
    assert_eq!(live.process(&live.state, &person).await, Ok(()));
    let hook = incoming(&live).await;
    assert_eq!(deliver(&live, &hook, &delivery("d-1", "{}")).await, Ok(()));

    // So do bots, one for each turn that is an hour old.
    sqlx::query(
        "UPDATE croffle.channel_automatic_turns SET started_at = now() - interval '1 hour' \
         WHERE turn = (SELECT min(turn) FROM croffle.channel_automatic_turns \
             WHERE connection_id = $1)",
    )
    .bind(&live.c.id)
    .execute(&live.db.pool)
    .await
    .expect("let one hour pass");
    let next = by_bot("1700000000.000605");
    assert_eq!(live.process(&live.state, &next).await, Ok(()));
    let over = by_webhook("1700000000.000606");
    assert_eq!(live.process(&live.state, &over).await, Err(Fault::Limited));
    assert_eq!(last_shown(&live).await, limited(&over.id));
    live.db.drop().await;
}

/// A turn that something else started in the hidden chat, such as the end of
/// a background command, only holds the next answer up.
#[tokio::test]
async fn an_answer_waits_for_another_turn_of_its_chat() {
    let live = open().await;
    let hook = incoming(&live).await;
    assert_eq!(deliver(&live, &hook, &delivery("d-1", "{}")).await, Ok(()));
    let session = shown(&live.db).await[0].0;
    let (device, bot) = (hook.sponsor, hook.config.owner);
    let other = Leased::start(&live.state, device, bot, session, None)
        .await
        .expect("another turn");
    let event = delivery("d-2", r#"{"n":2}"#);
    let ending = async {
        sleep(Duration::from_millis(300)).await;
        assert_eq!(live.modes().len(), 1);
        other.finish(Ok(())).await.expect("end it");
    };
    let (done, ()) = tokio::join!(deliver(&live, &hook, &event), ending);
    assert_eq!(done, Ok(()));
    assert_eq!(live.modes().len(), 2);
    live.db.drop().await;
}
