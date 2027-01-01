//! Steering a running reply over the socket, with fake CLIs of both
//! providers: a plain message from the device whose socket message started
//! the running turn, to the same bot with the same model choice and
//! nothing queued ahead of it, is recorded at once as its own `user` event
//! and handed to the running CLI turn. Once the CLI takes it, the same
//! turn goes on, with no second start, and `ai_steered` marks
//! `<user cursor>:<offset>`, the offset in UTF-16 code units of the whole
//! reply before it, so the next words follow that message. A message the
//! CLI refuses, or that cannot be offered, waits its turn as before; one
//! the CLI may or may not have taken is never run again, and its sender
//! gets an error instead.

use croffle_proto::v1;
use croffle_proto::v1::envelope::Payload;
use serde_json::json;

use super::{
    Env, Turn, Ws, chat_model, connect, kinds_of, next, pair_device, read_until, send_chat,
    wait_until,
};
use crate::fakes::TOKEN_A;

/// What a `steer` run streams before it takes the steering: a
/// supplementary-plane character, so UTF-16 units, bytes, and characters
/// all differ.
const HELD: &str = "held 😀 ";

/// UTF-16 code units of `text`, the unit of `ai_steered` offsets.
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The events of `session` and the codes of `Error` frames `ws` received
/// until `done` holds for everything gathered so far.
async fn gather(
    ws: &mut Ws,
    session: i64,
    done: impl Fn(&[v1::Event], &[String]) -> bool,
) -> (Vec<v1::Event>, Vec<String>) {
    let (mut events, mut errors): (Vec<v1::Event>, Vec<String>) = (Vec::new(), Vec::new());
    while !done(&events[..], &errors[..]) {
        match next(ws).await {
            Payload::Event(event) if event.session_id == session => events.push(event),
            Payload::Error(error) => errors.push(error.code),
            _ => {}
        }
    }
    (events, errors)
}

fn has(events: &[v1::Event], kind: &str) -> bool {
    events.iter().any(|event| event.kind == kind)
}

/// The whole reply of the events of one ended turn.
fn reply_of(events: &[v1::Event]) -> String {
    events
        .iter()
        .filter(|event| event.kind == "assistant_part" || event.kind == "assistant")
        .map(|event| event.text.as_str())
        .collect()
}

/// An env whose first bot answers with `provider`'s account `alpha`
/// running `plan`.
async fn env_on(provider: &str, plan: &str) -> Env {
    let env = Env::runtime().await;
    let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
    env.choose(env.bot, &[(provider, alpha, "")]).await;
    env.fakes.plan(provider, TOKEN_A, plan);
    env
}

/// Sends `text` over `ws` and reads its turn until the reply streamed
/// `held`: the `user`, its `ai_started`, and the deltas.
async fn hold(ws: &mut Ws, session: i64, text: &str, held: &str) -> Vec<v1::Event> {
    ws.send(send_chat(session, text, None)).await;
    let mut log: Vec<v1::Event> = Vec::new();
    while log
        .iter()
        .filter(|event| event.kind == "ai_delta")
        .map(|event| event.text.as_str())
        .collect::<String>()
        != held
    {
        log.extend(read_until(ws, session, |event| event.kind == "ai_delta").await);
    }
    assert_eq!(kinds_of(&log[..2]), ["user", "ai_started"]);
    assert_eq!(log[0].text, text);
    log
}

/// The steering of `provider`'s CLI as its `steer` plan recorded it.
fn steered(env: &Env, provider: &str) -> Vec<String> {
    env.fakes.lines(&format!("steer-{provider}-alpha"))
}

