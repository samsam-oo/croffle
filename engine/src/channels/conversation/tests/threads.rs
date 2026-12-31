//! The Discord thread a message is answered in: opened only once something is
//! posted there, and never replaced by the room it hangs from.

use super::*;

const ROOM_POST: &str = "channels/100/messages";
const ANSWER: &str = "Release 7 shipped.";

/// A message to the bot in the room.
fn hail(id: &str, text: &str) -> Incoming {
    Incoming {
        room: GUILD_ROOM.to_owned(),
        ..message(id, GUILD_USER, text)
    }
}

/// The call that starts the thread of message `id`.
fn opening(id: &str) -> String {
    format!("{ROOM_POST}/{id}/threads")
}

/// The calls since the last look, renewals of typing aside.
fn acts(live: &Live) -> Vec<(String, Value)> {
    let mut calls = live.calls();
    calls.retain(|(method, _)| !method.ends_with("/typing"));
    calls
}

#[tokio::test]
async fn a_thread_comes_with_the_answer() {
    let live = Live::with(ANSWER, "discord", typing_rules("thread")).await;
    let m = hail("204", "what shipped?");
    // Until then typing shows in the room.
    let typed = "channels/100/typing";
    let (during, done) = live.think(&live.state, &m, typed, 2).await;
    assert_eq!(done, Ok(()));
    assert_eq!(names(&during), [typed; 2]);
    let rest = acts(&live);
    assert_eq!(
        names(&rest),
        [opening("204").as_str(), "channels/204/messages"]
    );
    // Named after the message, not the answer.
    assert_eq!(rest[0].1["name"], "what shipped?");
    assert_eq!(rest[1].1["content"], ANSWER);
    // The message is in the room, so nothing in the thread can quote it.
    assert!(rest[1].1.get("message_reference").is_none());

    // Accepted once, started once.
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    assert!(acts(&live).is_empty());

    // What follows in the thread stays there and starts no other.
    let next = within("204", hail("205", "and before?"));
    assert_eq!(live.process(&live.state, &next).await, Ok(()));
    let after = acts(&live);
    assert_eq!(names(&after), ["channels/204/messages"]);
    assert_eq!(after[0].1["message_reference"]["message_id"], "205");
    let asked = live.asked();
    assert_eq!(texts(&asked[1]["history"]), ["what shipped?", ANSWER]);
    live.db.drop().await;
}

#[tokio::test]
async fn a_thread_needs_no_typing_and_never_names_a_secret() {
    let mut live = Live::with(ANSWER, "discord", typing_rules("thread")).await;
    live.c.config.rules.typing = false;
    let m = hail("206", &shaped());
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    let calls = live.calls();
    assert_eq!(
        names(&calls),
        [opening("206").as_str(), "channels/206/messages"]
    );
    let name = calls[0].1["name"].as_str().expect("a name");
    assert!(!name.trim().is_empty() && !name.contains("Ab1"));
    live.db.drop().await;
}

#[tokio::test]
async fn only_an_answer_in_a_new_thread_starts_one() {
    let mut live = Live::with(ANSWER, "discord", typing_rules("thread")).await;
    live.c.config.rules.dm = true;
    let aside = Incoming {
        mentioned: false,
        ..hail("210", "just talking")
    };
    let stranger = Incoming {
        sender: "8".to_owned(),
        ..hail("211", "let me in")
    };
    let elsewhere = Incoming {
        room: "101".to_owned(),
        ..hail("212", "over here")
    };
    let direct = Incoming {
        room: GUILD_DIRECT.to_owned(),
        dm: true,
        ..hail("213", "what shipped?")
    };
    let direct_post = format!("channels/{GUILD_DIRECT}/messages");
    let cases = [
        ("thread", aside, None),
        ("thread", stranger, None),
        ("thread", elsewhere, None),
        ("thread", direct, Some(direct_post.as_str())),
        (
            "thread",
            within(GUILD_THREAD, hail("214", "and here?")),
            Some("channels/300/messages"),
        ),
        ("same", hail("215", "right here?"), Some(ROOM_POST)),
        ("channel", hail("216", "in the room?"), Some(ROOM_POST)),
    ];
    for (reply, m, posted) in cases {
        live.c.config.rules.reply = reply.to_owned();
        let id = m.id.as_str();
        assert_eq!(live.process(&live.state, &m).await, Ok(()), "{id}");
        let expected: Vec<&str> = posted.into_iter().collect();
        assert_eq!(names(&acts(&live)), expected, "{id}");
    }

    // Recorded, but nobody is answered.
    live.c.config.rules.reply = "thread".to_owned();
    live.c.config.rules.receive_only = true;
    let recorded = live.process(&live.state, &hail("217", "noted?")).await;
    assert_eq!(recorded, Ok(()));
    live.c.config.rules.receive_only = false;
    // Turned off since the message came.
    sqlx::query(
        "UPDATE croffle.channel_connections \
         SET revision = revision + 1, config = jsonb_set(config, '{enabled}', 'false')",
    )
    .execute(&live.db.pool)
    .await
    .expect("turn it off");
    let late = live.process(&live.state, &hail("218", "too late?")).await;
    assert_eq!(late, Err(Fault::Conflict));
    assert!(live.calls().is_empty());
    live.db.drop().await;
}

