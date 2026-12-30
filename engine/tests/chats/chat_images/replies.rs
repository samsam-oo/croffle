//! Messages that answer an earlier one of their chat: the log keeps which,
//! every bot that answers is told of it before the user's words, and the app
//! reads how the answered messages start.

use croffle_proto::MAX_CHAT_TEXT_BYTES;

use super::*;

const QUOTES: &str = "/api/chat/quotes";

fn answering(session: i64, text: &str, reply_to: i64) -> Payload {
    Payload::SendChat(v1::SendChat {
        session_id: session,
        text: text.to_owned(),
        reply_to,
        ..v1::SendChat::default()
    })
}

/// The quoted message of the block in `text`, and what follows the block.
fn quoted(text: &str) -> (Value, &str) {
    let (_, rest) = text.split_once("<croffle-reply>\n").expect("a block");
    let (block, after) = rest.split_once("</croffle-reply>\n\n").expect("its end");
    let line = block.lines().last().expect("a line");
    (serde_json::from_str(line).expect("JSON"), after)
}

impl Page {
    /// Sends `text` as an answer to the message at `reply_to` and reads its
    /// turn.
    async fn answer(&mut self, session: i64, text: &str, reply_to: i64) -> Vec<v1::Event> {
        self.put(answering(session, text, reply_to)).await;
        self.until(session, ends).await
    }
}

impl Env {
    async fn append(&self, event: v1::Event) -> i64 {
        let device: i64 = sqlx::query_scalar("SELECT min(id) FROM croffle.devices")
            .fetch_one(&self.pool)
            .await
            .expect("the device");
        Events::new(self.pool.clone())
            .append(device, event)
            .await
            .expect("append event")
            .cursor
    }

    /// Appends an event of the first bot in `session`; answers its cursor.
    async fn add(&self, session: i64, kind: &str, text: &str) -> i64 {
        self.append(v1::Event {
            kind: kind.to_owned(),
            bot_id: self.bot,
            session_id: session,
            text: text.to_owned(),
            ..v1::Event::default()
        })
        .await
    }

    /// The session of a new bot without an account.
    async fn other_chat(&self) -> i64 {
        self.post("/api/bots", &json!({"name": "Cy"})).await["session_id"]
            .as_i64()
            .expect("session ID")
    }
}

/// The bot reads the answered message as quoted data right before the words,
/// and every device sees which it is, live, replayed and in the history. A
/// cursor of anything but a message of this chat is refused whole.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_names_its_message_to_the_bot_and_every_device() {
    let env = Env::on("codex").await;
    let session = env.session;
    let mut page = env.page(&env.key).await;
    let first = page.turn(session, "first", &[]).await;
    let started = of_kind(&first, "ai_started")[0].cursor;
    let end = first.last().expect("end").cursor;

    let log = page.answer(session, "why?", started).await;
    let user = &log[0];
    assert_eq!((user.text.as_str(), user.reply_to), ("why?", started));
    assert!(log[1..].iter().all(|event| event.reply_to == 0), "{log:?}");
    let (_, text) = env.asked("codex", "alpha");
    let whole = json!({"id": end, "speaker": "croffle", "bot_id": env.bot, "text": reply(&first)});
    assert_eq!(quoted(&text), (whole, "why?"));

    let other = redeem(&env.auth, Kind::Device).await;
    let (_, replayed) = Page::open(&env, &other.key, user.cursor - 1).await;
    assert_eq!(replayed.first(), Some(user));
    let history = env
        .post(
            "/api/chat/history",
            &json!({"session_id": session, "after": user.cursor - 1}),
        )
        .await;
    assert_eq!(history["events"][0]["reply_to"], json!(started));
    assert_eq!(history["events"][1]["reply_to"], json!(0));

    page.answer(session, "and this", first[0].cursor).await;
    let (_, text) = env.asked("codex", "alpha");
    let own = json!({"id": first[0].cursor, "speaker": "user", "text": "first"});
    assert_eq!(quoted(&text), (own, "and this"));

    let elsewhere = env.other_chat().await;
    let foreign = env.add(elsewhere, "user", "elsewhere").await;
    let tool = env.add(session, "ai_tool", "/history read").await;
    let before = env.stored().await;
    let mut page = env.page(&env.key).await;
    for cursor in [foreign, tool, i64::MAX] {
        page.put(answering(session, "no", cursor)).await;
        assert_eq!(page.error(session).await, "invalid", "{cursor}");
        assert_eq!(env.stored().await, before, "{cursor}");
    }

    // A command only carries the mark.
    page.put(answering(session, "/run ls", started)).await;
    let log = page.until(session, |event| event.kind == "error").await;
    assert_eq!((log[0].kind.as_str(), log[0].reply_to), ("user", started));
    env.finish(&["croffle-reply".to_owned()]).await;
}