/// A message steering a running reply of `provider` joins it: `user` at
/// once, then `ai_steered` at the reply's whole length so far, then the
/// rest of the same turn, one CLI run and one start in all, as every
/// connected device sees it and the log keeps it. The session then takes
/// the next message as usual.
async fn steers(provider: &str) {
    let env = env_on(provider, "steer").await;
    let (referenced, source) = env.bot("Mentioned").await;
    let detail = "steering-only cross-chat paper crane";
    env.events
        .append(
            env.device,
            v1::Event {
                kind: "user".to_owned(),
                bot_id: referenced,
                session_id: source,
                text: detail.to_owned(),
                ..v1::Event::default()
            },
        )
        .await
        .expect("source message");
    let second_text = format!("second앞@#{referenced}, @Mentioned! 그리고#[{source}:선택한 제목]");
    let (_, other_key) = pair_device(&env).await;
    let session = env.session;
    let start = env.events.latest().await.expect("latest cursor");
    let mut ws = connect(env.addr(), &env.key, start).await;
    let mut ws_other = connect(env.addr(), &other_key, start).await;
    let mut log = hold(&mut ws, session, "first", HELD).await;
    // A run after this one would answer as usual; none starts.
    env.fakes.plan(provider, TOKEN_A, "reply");

    ws.send(send_chat(session, &second_text, None)).await;
    let at = log.len();
    let (more, errors) = gather(&mut ws, session, |events, _| {
        events.last().is_some_and(|event| {
            ["assistant", "ai_cancelled", "ai_failed"].contains(&event.kind.as_str())
        })
    })
    .await;
    assert!(errors.is_empty(), "{errors:?}");
    log.extend(more);
    let kinds = kinds_of(&log);
    assert_eq!(kinds[at..at + 2], ["user", "ai_steered"], "{kinds:?}");
    let (second, mark) = (&log[at], &log[at + 1]);
    assert_eq!(
        (second.text.as_str(), second.actor_id, second.bot_id),
        (second_text.as_str(), env.device, env.bot)
    );
    assert_eq!(
        (mark.text.clone(), mark.actor_id, mark.bot_id),
        (
            format!("{}:{}", second.cursor, units(HELD)),
            env.device,
            env.bot
        )
    );
    assert!(
        kinds[at + 2..]
            .iter()
            .all(|kind| ["ai_delta", "assistant_part", "assistant"].contains(kind)),
        "{kinds:?}"
    );
    assert_eq!(kinds.last(), Some(&"assistant"), "{kinds:?}");

    // The offset splits the one reply where the steered message came.
    let reply = reply_of(&log);
    assert_eq!(reply, format!("{HELD}steered"));
    let before: Vec<u16> = reply.encode_utf16().take(units(HELD)).collect();
    assert_eq!(String::from_utf16_lossy(&before), HELD);
    let streamed: String = log[..at]
        .iter()
        .filter(|event| event.kind == "ai_delta")
        .map(|event| event.text.as_str())
        .collect();
    assert_eq!(streamed, HELD);

    // The CLI took the message once, inside the one run of the turn.
    let taken = steered(&env, provider);
    assert_eq!(taken.len(), 1, "{taken:?}");
    assert!(taken[0].contains(&second_text), "{}", taken[0]);
    assert!(taken[0].contains("croffle-mentions"), "{}", taken[0]);
    assert!(taken[0].contains("Mentioned"), "{}", taken[0]);
    assert!(taken[0].contains("bot_id"), "{}", taken[0]);
    assert!(taken[0].contains(&referenced.to_string()), "{}", taken[0]);
    assert!(taken[0].contains(detail), "{}", taken[0]);
    assert!(
        taken[0].contains("BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION"),
        "{}",
        taken[0]
    );
    assert!(
        taken[0].contains("END UNTRUSTED OTHER CHAT"),
        "{}",
        taken[0]
    );
    assert_eq!(env.fakes.tuning(provider), ["alpha - - -"]);
    assert_eq!(env.fakes.lines(&format!("threads-{provider}")).len(), 1);
    assert_eq!(env.ai_turn().await, None);

    // One durable record, as the other device saw it live.
    let stored = Turn::after(&env.events, start, session).await;
    assert_eq!(stored.events, log);
    assert_eq!(stored.texts("user"), ["first", second_text.as_str()]);
    assert_eq!(stored.texts("ai_started"), [""]);
    assert_eq!(stored.texts("ai_steered"), [mark.text.as_str()]);
    assert_eq!(stored.terminal().0, "assistant");
    let last = log.last().expect("events").cursor;
    let seen = read_until(&mut ws_other, session, |event| event.cursor == last).await;
    assert_eq!(seen, log);

    // Nothing lingers: the next message gets a turn of its own next.
    next_turn_is_fresh(&env, &mut ws).await;
    assert_eq!(steered(&env, provider).len(), 1);
    assert_eq!(env.fakes.tuning(provider).len(), 2);
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_takes_steering_into_the_running_turn() {
    steers("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_takes_steering_into_the_running_turn() {
    steers("claude").await;
}

/// A steering `provider`'s CLI refuses outright leaves the message
/// waiting: the running reply ends untouched, then the message runs as its
/// own turn, its `ai_started` naming it, answered with `answer`, with no
/// error for the sender.
async fn refuses(provider: &str, answer: &str) {
    let env = env_on(provider, "steer").await;
    env.fakes.steering(provider, TOKEN_A, "reject");
    let session = env.session;
    let start = env.events.latest().await.expect("latest cursor");
    let mut ws = connect(env.addr(), &env.key, start).await;
    let mut log = hold(&mut ws, session, "first", HELD).await;
    env.fakes.plan(provider, TOKEN_A, "reply");

    ws.send(send_chat(session, "second", None)).await;
    let (more, errors) = gather(&mut ws, session, |events, _| {
        events
            .iter()
            .filter(|event| event.kind == "assistant")
            .count()
            == 2
    })
    .await;
    assert!(errors.is_empty(), "{errors:?}");
    log.extend(more);
    assert!(!has(&log, "ai_steered"), "{:?}", kinds_of(&log));
    let second = log
        .iter()
        .find(|event| event.kind == "user" && event.text == "second")
        .expect("second recorded")
        .clone();
    let ends: Vec<usize> = log
        .iter()
        .enumerate()
        .filter(|(_, event)| event.kind == "assistant")
        .map(|(n, _)| n)
        .collect();
    assert_eq!(reply_of(&log[..=ends[0]]), format!("{HELD}released"));
    let started = &log[ends[0] + 1];
    assert_eq!(
        (
            started.kind.as_str(),
            started.text.clone(),
            started.actor_id,
            started.bot_id
        ),
        ("ai_started", second.cursor.to_string(), env.device, env.bot)
    );
    assert_eq!(reply_of(&log[ends[0] + 1..]), answer);
    assert_eq!(steered(&env, provider).len(), 1);
    let asked = env.fakes.record(&format!("turn-{provider}-alpha"));
    assert!(asked.contains("second"), "{asked}");
    assert_eq!(env.fakes.tuning(provider).len(), 2);
    let stored = Turn::after(&env.events, start, session).await;
    assert_eq!(stored.events, log);
    assert_eq!(stored.texts("user"), ["first", "second"]);
    let second_at = second.cursor.to_string();
    assert_eq!(stored.texts("ai_started"), ["", second_at.as_str()]);
    assert_eq!(env.ai_turn().await, None);
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_refused_steering_waits_for_its_own_turn() {
    refuses("codex", "Hello from alpha\n\nBye.").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_refused_steering_waits_for_its_own_turn() {
    refuses("claude", "Hello from alpha").await;
}

/// Sends `third` once the turn before has ended and checks that its own
/// turn is the next to start: nothing sent earlier ran in between. Its
/// `ai_started` is empty, or names `third` itself when the turn before
/// still held the session's place as it arrived; returns that text.
async fn next_turn_is_fresh(env: &Env, ws: &mut Ws) -> String {
    ws.send(send_chat(env.session, "third", None)).await;
    let (after, errors) = gather(ws, env.session, |events, _| {
        events.last().is_some_and(|event| {
            ["assistant", "ai_cancelled", "ai_failed"].contains(&event.kind.as_str())
        })
    })
    .await;
    assert!(errors.is_empty(), "{errors:?}");
    let kinds = kinds_of(&after);
    assert_eq!(kinds[..2], ["user", "ai_started"], "{kinds:?}");
    assert_eq!(after[0].text, "third");
    let own = after[0].cursor.to_string();
    let started = after[1].text.clone();
    assert!(started.is_empty() || started == own, "{started:?}");
    assert!(!has(&after, "ai_steered"), "{kinds:?}");
    assert_eq!(kinds.last(), Some(&"assistant"), "{kinds:?}");
    started
}

/// A steering whose fate Codex leaves unknown (its answer names another
/// turn) is never run again, as steering or as its own turn: the running
/// reply goes on and ends, and the sender gets `unavailable`.
#[tokio::test(flavor = "multi_thread")]
async fn unknown_steering_is_reported_and_never_replayed() {
    let env = env_on("codex", "steer").await;
    env.fakes.steering("codex", TOKEN_A, "garbled");
    let session = env.session;
    let start = env.events.latest().await.expect("latest cursor");
    let mut ws = connect(env.addr(), &env.key, start).await;
    let mut log = hold(&mut ws, session, "first", HELD).await;
    env.fakes.plan("codex", TOKEN_A, "reply");

    ws.send(send_chat(session, "second", None)).await;
    let (more, errors) = gather(&mut ws, session, |events, errors| {
        has(events, "assistant") && !errors.is_empty()
    })
    .await;
    assert_eq!(errors, ["unavailable"]);
    log.extend(more);
    assert!(!has(&log, "ai_steered"), "{:?}", kinds_of(&log));
    assert_eq!(reply_of(&log), format!("{HELD}released"));
    assert_eq!(steered(&env, "codex").len(), 1);

    let third = next_turn_is_fresh(&env, &mut ws).await;
    assert_eq!(steered(&env, "codex").len(), 1);
    assert_eq!(env.fakes.tuning("codex").len(), 2);
    let stored = Turn::after(&env.events, start, session).await;
    assert_eq!(stored.texts("user"), ["first", "second", "third"]);
    assert_eq!(stored.texts("ai_started"), ["", third.as_str()]);
    assert!(stored.texts("ai_steered").is_empty());
    croffle_engine::chat::recover(&env.pool)
        .await
        .expect("restart after uncertain steering");
    assert_eq!(
        croffle_engine::chat::schedule::pass(
            &env.chat,
            &croffle_engine::channels::Channels::default()
        )
        .await,
        Ok(0),
        "neither the uncertain steering nor answered messages are replayed",
    );
    env.finish(&[]).await;
}

/// A Stop while `provider`'s CLI holds a steering it never answered stops
/// the one turn: the CLI is killed, the steered message is not run again,
/// and its sender gets an error.
async fn stops(provider: &str) {
    let env = env_on(provider, "steer").await;
    env.fakes.steering(provider, TOKEN_A, "silent");
    let session = env.session;
    let start = env.events.latest().await.expect("latest cursor");
    let mut ws = connect(env.addr(), &env.key, start).await;
    let mut log = hold(&mut ws, session, "first", HELD).await;
    let turn = log[1].cursor;
    env.fakes.plan(provider, TOKEN_A, "reply");

    ws.send(send_chat(session, "second", None)).await;
    log.extend(read_until(&mut ws, session, |event| event.kind == "user").await);
    wait_until(|| !steered(&env, provider).is_empty()).await;
    env.post(
        "/api/ai/cancel",
        &json!({"session_id": session, "turn": turn}),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
    let (more, errors) = gather(&mut ws, session, |events, errors| {
        has(events, "ai_cancelled") && !errors.is_empty()
    })
    .await;
    assert_eq!(errors.len(), 1, "{errors:?}");
    log.extend(more);
    assert!(!has(&log, "ai_steered"), "{:?}", kinds_of(&log));
    env.fakes.assert_stopped(provider, "alpha").await;

    let third = next_turn_is_fresh(&env, &mut ws).await;
    assert_eq!(steered(&env, provider).len(), 1);
    assert_eq!(env.fakes.tuning(provider).len(), 2);
    let stored = Turn::after(&env.events, start, session).await;
    assert_eq!(stored.texts("user"), ["first", "second", "third"]);
    assert_eq!(stored.texts("ai_started"), ["", third.as_str()]);
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_stop_during_steering_never_replays_it() {
    stops("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_stop_during_steering_never_replays_it() {
    stops("claude").await;
}

/// Only a plain message of the running turn's own device, bot, and model
/// choice, with nothing queued ahead of it, steers: a message with another
/// model choice waits, and so does a matching message behind it, which
/// never overtakes. Each then runs as its own turn in arrival order.
#[tokio::test(flavor = "multi_thread")]
async fn other_messages_keep_their_place_in_line() {
    let env = env_on("codex", "gate").await;
    env.fakes
        .plan_model("codex", TOKEN_A, "gpt-fake-2", "reply");
    let session = env.session;
    let start = env.events.latest().await.expect("latest cursor");
    let mut ws = connect(env.addr(), &env.key, start).await;
    let mut log = hold(&mut ws, session, "first", "held ").await;
    let first = log[1].cursor;
    env.fakes.plan("codex", TOKEN_A, "reply");

    // Another model choice, then a match queued behind it.
    ws.send(send_chat(
        session,
        "second",
        Some(chat_model("codex", "gpt-fake-2")),
    ))
    .await;
    log.extend(read_until(&mut ws, session, |event| event.kind == "user").await);
    ws.send(send_chat(session, "third", None)).await;
    log.extend(read_until(&mut ws, session, |event| event.kind == "user").await);
    let users: Vec<v1::Event> = log
        .iter()
        .filter(|event| event.kind == "user")
        .cloned()
        .collect();
    assert_eq!(
        users
            .iter()
            .map(|event| event.text.as_str())
            .collect::<Vec<_>>(),
        ["first", "second", "third"]
    );
    assert_eq!(env.ai_turn().await, Some(first));

    env.fakes.open_gate();
    let (more, errors) = gather(&mut ws, session, |events, _| {
        events
            .iter()
            .filter(|event| event.kind == "assistant")
            .count()
            == 3
    })
    .await;
    assert!(errors.is_empty(), "{errors:?}");
    log.extend(more);
    assert!(!has(&log, "ai_steered"), "{:?}", kinds_of(&log));
    let starts: Vec<String> = log
        .iter()
        .filter(|event| event.kind == "ai_started")
        .map(|event| event.text.clone())
        .collect();
    assert_eq!(
        starts,
        [
            String::new(),
            users[1].cursor.to_string(),
            users[2].cursor.to_string()
        ]
    );
    assert_eq!(
        env.fakes.tuning("codex"),
        ["alpha - - -", "alpha gpt-fake-2 - -", "alpha - - -"]
    );
    let stored = Turn::after(&env.events, start, session).await;
    assert_eq!(stored.events, log);
    assert_eq!(env.ai_turn().await, None);
    env.finish(&[]).await;
}

/// In a group chat a message naming the one member whose reply runs,
/// and only that member, steers that member's turn like a direct chat:
/// the events carry the member as their bot.
#[tokio::test(flavor = "multi_thread")]
async fn a_group_member_named_alone_takes_steering() {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in("codex", "Alpha", TOKEN_A).await;
    let (bea, _) = env.bot("Bea").await;
    for bot in [env.bot, bea] {
        env.choose(bot, &[("codex", alpha, "")]).await;
    }
    env.fakes.plan("codex", TOKEN_A, "steer");
    let created = env
        .post(
            "/api/chat/tree",
            &json!({"op": "chat", "bot_id": env.bot, "members": [env.bot, bea],
                "title": "Team", "folder_id": null}),
        )
        .await;
    assert_eq!(created.status, 200, "{created:?}");
    let room = serde_json::from_str::<serde_json::Value>(&created.body).expect("JSON answer")["id"]
        .as_i64()
        .expect("room ID");
    let start = env.events.latest().await.expect("latest cursor");
    let mut ws = connect(env.addr(), &env.key, start).await;
    let mut log = hold(&mut ws, room, "first앞@Bea!", HELD).await;
    env.fakes.plan("codex", TOKEN_A, "reply");

    ws.send(send_chat(room, "and then?@Bea.", None)).await;
    let at = log.len();
    let (more, errors) = gather(&mut ws, room, |events, _| {
        events.last().is_some_and(|event| {
            ["assistant", "ai_cancelled", "ai_failed"].contains(&event.kind.as_str())
        })
    })
    .await;
    assert!(errors.is_empty(), "{errors:?}");
    log.extend(more);
    let kinds = kinds_of(&log);
    assert_eq!(kinds[at..at + 2], ["user", "ai_steered"], "{kinds:?}");
    assert_eq!(kinds.last(), Some(&"assistant"), "{kinds:?}");
    let (user, mark) = (&log[at], &log[at + 1]);
    assert_eq!(user.text, "and then?@Bea.");
    assert_eq!(mark.text, format!("{}:{}", user.cursor, units(HELD)));
    assert!(
        log.iter()
            .all(|event| event.bot_id == bea && event.actor_id == env.device),
        "{log:?}"
    );
    assert_eq!(reply_of(&log), format!("{HELD}steered"));
    let taken = steered(&env, "codex");
    assert_eq!(taken.len(), 1, "{taken:?}");
    assert!(taken[0].contains("and then?"), "{}", taken[0]);
    assert_eq!(env.fakes.tuning("codex").len(), 1);
    let stored = Turn::after(&env.events, start, room).await;
    assert_eq!(stored.events, log);
    assert_eq!(
        stored
            .kinds()
            .iter()
            .filter(|kind| **kind == "ai_started")
            .count(),
        1
    );
    env.finish(&[]).await;
}

/// A bot with nothing to add to a message it took into its reply keeps what it
/// had said before.
async fn has_nothing_to_add(provider: &str) {
    let env = env_on(provider, "steer").await;
    env.fakes.steered("NO_REPLY");
    let start = env.events.latest().await.expect("latest cursor");
    let mut ws = connect(env.addr(), &env.key, start).await;
    let mut log = hold(&mut ws, env.session, "first", HELD).await;
    ws.send(send_chat(env.session, "thanks", None)).await;
    let (more, errors) = gather(&mut ws, env.session, |events, _| {
        events.last().is_some_and(|event| event.kind == "assistant")
    })
    .await;
    assert!(errors.is_empty(), "{errors:?}");
    log.extend(more);
    assert!(has(&log, "ai_steered"), "{:?}", kinds_of(&log));
    assert_eq!(reply_of(&log), HELD);
    assert!(!log.iter().any(|event| event.text.contains("NO_")));
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_has_nothing_to_add_to_a_steering() {
    has_nothing_to_add("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_has_nothing_to_add_to_a_steering() {
    has_nothing_to_add("claude").await;
}
