//! Taking messages back and forking a chat: what goes is gone for every
//! device, read and tool and for the bot's CLI, an undo brings it back whole,
//! and a fork starts with a copy that is no news to anyone.

use croffle_engine::channels::Channels;
use croffle_engine::chat::schedule;

use super::*;

const REWIND: &str = "/api/chat/rewind";
const UNDO: &str = "/api/chat/rewind/undo";
const FORK: &str = "/api/chat/fork";

impl Env {
    /// The status of a `POST` as the device.
    async fn status(&self, path: &str, body: &Value) -> u16 {
        support::request_with_body(
            self.server.addr(),
            "POST",
            path,
            &[
                "Content-Type: application/json",
                &format!("Authorization: Bearer {}", self.key),
            ],
            &body.to_string(),
        )
        .await
        .status
    }

    async fn latest(&self) -> i64 {
        sqlx::query_scalar("SELECT max(cursor) FROM croffle.event_records")
            .fetch_one(&self.pool)
            .await
            .expect("latest cursor")
    }

    /// Takes back the message at `cursor`; answers the response.
    async fn rewind(&self, session: i64, cursor: i64) -> Value {
        let seen = self.latest().await;
        self.post(
            REWIND,
            &json!({"session_id": session, "cursor": cursor, "seen": seen}),
        )
        .await
    }

    /// The events of `session` as its history shows them.
    async fn history(&self, session: i64) -> Vec<Value> {
        let page = self
            .post(
                "/api/chat/history",
                &json!({"session_id": session, "after": 0}),
            )
            .await;
        page["events"].as_array().expect("events").clone()
    }

    pub(super) async fn fetch(&self, path: &str) -> Value {
        let answer = support::request(
            self.server.addr(),
            "GET",
            path,
            &[&format!("Authorization: Bearer {}", self.key)],
        )
        .await;
        assert_eq!(answer.status, 200, "{answer:?}");
        serde_json::from_str(&answer.body).expect("JSON answer")
    }

    /// The chat `session` in the chat list.
    async fn in_list(&self, session: i64) -> Value {
        let tree = self.fetch("/api/chat/tree").await;
        let chats = tree["chats"].as_array().expect("chats");
        chats
            .iter()
            .find(|chat| chat["id"] == json!(session))
            .expect("the chat")
            .clone()
    }

    async fn found(&self, q: &str) -> usize {
        let page = self.post("/api/chat/search", &json!({ "q": q })).await;
        page["results"].as_array().expect("results").len()
    }
}