/// All bots a message is for are told what it answers, and so are those that
/// read it later in the room.
#[tokio::test(flavor = "multi_thread")]
async fn every_bot_of_a_group_learns_what_a_message_answers() {
    let env = Env::on("claude").await;
    let (_, room) = env.room().await;
    let mut page = env.page(&env.key).await;
    let first = page.turn(room, "hello", &[]).await;
    let started = of_kind(&first, "ai_started")[0].cursor;
    let end = first.last().expect("end");
    let quote = json!({"id": end.cursor, "speaker": "croffle", "bot_id": env.bot,
        "text": end.text});

    page.answer(room, "@all thoughts?", started).await;
    page.until(room, ends).await;
    for tag in ["alpha", "bravo"] {
        let (_, text) = env.asked("claude", tag);
        assert_eq!(quoted(&text), (quote.clone(), "@all thoughts?"), "{tag}");
    }

    page.turn(room, "go on", &[]).await;
    let (_, text) = env.asked("claude", "alpha");
    let line = text
        .lines()
        .filter(|line| line.starts_with('{'))
        .map(|line| serde_json::from_str::<Value>(line).expect("JSON"))
        .find(|line| line["text"] == "@all thoughts?")
        .expect("the earlier message");
    assert_eq!(line["reply_to"], quote);
    env.finish(&[]).await;
}

/// A reply sent while the bot still writes is offered to the running turn
/// with its quote, and keeps it when it has to wait for a turn of its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_steering_or_waiting_reply_keeps_its_quote() {
    let env = Env::on("codex").await;
    let session = env.session;
    env.fakes.plan("codex", TOKEN_A, "steer");
    env.fakes.steering("codex", TOKEN_A, "reject");
    let mut page = env.page(&env.key).await;
    page.send(session, "first", &[]).await;
    let held = page.until(session, |event| event.kind == "ai_delta").await;
    env.fakes.plan("codex", TOKEN_A, "reply");

    let started = of_kind(&held, "ai_started")[0].cursor;
    let mut log = page.answer(session, "shorter", started).await;
    let steered = env.fakes.lines("steer-codex-alpha");
    let (_, text) = seen("codex", &steered[0]);
    let (quote, after) = quoted(&text);
    assert_eq!(after, "shorter");
    // The turn cannot read its own reply with /history.
    assert!(quote.get("id").is_none(), "{quote}");
    assert!(
        quote["text"].as_str().expect("text").starts_with("held"),
        "{quote}"
    );

    let end = log.last().expect("end").cursor;
    log.extend(page.until(session, ends).await);
    let (_, text) = env.asked("codex", "alpha");
    let (quote, after) = quoted(&text);
    assert_eq!((&quote["id"], after), (&json!(end), "shorter"));
    env.finish(&[]).await;
}

