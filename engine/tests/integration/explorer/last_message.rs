//! `last_message` of `GET /api/chat/tree`: the newest message of the user or
//! a bot in each chat, however long ago, whatever else was logged since. A
//! reply stored in parts reads from its start, a blank one shows nothing,
//! and what was typed for a node never shows.

use super::*;

impl Env {
    /// Stores an event of `bot` in `session` as the device.
    async fn put(&self, session: i64, bot: i64, kind: &str, text: &str) -> v1::Event {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id: bot,
            session_id: session,
            text: text.to_owned(),
            ..v1::Event::default()
        };
        self.events
            .append(self.device, event)
            .await
            .expect("store an event")
    }

    /// The `last_message` of chat `id`; `Null` when absent.
    async fn last(&self, id: i64) -> Value {
        self.chats().await[&id]["last_message"].clone()
    }
}

/// The newest message stays, with its own fields, behind any number of
/// events that are no message or belong to another chat.
#[tokio::test(flavor = "multi_thread")]
async fn the_latest_message_outlasts_the_replayed_events() {
    let env = Env::start().await;
    let quiet = env.direct(env.bot, "Quiet").await;
    let empty = env.direct(env.bot, "Empty").await;
    let busy = env.direct(env.bot, "Busy").await;

    let turn = env.say(quiet, "hello").await;
    let expected = message_row(of_kind(&turn, "assistant")[0], "Hello from alpha");
    assert_eq!(env.last(quiet).await, expected);
    for kind in [
        "ai_started",
        "ai_delta",
        "ai_tool",
        "result",
        "error",
        "ai_failed",
        "reminder",
        "channel",
    ] {
        env.put(quiet, env.bot, kind, "not a message").await;
        env.put(empty, env.bot, kind, "not a message").await;
    }
    for n in 0..100 {
        env.put(busy, env.bot, "user", &format!("message {n}"))
            .await;
    }
    let chats = env.chats().await;
    assert_eq!(chats[&quiet]["last_message"], expected);
    assert_eq!(chats[&empty].get("last_message"), None);
    assert_eq!(chats[&busy]["last_message"]["text"], "message 99");

    // The user's next message takes over before any reply.
    let asked = env.put(quiet, env.bot, "user", "still there?").await;
    assert_eq!(env.last(quiet).await, message_row(&asked, "still there?"));
    env.finish().await;
}

/// A reply in parts is one message: its final event with the start of its
/// first part, on one line and at most 120 characters, never the text of
/// another reply. A blank reply leaves the message before it.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_in_parts_reads_from_its_start() {
    let env = Env::start().await;
    let (bea, _) = env.bot("Bea").await;
    let room = env.group(env.bot, &[env.bot, bea], "Pair").await;

    env.put(room, env.bot, "user", "@all report").await;
    env.put(room, env.bot, "ai_started", "").await;
    env.put(room, bea, "ai_started", "").await;
    env.put(room, bea, "assistant_part", "Older reply, ").await;
    env.put(room, bea, "assistant", "its end").await;
    env.put(room, env.bot, "assistant_part", "\n  The start\nof ")
        .await;
    env.put(room, env.bot, "assistant_part", "a long rep").await;
    let end = env.put(room, env.bot, "assistant", "ly.").await;
    let reply = message_row(&end, "The start of");
    assert_eq!(env.last(room).await, reply);

    env.put(room, bea, "ai_started", "").await;
    env.put(room, bea, "assistant", "").await;
    env.put(room, bea, "ai_started", "").await;
    env.put(room, bea, "assistant", " \n\t").await;
    assert_eq!(env.last(room).await, reply);

    // Only the end of this one is blank.
    env.put(room, bea, "ai_started", "").await;
    env.put(room, bea, "assistant_part", "All said.").await;
    let end = env.put(room, bea, "assistant", "\n").await;
    assert_eq!(env.last(room).await, message_row(&end, "All said."));

    env.put(room, bea, "ai_started", "").await;
    let end = env
        .put(room, bea, "assistant", &"\u{1F600}가".repeat(200))
        .await;
    assert_eq!(
        env.last(room).await,
        message_row(&end, &"\u{1F600}가".repeat(60))
    );
    env.finish().await;
}

/// A typed node action shows its verb and node only, after the mentions of a
/// group, however long its path or mentions are; other text stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_action_shows_no_arguments() {
    let env = Env::start().await;
    let (ada, _) = env.bot("Ada Lovelace").await;
    let room = env.group(env.bot, &[env.bot, ada], "Pair").await;
    let long = format!("/write@2 {}\ncontents", "folder/".repeat(100));
    let many = format!("{}{RISKY}", "@croffle ".repeat(30));
    let cut = "@croffle ".repeat(14)[..120].trim_end().to_owned();
    for (session, text, shown) in [
        (env.session, RISKY, "/run"),
        (env.session, long.as_str(), "/write@2"),
        (env.session, "why /run ls?", "why /run ls?"),
        (room, "/read notes.txt", "/read"),
        (
            room,
            "@Ada Lovelace  /run@3 ls private",
            "@Ada Lovelace /run@3",
        ),
        (room, many.as_str(), cut.as_str()),
        (
            room,
            "@Ada Lovelace why /run ls?",
            "@Ada Lovelace why /run ls?",
        ),
    ] {
        let event = env.put(session, env.bot, "user", text).await;
        assert_eq!(
            env.last(session).await,
            message_row(&event, shown),
            "{text:?}"
        );
    }
    env.finish().await;
}