#[tokio::test]
async fn without_its_thread_an_answer_is_not_posted_at_all() {
    let rules = json!({
        "receive_only": false, "reply": "thread", "processing": "👀", "failed": "❌",
    });
    let live = Live::with(ANSWER, "discord", rules).await;
    let bot = bot_name(&live.db.pool, live.c.config.owner)
        .await
        .expect("bot");
    for (id, status, fault) in [
        ("220", StatusCode::FORBIDDEN, Fault::Unauthorized),
        ("221", StatusCode::INTERNAL_SERVER_ERROR, Fault::Unavailable),
    ] {
        live.fake.deny(&opening(id), status);
        let m = hail(id, "what shipped?");
        assert_eq!(live.process(&live.state, &m).await, Err(fault), "{id}");
        let calls = acts(&live);
        // No word in the room, only the marks on the message.
        let mark = |emoji: &str| format!("{ROOM_POST}/{id}/reactions/{emoji}/@me");
        let (busy, failed) = (mark("%F0%9F%91%80"), mark("%E2%9D%8C"));
        assert_eq!(
            names(&calls),
            [
                busy.as_str(),
                opening(id).as_str(),
                busy.as_str(),
                failed.as_str()
            ]
        );
        let last = shown(&live.db).await.pop().expect("an event");
        assert_eq!(
            last.1,
            format!("discord {id} failed {bot}\n{}", fault.code())
        );
        // Not tried again for the same message.
        assert_eq!(live.process(&live.state, &m).await, Ok(()), "{id}");
        assert!(acts(&live).is_empty(), "{id}");
    }
    live.db.drop().await;
}

#[tokio::test]
async fn a_thread_that_is_there_after_all_is_used() {
    let live = Live::with(ANSWER, "discord", typing_rules("thread")).await;
    // Started, though Discord's reply says otherwise.
    live.fake
        .threads
        .lock()
        .expect("threads")
        .insert("230".to_owned());
    live.fake
        .deny(&opening("230"), StatusCode::INTERNAL_SERVER_ERROR);
    let done = live
        .process(&live.state, &hail("230", "what shipped?"))
        .await;
    assert_eq!(done, Ok(()));
    let calls = acts(&live);
    assert_eq!(
        names(&calls),
        [opening("230").as_str(), "channels/230/messages"]
    );
    live.db.drop().await;
}

#[tokio::test]
async fn a_failed_answer_never_falls_back_to_the_room() {
    let live = Live::with(ANSWER, "discord", typing_rules("thread")).await;
    live.fake
        .deny("channels/240/messages", StatusCode::FORBIDDEN);
    let done = live
        .process(&live.state, &hail("240", "what shipped?"))
        .await;
    assert_eq!(done, Err(Fault::Unauthorized));
    let calls = acts(&live);
    assert_eq!(
        names(&calls),
        [opening("240").as_str(), "channels/240/messages"]
    );

    // Without an answer there is no thread.
    fs::write(live.dir.path().join("fail"), "").expect("make the AI fail");
    let done = live
        .process(&live.state, &hail("241", "what shipped?"))
        .await;
    assert!(done.is_err());
    assert!(acts(&live).is_empty());
    live.db.drop().await;
}