/// The kinds and texts of `events` without the streamed pieces.
fn said(events: &[Value]) -> Vec<(String, String)> {
    let text = |event: &Value, field: &str| event[field].as_str().expect("text").to_owned();
    events
        .iter()
        .map(|event| (text(event, "kind"), text(event, "text")))
        .filter(|(kind, _)| ["user", "assistant", "ai_cancelled"].contains(&kind.as_str()))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_taken_back_are_gone_until_undone() {
    let env = Env::on("codex").await;
    let session = env.session;
    let mut page = env.page(&env.key).await;
    page.turn(session, "apple", &[]).await;
    let ids = env.stage(&[RED]).await;
    let second = page.turn(session, "banana", &ids).await;
    let user = second[0].cursor;
    let whole = said(&env.history(session).await);

    let rewound = env.rewind(session, user).await;
    let id = rewound["id"].as_i64().expect("event ID");
    let told = page
        .until(session, |event| event.kind == "chat_rewound")
        .await;
    let told = told.last().expect("the event");
    assert_eq!((told.cursor, told.text.clone()), (id, format!("{user}:2")));

    // No read has them.
    assert_eq!(said(&env.history(session).await), whole[..2]);
    let latest = env.in_list(session).await["last_message"]["text"].clone();
    assert!(
        !latest.as_str().expect("text").contains("banana"),
        "{latest}"
    );
    assert_eq!(
        (env.found("banana").await, env.found("apple").await > 0),
        (0, true)
    );
    assert_eq!(env.read(&env.key, user, 0).await.status, 400);
    let quotes = json!({"session_id": session, "cursors": [user]});
    assert_eq!(
        env.post("/api/chat/quotes", &quotes).await["quotes"],
        json!([])
    );
    for from in [0, user - 1] {
        let (_, replayed) = Page::open(&env, &env.key, from).await;
        assert!(replayed.iter().any(|event| event.cursor == id));
        assert!(replayed.iter().all(|event| !event.text.contains("banana")));
    }

    // Undone, the same provider session goes on.
    let undo = json!({"session_id": session, "id": id});
    assert_eq!(env.status(UNDO, &undo).await, 200);
    assert_eq!(env.status(UNDO, &undo).await, 409);
    assert_eq!(said(&env.history(session).await), whole);
    assert_eq!(env.read(&env.key, user, 0).await.status, 200);
    let mut page = env.page(&env.key).await;
    let third = page.turn(session, "cherry", &[]).await[0].cursor;
    let threads = env.fakes.lines("threads-codex");
    assert!(
        threads.last().expect("a run").contains(" resume "),
        "{threads:?}"
    );

    // Taken back, a new one starts with what is left; its picture can be
    // sent again.
    env.rewind(session, third).await;
    let rewound = env.rewind(session, user).await;
    let id = rewound["id"].as_i64().expect("event ID");
    let again = vec![rewound["images"][0]["id"].as_str().expect("ID").to_owned()];
    // The edited message shows a hidden chat like any other of the user's.
    env.post(
        "/api/chat/tree",
        &json!({"op": "hide", "id": session, "hidden": true}),
    )
    .await;
    let mut page = env.page(&env.key).await;
    let log = page.turn(session, "blueberry", &again).await;
    assert_eq!(env.in_list(session).await["hidden"], json!(false));
    env.assert_pictures(&env.key, &log[0], &[RED]).await;
    let threads = env.fakes.lines("threads-codex");
    assert!(
        threads.last().expect("a run").contains(" start "),
        "{threads:?}"
    );
    let (_, text) = env.asked("codex", "alpha");
    assert!(text.contains("apple"), "{text}");
    assert!(
        !text.contains("banana") && !text.contains("cherry"),
        "{text}"
    );
    // Something was said since.
    let undo = json!({"session_id": session, "id": id});
    assert_eq!(env.status(UNDO, &undo).await, 409);
    env.finish(&[]).await;
}

/// A running reply is stopped, and what waits behind it from the message on
/// is never answered; nobody takes back what they did not see.
#[tokio::test(flavor = "multi_thread")]
async fn a_running_reply_stops_and_waiting_messages_go() {
    let env = Env::on("codex").await;
    let session = env.session;
    let mut page = env.page(&env.key).await;
    page.turn(session, "apple", &[]).await;
    env.fakes.plan("codex", TOKEN_A, "hang");
    page.send(session, "banana", &[]).await;
    let started = page
        .until(session, |event| event.kind == "ai_started")
        .await;
    let user = started[0].cursor;
    // From another device, so it waits.
    let other = redeem(&env.auth, Kind::Device).await;
    let mut theirs = env.page(&other.key).await;
    theirs.send(session, "cherry", &[]).await;
    let waiting = theirs.until(session, |event| event.text == "cherry").await;
    let waiting = waiting.last().expect("the message").cursor;

    let unseen = json!({"session_id": session, "cursor": user, "seen": waiting - 1});
    assert_eq!(env.status(REWIND, &unseen).await, 409);
    env.fakes.plan("codex", TOKEN_A, "reply");
    env.rewind(session, user).await;
    assert_eq!(said(&env.history(session).await).len(), 2);

    let mut page = env.page(&env.key).await;
    let log = page.turn(session, "damson", &[]).await;
    assert_eq!(log[0].text, "damson");
    assert_eq!(log.last().expect("end").kind, "assistant");
    // Also what was taken back has no turn for the one that waited.
    let turns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.event_records WHERE session_id = $1 AND kind = 'ai_started'",
    )
    .bind(session)
    .fetch_one(&env.pool)
    .await
    .expect("count turns");
    assert_eq!(turns, 3);
    assert_eq!(said(&env.history(session).await).len(), 4);
    env.finish(&[]).await;
}

/// A message that the CLI was offered but never answered for goes without a
/// fault for its sender.
#[tokio::test(flavor = "multi_thread")]
async fn an_offered_message_taken_back_is_no_failure() {
    let env = Env::on("codex").await;
    let session = env.session;
    env.fakes.plan("codex", TOKEN_A, "steer");
    env.fakes.steering("codex", TOKEN_A, "silent");
    let mut page = env.page(&env.key).await;
    page.send(session, "apple", &[]).await;
    page.until(session, |event| event.kind == "ai_delta").await;
    page.send(session, "banana", &[]).await;
    let user = page.until(session, |event| event.text == "banana").await;
    let user = user.last().expect("the message").cursor;
    while env.fakes.lines("steer-codex-alpha").is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    env.fakes.plan("codex", TOKEN_A, "reply");
    env.rewind(session, user).await;
    // `until` fails on an `Error` frame.
    let log = page.turn(session, "cherry", &[]).await;
    assert_eq!(log.last().expect("end").kind, "ai_cancelled");
    let log = page.until(session, ends).await;
    assert_eq!(of_kind(&log, "assistant").len(), 1);
    assert_eq!(said(&env.history(session).await).len(), 4);
    env.finish(&[]).await;
}

