//! `last_message` of `GET /api/chat/tree`: the newest message of the user or
//! a bot in each chat, however long ago, whatever else was logged since. A
//! reply stored in parts is one, read from the last message the app shows of
//! it; a blank one shows nothing, and what was typed for a node never shows.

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

/// Only the last message with words of a reply that the app shows as several
/// is previewed, with the reply's own cursor and time.
#[tokio::test(flavor = "multi_thread")]
async fn a_split_reply_shows_its_last_message() {
    /// What the reply holds, its events as kind and text, and the preview.
    type Case<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str);
    let env = Env::start().await;
    let long = "가\u{1F600} ".repeat(1500);
    let units = long.encode_utf16().count();
    let (whole, half) = (units.to_string(), (units / 2).to_string());
    let steered = format!("1:{}", units + 3);
    let after = (units + 3).to_string();
    let cases: &[Case<'_>] = &[
        (
            "a tool call between two messages",
            &[
                ("ai_boundary", "13"),
                ("ai_tool", "/nodes list"),
                ("result", "ok"),
                ("assistant", "Let me check.\n\nAll **good**.\n\nBye."),
            ],
            "All **good**. Bye.",
        ),
        (
            "tool calls after the last words",
            &[
                ("ai_boundary", "5"),
                ("ai_tool", "/nodes list"),
                ("ai_boundary", "11"),
                ("ai_tool", "/nodes list"),
                ("ai_boundary", "13"),
                ("approval_requested", "/run ls"),
                ("assistant", "FirstSecond\n\n"),
            ],
            "Second",
        ),
        (
            "a tool call after the only words",
            &[
                ("ai_boundary", "5"),
                ("ai_tool", "/nodes list"),
                ("assistant", "First"),
            ],
            "First",
        ),
        (
            "a steering message",
            &[
                ("ai_steered", "1:6"),
                ("ai_boundary", "9"),
                ("assistant", "Today.Tomorrow."),
            ],
            "Tomorrow.",
        ),
        (
            "characters of two units before the split, in several parts",
            &[
                ("ai_boundary", &half),
                ("ai_tool", "/nodes list"),
                ("ai_boundary", &after),
                ("ai_tool", "/nodes list"),
                ("assistant_part", &long),
                ("assistant_part", "\u{1F600}!끝"),
                ("assistant", "입니다"),
            ],
            "끝입니다",
        ),
        (
            "a blank message at the end of several parts",
            &[
                ("ai_boundary", &whole),
                ("ai_tool", "/nodes list"),
                ("ai_steered", &steered),
                ("assistant_part", &long),
                ("assistant_part", "\u{1F600}!"),
                ("assistant", "\n"),
            ],
            "\u{1F600}!",
        ),
        (
            "a boundary that no step follows",
            &[
                ("ai_boundary", "5"),
                ("ai_boundary", "9"),
                ("assistant", "First and last"),
            ],
            "First and last",
        ),
        (
            "members brought in, which the app does not show",
            &[
                ("ai_boundary", "5"),
                ("ai_tool", "/room call 2 3"),
                ("assistant", "First and last"),
            ],
            "First and last",
        ),
        (
            "members refused, which the app shows",
            &[
                ("ai_boundary", "5"),
                ("ai_tool", "/room call"),
                ("assistant", "First and last"),
            ],
            "and last",
        ),
        (
            "one message",
            &[("assistant", "First\n\nlast")],
            "First last",
        ),
    ];
    for (case, events, shown) in cases {
        let chat = env.direct(env.bot, case).await;
        env.put(chat, env.bot, "user", "ask").await;
        // A split of the turn before is none of this one.
        env.put(chat, env.bot, "ai_started", "").await;
        env.put(chat, env.bot, "ai_boundary", "2").await;
        env.put(chat, env.bot, "ai_tool", "/nodes list").await;
        env.put(chat, env.bot, "assistant", "Before").await;
        env.put(chat, env.bot, "ai_started", "").await;
        let mut end = v1::Event::default();
        for (kind, text) in *events {
            end = env.put(chat, env.bot, kind, text).await;
        }
        assert_eq!(env.last(chat).await, message_row(&end, shown), "{case}");
    }
    env.finish().await;
}

/// Members of a group answer at the same time: each reply splits only at its
/// own bot's steps.
#[tokio::test(flavor = "multi_thread")]
async fn parallel_replies_split_at_their_own_steps() {
    let env = Env::start().await;
    let (bea, _) = env.bot("Bea").await;
    let room = env.group(env.bot, &[env.bot, bea], "Pair").await;
    env.put(room, env.bot, "user", "@all report").await;
    env.put(room, env.bot, "ai_started", "").await;
    env.put(room, bea, "ai_started", "").await;
    env.put(room, env.bot, "ai_boundary", "6").await;
    env.put(room, bea, "ai_boundary", "4").await;
    env.put(room, env.bot, "ai_tool", "/nodes list").await;
    let end = env.put(room, bea, "assistant", "One message").await;
    assert_eq!(env.last(room).await, message_row(&end, "One message"));
    let end = env.put(room, env.bot, "assistant", "Hold. Done.").await;
    assert_eq!(env.last(room).await, message_row(&end, "Done."));
    env.finish().await;
}

/// A reply of images alone leaves them as the latest message, also after a
/// step.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_of_only_images_shows_them() {
    let env = Env::start().await;
    env.put(env.session, env.bot, "ai_started", "").await;
    env.put(env.session, env.bot, "ai_tool", "/images show")
        .await;
    let gallery = v1::Event {
        kind: "assistant_images".to_owned(),
        bot_id: env.bot,
        session_id: env.session,
        text: "A cat".to_owned(),
        image_count: 2,
        ..v1::Event::default()
    };
    let shown = env
        .events
        .append(env.device, gallery)
        .await
        .expect("store a gallery");
    env.put(env.session, env.bot, "assistant", "").await;
    let mut expected = message_row(&shown, "A cat");
    expected["kind"] = "assistant".into();
    expected["image_count"] = 2.into();
    assert_eq!(env.last(env.session).await, expected);
    env.finish().await;
}

/// A typed node action shows its verb and node only, after the mentions of a
/// group, however long its path or mentions are. Direct-chat references to
/// other bots and other prose stay intact.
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
        (
            env.session,
            "@Ada Lovelace /run ls",
            "@Ada Lovelace /run ls",
        ),
        (
            env.session,
            "@croffle /run echo @Ada Lovelace @Unknown",
            "@croffle /run",
        ),
        (env.session, "@croffle, /run ls", "@croffle, /run ls"),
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