/// The app gets the words under each cursor it shows a message at, as it
/// splits replies itself, and nothing for any other cursor.
#[tokio::test(flavor = "multi_thread")]
async fn quotes_start_where_the_app_shows_each_message() {
    let env = Env::start().await;
    let session = env.session;
    let add = async |kind: &str, text: &str| env.add(session, kind, text).await;
    // From before boundaries were logged.
    let blue = {
        add("import_user_part", "blue").await;
        add("import_user", "berry").await
    };
    let long = add("user", &"가".repeat(MAX_CHAT_TEXT_BYTES / 3)).await;
    add("ai_started", "").await;
    let old = add("ai_delta", "Look. ").await;
    add("ai_tool", "/run ls").await;
    add("ai_delta", "Found it.").await;
    add("assistant", "Look. Found it.").await;
    // Blank words between two calls, a steering message, two stored pieces.
    let user = add("user", "go").await;
    let one = add("ai_started", "").await;
    let fallback = add("ai_fallback", "codex:12").await;
    add("ai_delta", "One 😀").await;
    let blank = add("ai_boundary", "6").await;
    let tool = add("ai_tool", "/run ls").await;
    add("ai_delta", "\n\n").await;
    let two = add("ai_boundary", "8").await;
    add("ai_tool", "/run ls").await;
    add("ai_delta", "Two.").await;
    let steered = add("ai_steered", &format!("{user}:12")).await;
    let inside = add("ai_delta", " Thr").await;
    add("ai_delta", "ee.").await;
    let piece = add("assistant_part", "One 😀\n\nTw").await;
    let whole = add("assistant", "o. Three.").await;
    let failed = add("ai_started", "").await;
    let failure = add("ai_failed", "unavailable").await;
    // Stopped with only blank words after its last call.
    add("ai_started", "").await;
    add("ai_delta", "Zero. ").await;
    add("ai_boundary", "6").await;
    add("ai_tool", "/run ls").await;
    add("ai_delta", "Half 😀 ").await;
    add("ai_boundary", "14").await;
    add("ai_tool", "/run ls").await;
    add("ai_delta", "\n").await;
    let stopped = add("ai_cancelled", "").await;
    let gallery = env
        .append(v1::Event {
            kind: "assistant_images".to_owned(),
            bot_id: env.bot,
            session_id: session,
            text: "Two views".to_owned(),
            image_count: 2,
            ..v1::Event::default()
        })
        .await;
    let running = add("ai_started", "").await;
    add("ai_delta", "Half a").await;
    let elsewhere = env.other_chat().await;
    let foreign = env.add(elsewhere, "user", "elsewhere").await;

    let cut = "가".repeat(300);
    let expected = [
        (running, "assistant", "Half a", 0),
        (gallery, "assistant", "Two views", 2),
        (stopped, "assistant", "Half 😀", 0),
        (failure, "assistant", "", 0),
        (failed, "assistant", "", 0),
        (whole, "assistant", "Three.", 0),
        (piece, "assistant", "Three.", 0),
        (inside, "assistant", "Three.", 0),
        (steered, "assistant", "Three.", 0),
        (two, "assistant", "Two.", 0),
        (blank, "assistant", "Two.", 0),
        (fallback, "assistant", "One 😀", 0),
        (one, "assistant", "One 😀", 0),
        (user, "user", "go", 0),
        (old, "assistant", "Found it.", 0),
        (long, "user", cut.as_str(), 0),
        (blue, "user", "blueberry", 0),
    ];
    let mut cursors: Vec<i64> = expected.iter().map(|(cursor, ..)| *cursor).collect();
    cursors.extend([tool, foreign, i64::MAX]);
    let answer = env
        .post(QUOTES, &json!({"session_id": session, "cursors": cursors}))
        .await;
    let shown: Vec<(i64, &str, &str, i64)> = answer["quotes"]
        .as_array()
        .expect("quotes")
        .iter()
        .map(|quote| {
            assert_eq!(quote["bot_id"], json!(env.bot));
            assert_eq!(quote["file_count"], json!(0));
            (
                quote["cursor"].as_i64().expect("cursor"),
                quote["role"].as_str().expect("role"),
                quote["text"].as_str().expect("text"),
                quote["image_count"].as_i64().expect("images"),
            )
        })
        .collect();
    assert_eq!(shown, expected);

    let node = redeem(&env.auth, Kind::Node).await;
    let good = json!({"session_id": session, "cursors": [user]});
    let many: Vec<i64> = (1..=41).collect();
    for (key, body, status) in [
        (&env.key, good.clone(), 200),
        (&node.key, good, 403),
        (&env.key, json!({"session_id": session, "cursors": []}), 400),
        (
            &env.key,
            json!({"session_id": session, "cursors": [0]}),
            400,
        ),
        (
            &env.key,
            json!({"session_id": session, "cursors": [user, user]}),
            400,
        ),
        (
            &env.key,
            json!({"session_id": session, "cursors": many}),
            400,
        ),
    ] {
        let response = support::request_with_body(
            env.server.addr(),
            "POST",
            QUOTES,
            &[
                "Content-Type: application/json",
                &format!("Authorization: Bearer {key}"),
            ],
            &body.to_string(),
        )
        .await;
        assert_eq!(response.status, status, "{body}");
    }
    env.finish(&[]).await;
}