/// A reply that took the message in ends where it did, and is whole again
/// once that is undone.
#[tokio::test(flavor = "multi_thread")]
async fn a_steered_reply_is_cut_where_it_took_the_message() {
    let env = Env::on("codex").await;
    let session = env.session;
    env.fakes.plan("codex", TOKEN_A, "steer");
    let mut page = env.page(&env.key).await;
    page.send(session, "apple", &[]).await;
    page.until(session, |event| event.kind == "ai_delta").await;
    page.send(session, "banana", &[]).await;
    let log = page.until(session, ends).await;
    let user = of_kind(&log, "user")[0].cursor;
    assert_eq!(of_kind(&log, "ai_steered").len(), 1);
    let whole = said(&env.history(session).await);
    let reply = &whole.last().expect("the reply").1;

    let id = env.rewind(session, user).await["id"].clone();
    let left = said(&env.history(session).await);
    assert_eq!(left.len(), 2, "{left:?}");
    assert_eq!(left[0].1, "apple");
    let cut = &left[1].1;
    assert!(
        reply.starts_with(cut) && cut.len() < reply.len(),
        "{cut} of {reply}"
    );
    // A device that starts now sees a reply that ended.
    let (_, replayed) = Page::open(&env, &env.key, 0).await;
    assert_eq!(of_kind(&replayed, "assistant").len(), 1);

    let undo = json!({"session_id": session, "id": id});
    assert_eq!(env.status(UNDO, &undo).await, 200);
    assert_eq!(said(&env.history(session).await), whole);
    env.finish(&[]).await;
}

/// The end of a command that messages taken back began starts no turn until
/// they are there again.
#[tokio::test(flavor = "multi_thread")]
async fn work_of_messages_taken_back_does_not_report() {
    let env = Env::on("codex").await;
    let session = env.session;
    let mut page = env.page(&env.key).await;
    let log = page.turn(session, "build", &[]).await;
    let turn = of_kind(&log, "ai_started")[0].cursor;
    sqlx::query(
        "INSERT INTO croffle.background_commands \
             (session_id, bot_id, turn, device_id, node_job, command, state, exit_status, ended_at) \
         VALUES ($1, $2, $3, (SELECT min(id) FROM croffle.devices), md5('job'), 'make', \
                 'succeeded', 0, now())",
    )
    .bind(session)
    .bind(env.bot)
    .bind(turn)
    .execute(&env.pool)
    .await
    .expect("add a command");
    let id = env.rewind(session, log[0].cursor).await["id"].clone();

    let ai = Ai::new(env.fakes.home())
        .with_bins(env.fakes.codex(), env.fakes.claude())
        .with_limits(Duration::from_secs(20), Duration::from_secs(60));
    let chat = Chat::new(
        env.pool.clone(),
        Events::new(env.pool.clone()),
        ai,
        Hub::default(),
    );
    let channels = Channels::default();
    assert_eq!(schedule::pass(&chat, &channels).await, Ok(0));
    let undo = json!({"session_id": session, "id": id});
    assert_eq!(env.status(UNDO, &undo).await, 200);
    assert_eq!(schedule::pass(&chat, &channels).await, Ok(1));
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fork_starts_with_a_copy_and_goes_its_own_way() {
    let env = Env::on("codex").await;
    let source = env
        .post(
            "/api/chat/tree",
            &json!({"op": "chat", "bot_id": env.bot, "members": [], "title": "Fruit",
                "folder_id": null}),
        )
        .await["id"]
        .as_i64()
        .expect("chat ID");
    let mut page = env.page(&env.key).await;
    let ids = env.stage(&[RED]).await;
    let first = page.turn(source, "apple", &ids).await;
    let started = of_kind(&first, "ai_started")[0].cursor;
    page.put(Payload::SendChat(v1::SendChat {
        session_id: source,
        text: "banana".to_owned(),
        reply_to: started,
        ..v1::SendChat::default()
    }))
    .await;
    let second = page.until(source, ends).await;
    page.turn(source, "cherry", &[]).await;
    let whole = said(&env.history(source).await);
    let inbox = env.fetch("/api/inbox").await["items"].clone();

    let asked = json!({"session_id": source, "cursor": second[1].cursor});
    let before = env.latest().await;
    let fork = env.post(FORK, &asked).await["id"]
        .as_i64()
        .expect("chat ID");
    let copy = env.history(fork).await;
    assert_eq!(said(&copy), whole[..4]);
    let cursor = |event: &Value| event["cursor"].as_i64().expect("cursor");
    let listed = env.in_list(fork).await;
    assert_eq!(listed["title"], json!("Fruit"));
    assert_eq!(
        listed["fork"],
        json!({"chat_id": source, "cursor": second.last().expect("end").cursor,
            "end": cursor(copy.last().expect("an event"))})
    );
    // It names its own events, shows the same picture, and is no news.
    let users: Vec<&Value> = copy
        .iter()
        .filter(|event| event["kind"] == "user")
        .collect();
    let starts: Vec<&Value> = copy
        .iter()
        .filter(|event| event["kind"] == "ai_started")
        .collect();
    assert_eq!(users[1]["reply_to"], starts[0]["cursor"]);
    let picture = env.read(&env.key, cursor(users[0]), 0).await;
    assert_eq!((picture.status, picture.body), (200, RED.bytes()));
    for from in [0, before] {
        let (_, replayed) = Page::open(&env, &env.key, from).await;
        assert!(replayed.iter().all(|event| event.session_id != fork));
    }
    assert_eq!(env.fetch("/api/inbox").await["items"], inbox);
    let read = support::domain::call(
        env.server.addr(),
        &env.key,
        v1::rpc_frame::Payload::MarkRead(v1::RpcMarkRead {
            chat: fork,
            cursor: env.latest().await,
            ..Default::default()
        }),
    )
    .await
    .expect("fork read accepted");
    assert!(matches!(read, v1::rpc_frame::Payload::Ok(_)), "{read:?}");
    let reads: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE kind = 'chat_read' AND text LIKE 'chat:' || $1 || ':%'",
    )
    .bind(fork.to_string())
    .fetch_one(&env.pool)
    .await
    .expect("count");
    assert_eq!(reads, 0, "the copies count as read");

    // The bot goes on from the copy, in a session of its own.
    let mut page = env.page(&env.key).await;
    page.turn(fork, "damson", &[]).await;
    let threads = env.fakes.lines("threads-codex");
    assert!(
        threads.last().expect("a run").contains(" start "),
        "{threads:?}"
    );
    let (_, text) = env.asked("codex", "alpha");
    assert!(text.contains("apple") && text.contains("banana"), "{text}");
    assert!(!text.contains("cherry"), "{text}");

    // Neither chat changes with the other.
    env.rewind(source, first[0].cursor).await;
    assert!(
        env.history(source)
            .await
            .iter()
            .all(|event| event["kind"] == "chat_rewound")
    );
    assert_eq!(said(&env.history(fork).await).len(), 6);
    assert_eq!(env.read(&env.key, cursor(users[0]), 0).await.status, 200);
    // A fork of the fork, with everything, in the list though that is hidden.
    env.post(
        "/api/chat/tree",
        &json!({"op": "hide", "id": fork, "hidden": true}),
    )
    .await;
    let again = env
        .post(FORK, &json!({"session_id": fork, "cursor": 0}))
        .await["id"]
        .as_i64()
        .expect("chat ID");
    assert_eq!(said(&env.history(again).await).len(), 6);
    assert_eq!(env.in_list(again).await["fork"]["chat_id"], json!(fork));
    assert_eq!(env.in_list(again).await["hidden"], json!(false));
    assert_eq!(env.in_list(fork).await["hidden"], json!(true));

    for (session, cursor) in [(source, 0), (fork, i64::MAX), (i64::MAX, 0)] {
        let body = json!({"session_id": session, "cursor": cursor});
        assert_eq!(env.status(FORK, &body).await, 400, "{body}");
    }
    env.finish(&[]).await;
}

/// All bots of a group are told what is left, and the chat of a connected
/// app has neither.
#[tokio::test(flavor = "multi_thread")]
async fn groups_can_and_connected_apps_cannot() {
    let env = Env::on("codex").await;
    let (_, room) = env.room().await;
    let mut page = env.page(&env.key).await;
    page.turn(room, "apple", &[]).await;
    page.send(room, "@all banana", &[]).await;
    let mut log = page.until(room, ends).await;
    log.extend(page.until(room, ends).await);
    let fork = env
        .post(FORK, &json!({"session_id": room, "cursor": 0}))
        .await["id"]
        .as_i64()
        .expect("chat ID");
    env.rewind(room, log[0].cursor).await;
    assert_eq!(said(&env.history(room).await).len(), 2);
    assert_eq!(said(&env.history(fork).await).len(), 5);
    let mut page = env.page(&env.key).await;
    page.turn(room, "cherry", &[]).await;
    let (_, text) = env.asked("codex", "alpha");
    assert!(text.contains("apple") && !text.contains("banana"), "{text}");

    let user = page.turn(env.session, "hello", &[]).await[0].cursor;
    sqlx::query("UPDATE croffle.sessions SET connected_app = true WHERE id = $1")
        .bind(env.session)
        .execute(&env.pool)
        .await
        .expect("mark the chat");
    let seen = env.latest().await;
    let rewind = json!({"session_id": env.session, "cursor": user, "seen": seen});
    assert_eq!(env.status(REWIND, &rewind).await, 400);
    let fork = json!({"session_id": env.session, "cursor": 0});
    assert_eq!(env.status(FORK, &fork).await, 400);
    assert_eq!(env.in_list(env.session).await["connected"], json!(true));
    env.finish(&[]).await;
}
