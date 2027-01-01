//! `/ask` over both fake CLIs: the running CLI turn, new or resumed, gets
//! the user's answer as the result of its call and goes on, with no message
//! or turn of its own; meanwhile other calls finish; a message sent instead,
//! Stop closes the card, a restart preserves it; and remembered answers
//! and the asking mode reach only the chats they are for. What each request
//! may hold is tested at the tool call in `ask_tools.rs`.

use croffle_engine::Fault;
use croffle_engine::channels::Channels;
use croffle_engine::chat;
use croffle_proto::v1;
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use super::{Env, POLL, Turn, WAIT, pair_device, wait_until};
use crate::fakes::{TOKEN_A, escaped};
use crate::support::{RawResponse, request};

mod mentions;
mod photos;

const ASKING: &str = "/api/asking";

/// The label of the answer that these tests have remembered.
const LABEL: &str = "Weekly digest sentinel";

fn ask() -> String {
    let prompt = json!({
        "title": "Report",
        "questions": [
            { "id": "rhythm", "type": "single_select", "title": "How often?",
              "options": [{ "id": "daily", "label": "Every day" },
                          { "id": "weekly", "label": LABEL }] },
            { "id": "tone", "type": "text", "title": "Which tone?", "allow_delegate": true },
        ],
    });
    format!("/ask {prompt}")
}

fn answered(card: &Value) -> Value {
    json!({
        "request_id": card["request_id"],
        "status": "answered",
        "answers": {
            "rhythm": { "state": "answered", "option": "weekly" },
            "tone": { "state": "delegated" },
        },
    })
}

/// An env whose first bot answers with `provider`'s account `alpha`.
async fn env_on(provider: &str) -> Env {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
    env.choose(env.bot, &[(provider, alpha, "")]).await;
    env
}

/// The open cards as a device that connects now reads them.
async fn cards(env: &Env) -> Vec<Value> {
    let response = request(env.addr(), "GET", ASKING, &[&env.bearer()]).await;
    assert_eq!(response.status, 200, "{response:?}");
    let body: Value = serde_json::from_str(&response.body).expect("JSON body");
    body["requests"].as_array().expect("requests").clone()
}

/// The one open card, once `session` was asked after `after`.
async fn card(env: &Env, session: i64, after: i64) -> Value {
    let requested = env.wait_for(after, "ask_requested").await;
    let mut cards = cards(env).await;
    assert_eq!(cards.len(), 1, "{cards:?}");
    let card = cards.remove(0);
    assert_eq!(card["request_id"], json!(requested.text));
    assert_eq!(card["session_id"], json!(session.to_string()));
    card
}

async fn respond(env: &Env, body: &Value) -> RawResponse {
    env.post(ASKING, body).await
}

async fn take(env: &Env, body: &Value) {
    respond(env, body).await.assert_json(200, r#"{"ok":true}"#);
}

async fn done(task: JoinHandle<Result<(), Fault>>) -> Result<(), Fault> {
    tokio::time::timeout(WAIT, task)
        .await
        .expect("turn ends in time")
        .expect("send task joined")
}

/// The text of each answer `provider`'s CLI got for its calls, as it came.
fn results(env: &Env, provider: &str) -> Vec<String> {
    env.fakes
        .lines(&format!("tool-{provider}-alpha"))
        .iter()
        .map(|line| {
            let reply: Value = serde_json::from_str(line).expect("JSON tool reply");
            let text = if provider == "codex" {
                &reply["result"]["contentItems"][0]["text"]
            } else {
                &reply["response"]["response"]["mcp_response"]["result"]["content"][0]["text"]
            };
            text.as_str().expect("tool answer text").to_owned()
        })
        .collect()
}

/// The statuses of the `ask_resolved` events in `events`.
fn closed(events: &[v1::Event]) -> Vec<Value> {
    events
        .iter()
        .filter(|event| event.kind == "ask_resolved")
        .map(|event| {
            let record: Value = serde_json::from_str(&event.text).expect("JSON record");
            record["status"].clone()
        })
        .collect()
}

/// The answer goes to the CLI turn that asked, in a new thread and in a
/// resumed one, whose ID stays; nothing is sent as a message for it.
async fn returns_to_the_running_turn(provider: &str) {
    let env = env_on(provider).await;
    env.fakes.plan(provider, TOKEN_A, "tools");
    env.fakes.actions(&[ask()]);
    for round in 1..=2 {
        let before = env.events.latest().await.expect("latest cursor");
        let task = env.spawn("Set up the report");
        let card = card(&env, env.session, before).await;
        assert_eq!(card["bot_id"], json!(env.bot.to_string()));
        assert!(!task.is_finished());
        assert_eq!(results(&env, provider).len(), round - 1);
        let answer = answered(&card);
        take(&env, &answer).await;
        assert_eq!(done(task).await, Ok(()));

        let told = results(&env, provider);
        assert_eq!(told.len(), round, "{told:?}");
        let told: Value = serde_json::from_str(&told[round - 1]).expect("JSON result");
        assert_eq!(told, answer);
        let turn = Turn::after(&env.events, before, env.session).await;
        turn.assert_reply("tools done");
        assert_eq!(turn.texts("user"), ["Set up the report"]);
        assert_eq!(closed(&turn.events), [json!("answered")]);
        let late = respond(&env, &answer).await;
        assert_eq!(late.status, 409, "{late:?}");
    }
    let threads = env.fakes.lines(&format!("threads-{provider}"));
    assert_eq!(threads.len(), 2, "{threads:?}");
    let id = |line: &str| line.split(' ').nth(2).map(str::to_owned);
    assert!(threads[0].starts_with("alpha start "), "{threads:?}");
    assert!(threads[1].starts_with("alpha resume "), "{threads:?}");
    assert_eq!(id(&threads[0]), id(&threads[1]));
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_gets_the_answer_in_its_running_and_resumed_turn() {
    returns_to_the_running_turn("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_gets_the_answer_in_its_running_and_resumed_turn() {
    returns_to_the_running_turn("claude").await;
}

/// Sends `text` from `device` to `session` as a socket does: in line.
fn queue(env: &Env, device: i64, session: i64, text: &str) -> JoinHandle<Result<(), Fault>> {
    let ticket = env.chat.queue(session).expect("a place in line");
    let (chat, text) = (env.chat.clone(), text.to_owned());
    tokio::spawn(async move {
        chat.send_queued(ticket, device, &text, None, &Channels::default())
            .await
            .map(drop)
    })
}

/// While a card waits, a call the CLI sent with it finishes, and a refused
/// message changes nothing. A message of any device, a node action too,
/// closes the card, and nobody has to answer for it to go on: its own turn
/// follows, or it steers the turn. That turn ends as soon as the card closes
/// here, so it must have the message by then.
async fn a_message_closes_the_card(provider: &str) {
    let env = env_on(provider).await;
    let (other, _) = pair_device(&env).await;
    let session = env.session;
    let credential = format!("sk-{}-{}", "proj", "Ab1".repeat(14));
    for (device, text, turns) in [
        (env.device, "weekly please", 1),
        (other, "something else", 2),
        (env.device, "/run ls", 1),
    ] {
        let steers = device == env.device && !text.starts_with('/');
        env.fakes
            .actions(&[ask(), r#"/task {"op":"list"}"#.to_owned()]);
        env.fakes.plan(provider, TOKEN_A, "parallel");
        let before = env.events.latest().await.expect("latest cursor");
        let earlier = results(&env, provider).len();
        let first = queue(&env, env.device, session, "first");
        let card = card(&env, session, before).await;
        wait_until(|| results(&env, provider).len() == earlier + 1).await;
        let task = results(&env, provider).remove(earlier);
        assert!(!task.contains("request_id"), "{task}");
        env.fakes.plan(provider, TOKEN_A, "reply");

        let refused = queue(&env, env.device, session, &credential);
        assert_eq!(done(refused).await, Err(Fault::Invalid));
        assert_eq!(cards(&env).await, std::slice::from_ref(&card), "still open");

        let sent = queue(&env, device, session, text);
        assert_eq!(done(sent).await, Ok(()), "{text}");
        assert_eq!(done(first).await, Ok(()), "{text}");
        let told = results(&env, provider);
        assert_eq!(told.len(), earlier + 2, "{told:?}");
        let told: Value = serde_json::from_str(&told[earlier + 1]).expect("JSON result");
        assert_eq!(
            told,
            json!({ "request_id": card["request_id"], "status": "cancelled" })
        );
        let log = Turn::after(&env.events, before, session).await;
        assert_eq!(log.texts("user"), ["first", text]);
        assert_eq!(log.texts("ai_started").len(), turns, "{:?}", log.kinds());
        assert_eq!(log.texts("ai_steered").len(), usize::from(steers));
        assert_eq!(closed(&log.events), [json!("cancelled")]);
        let at = |kind: &str| log.events.iter().rposition(|event| event.kind == kind);
        let resolved = at("ask_resolved").expect("closed");
        if steers {
            assert!(at("ai_steered") < Some(resolved), "{:?}", log.kinds());
        } else {
            assert!(Some(resolved) < at("user"), "{:?}", log.kinds());
        }
        assert_eq!(log.events[resolved].actor_id, device, "{text}");
        assert!(cards(&env).await.is_empty());
        let late = respond(&env, &answered(&card)).await;
        assert_eq!(late.status, 409, "{late:?}");
    }
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_closes_a_waiting_card_of_codex() {
    a_message_closes_the_card("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_closes_a_waiting_card_of_claude() {
    a_message_closes_the_card("claude").await;
}

/// In a group, a message for another member would wait behind the card's
/// turn just the same. A message in another chat closes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_to_another_member_closes_the_card_but_one_elsewhere_does_not() {
    let env = env_on("claude").await;
    let alpha: i64 = sqlx::query_scalar("SELECT id FROM croffle.ai_accounts")
        .fetch_one(&env.pool)
        .await
        .expect("read the account");
    let (bea, direct) = env.bot("Bea").await;
    env.choose(bea, &[("claude", alpha, "")]).await;
    let room: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, members, is_primary, title) \
         VALUES ($1, ARRAY[$1, $2], false, 'Room') RETURNING id",
    )
    .bind(env.bot)
    .bind(bea)
    .fetch_one(&env.pool)
    .await
    .expect("add group");
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[ask()]);
    let before = env.events.latest().await.expect("latest cursor");
    let first = queue(&env, env.device, room, "Set up the report");
    let deadline = tokio::time::Instant::now() + WAIT;
    while cards(&env).await.is_empty() {
        assert!(tokio::time::Instant::now() < deadline, "a card in time");
        tokio::time::sleep(POLL).await;
    }
    env.fakes.plan("claude", TOKEN_A, "reply");

    let elsewhere = queue(&env, env.device, direct, "Hello");
    assert_eq!(done(elsewhere).await, Ok(()));
    assert_eq!(cards(&env).await.len(), 1, "still open");

    let sent = queue(&env, env.device, room, "@Bea and you?");
    assert_eq!(done(sent).await, Ok(()));
    assert_eq!(done(first).await, Ok(()));
    let log = Turn::after(&env.events, before, room).await;
    assert_eq!(closed(&log.events), [json!("cancelled")]);
    let last = log.events.last().expect("events");
    assert_eq!((last.kind.as_str(), last.bot_id), ("assistant", bea));
    env.finish(&[]).await;
}

/// Stop cancels the card with the turn, the CLI never hears an answer, and
/// the next message is answered as usual.
#[tokio::test(flavor = "multi_thread")]
async fn stop_cancels_a_waiting_card() {
    for provider in ["codex", "claude"] {
        let env = env_on(provider).await;
        env.fakes.plan(provider, TOKEN_A, "tools");
        env.fakes.actions(&[ask()]);
        let before = env.events.latest().await.expect("latest cursor");
        let task = env.spawn("Set up the report");
        let card = card(&env, env.session, before).await;
        let turn = env.wait_for(before, "ai_started").await.cursor;
        env.post(
            "/api/ai/cancel",
            &json!({"session_id": env.session, "turn": turn}),
        )
        .await
        .assert_json(200, r#"{"ok":true}"#);
        // Any event wakes the waiting call, which then notices the stop
        // before the turn's own poll does.
        env.events.notify();
        // Refused from here on, whether or not the turn has ended.
        let late = respond(&env, &answered(&card)).await;
        assert_eq!(late.status, 409, "{late:?}");
        assert_eq!(done(task).await, Ok(()));
        let log = Turn::after(&env.events, before, env.session).await;
        assert_eq!(log.terminal(), ("ai_cancelled", ""), "{provider}");
        assert_eq!(closed(&log.events), [json!("cancelled")]);
        assert!(cards(&env).await.is_empty());
        env.fakes.assert_stopped(provider, "alpha").await;
        let told = results(&env, provider);
        assert!(told.is_empty(), "{provider}: {told:?}");

        env.fakes.plan(provider, TOKEN_A, "reply");
        let next = env.say("Never mind").await;
        assert_eq!(next.terminal().0, "assistant");
        assert!(closed(&next.events).is_empty());
        env.finish(&[]).await;
    }
}

/// A default card releases the CLI without another action. A user message
/// sent even after that point dismisses every waiting card in this chat.
#[tokio::test(flavor = "multi_thread")]
async fn a_pending_card_releases_the_turn_and_a_message_dismisses_it() {
    let env = env_on("claude").await;
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[ask()]);
    let before = env.events.latest().await.expect("cursor");
    let task = env.spawn("Ask before continuing");
    let waiting = card(&env, env.session, before).await;
    sqlx::query("UPDATE croffle.asking SET created_at = now() - interval '2 days'")
        .execute(&env.pool)
        .await
        .expect("still waiting");
    done(task).await.expect("turn released");
    let result: Value = serde_json::from_str(&results(&env, "claude")[0]).expect("result");
    assert_eq!(result["status"], "pending");
    assert_eq!(result["request_id"], waiting["request_id"]);
    assert_eq!(cards(&env).await, std::slice::from_ref(&waiting));
    env.fakes.plan("claude", TOKEN_A, "reply");
    let next = env.say("Do something else").await;
    assert_eq!(closed(&next.events), [json!("cancelled")]);
    assert_eq!(next.texts("user"), ["Do something else"]);
    assert_eq!(next.terminal(), ("assistant", "Hello from alpha"));
    assert!(cards(&env).await.is_empty());
    assert_eq!(respond(&env, &answered(&waiting)).await.status, 409);
    assert_eq!(
        chat::schedule::pass(&env.chat, &Channels::default()).await,
        Ok(0)
    );
    env.finish(&[]).await;
}

/// A late answer survives two restarts, resumes the existing provider
/// session and can be remembered only by that one continuation.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_preserves_a_waiting_card_and_resumes_once() {
    let env = env_on("claude").await;
    env.fakes.plan("claude", TOKEN_A, "reply");
    env.say("Prepare the report")
        .await
        .assert_reply("Hello from alpha");
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[
        r#"/task {"op":"create","title":"Previous step"}"#.to_owned(),
        ask(),
    ]);
    let before = env.events.latest().await.expect("latest cursor");
    let task = env.spawn("Set up the report");
    let card = card(&env, env.session, before).await;
    task.abort();
    assert!(task.await.expect_err("aborted").is_cancelled());
    env.fakes.assert_stopped("claude", "alpha").await;
    // Here the engine lives on and lets go of the chat in the background.
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let leased: bool =
            sqlx::query_scalar("SELECT lease IS NOT NULL FROM croffle.sessions WHERE id = $1")
                .bind(env.session)
                .fetch_one(&env.pool)
                .await
                .expect("read lease");
        if !leased {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "chat freed in time");
        tokio::time::sleep(POLL).await;
    }
    chat::recover(&env.pool).await.expect("recover");

    let log = Turn::after(&env.events, before, env.session).await;
    assert_eq!(log.terminal(), ("ai_failed", chat::INTERRUPTED));
    assert!(closed(&log.events).is_empty());
    assert_eq!(cards(&env).await, std::slice::from_ref(&card));
    assert_eq!(card.get("expires_at_ms"), Some(&Value::Null));
    take(&env, &answered(&card)).await;
    assert_eq!(respond(&env, &answered(&card)).await.status, 409);
    chat::recover(&env.pool)
        .await
        .expect("restart after submission");
    let before = env.events.latest().await.expect("resolution");
    let save = json!({"op":"remember","request_id":card["request_id"],"questions":["rhythm"]});
    env.fakes.actions(&[
        r#"/task {"title":"Previous step","op":"create"}"#.to_owned(),
        format!("/ask {save}"),
    ]);
    let channels = Channels::default();
    let (a, b) = tokio::join!(
        chat::schedule::pass(&env.chat, &channels),
        chat::schedule::pass(&env.chat, &channels)
    );
    assert_eq!(a.expect("pass") + b.expect("competing pass"), 1);
    let next = Turn::after(&env.events, before, env.session).await;
    assert_eq!(next.terminal(), ("assistant", "tools done"));
    assert_eq!(next.texts("ai_started").len(), 1);
    assert!(next.texts("user").is_empty());
    assert!(next.texts("ask_requested").is_empty());
    let prompt = given(&env);
    assert!(prompt.contains("weekly") && prompt.contains("delegated"));
    assert!(prompt.contains("Set up the report"));
    assert!(
        results(&env, "claude")
            .iter()
            .any(|result| result.contains("conflict"))
    );
    assert!(next.texts("ai_tool").is_empty());
    assert!(prompt.contains(card["request_id"].as_str().expect("id")));
    assert!(
        env.fakes
            .lines("threads-claude")
            .last()
            .expect("thread")
            .starts_with("alpha resume ")
    );
    let saved = chat::preferences::load(&env.pool, env.bot, env.session)
        .await
        .expect("saved");
    assert!(saved.contains(LABEL), "{saved}");
    assert_eq!(chat::schedule::pass(&env.chat, &channels).await, Ok(0));
    let erased: bool =
        sqlx::query_scalar("SELECT answers IS NULL FROM croffle.asking WHERE request_id = $1")
            .bind(card["request_id"].as_str())
            .fetch_one(&env.pool)
            .await
            .expect("cleanup");
    assert!(erased);
    env.finish(&[]).await;
}

/// Everything the last Claude Code turn was given: its message and its
/// guidance.
fn given(env: &Env) -> String {
    env.fakes.record("turn-claude-alpha") + &env.fakes.record("skill-claude-alpha")
}

/// The bot keeps just one answer from the result of its call. Only its own
/// direct chats get that answer, and only until the user forgets it.
#[tokio::test(flavor = "multi_thread")]
async fn a_remembered_answer_stays_in_the_bots_direct_chats() {
    let env = env_on("claude").await;
    let alpha: i64 = sqlx::query_scalar("SELECT id FROM croffle.ai_accounts")
        .fetch_one(&env.pool)
        .await
        .expect("read the account");
    let (bea, direct) = env.bot("Bea").await;
    env.choose(bea, &[("claude", alpha, "")]).await;
    let chat = async |members: Value, title: &str| -> i64 {
        let created = env
            .post(
                "/api/chat/tree",
                &json!({"op": "chat", "bot_id": env.bot, "members": members, "title": title,
                    "folder_id": null}),
            )
            .await;
        assert_eq!(created.status, 200, "{created:?}");
        serde_json::from_str::<Value>(&created.body).expect("JSON answer")["id"]
            .as_i64()
            .expect("chat ID")
    };
    let second = chat(json!([]), "Second").await;
    let room = chat(json!([env.bot, bea]), "Team").await;

    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[ask(), "@next".to_owned()]);
    let before = env.events.latest().await.expect("latest cursor");
    let task = env.spawn("Set up the report");
    let card = card(&env, env.session, before).await;
    let tone = "Lighthearted for this edition only";
    let mut answer = answered(&card);
    answer["answers"]["tone"] = json!({"state": "answered", "value": tone});
    take(&env, &answer).await;

    wait_until(|| env.fakes.record("tool-claude-alpha").ends_with('\n')).await;
    let result: Value = serde_json::from_str(&results(&env, "claude")[0]).expect("ask result");
    assert_eq!(result, answer);
    let remember = json!({
        "op": "remember", "request_id": result["request_id"], "questions": ["rhythm"],
    });
    env.fakes.action(&escaped(&format!("/ask {remember}")));
    env.fakes.open_gate();
    assert_eq!(done(task).await, Ok(()));
    let replies = results(&env, "claude");
    assert_eq!(replies.len(), 2, "{replies:?}");
    let saved: Value = serde_json::from_str(&replies[1]).expect("remember result");
    assert_eq!(saved, json!({"ok": true}));
    let turn = Turn::after(&env.events, before, env.session).await;
    turn.assert_reply("tools done");
    assert_eq!(turn.texts("ask_requested").len(), 1);
    assert_eq!(closed(&turn.events), [json!("answered")]);
    assert!(!given(&env).contains(LABEL), "not known before");

    env.fakes.plan("claude", TOKEN_A, "reply");
    for (session, told) in [
        (second, true),
        (env.session, true),
        (room, false),
        (direct, false),
    ] {
        env.say_in(session, "And the next report?").await;
        let given = given(&env);
        assert!(given.contains("And the next report?"), "{given}");
        assert_eq!(given.contains(LABEL), told, "session {session}: {given}");
        assert!(!given.contains(tone), "session {session}: {given}");
    }

    env.post(
        "/api/ai/asking",
        &json!({"bot_id": env.bot, "forget": true}),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
    env.say_in(second, "Another report").await;
    let prompt = given(&env);
    assert!(prompt.contains("Another report"), "{prompt}");
    assert!(!prompt.contains(LABEL), "{prompt}");
    env.finish(&[]).await;
}

/// Balanced needs no user prompt block. The card action stays in the
/// guidance in every mode, including on resumed turns.
#[tokio::test(flavor = "multi_thread")]
async fn the_asking_mode_guides_the_next_turn() {
    let env = env_on("claude").await;
    let mut seen = Vec::new();
    for mode in [
        None,
        Some("autonomous"),
        Some("collaborative"),
        Some("balanced"),
    ] {
        if let Some(mode) = mode {
            env.post("/api/ai/asking", &json!({"bot_id": env.bot, "mode": mode}))
                .await
                .assert_json(200, r#"{"ok":true}"#);
        }
        env.say("Plan my week")
            .await
            .assert_reply("Hello from alpha");
        let line = env.fakes.record("turn-claude-alpha");
        let message: Value = serde_json::from_str(line.trim_end()).expect("JSON turn record");
        let prompt = message["message"]["content"]
            .as_str()
            .expect("prompt text")
            .to_owned();
        assert!(prompt.ends_with("Plan my week"), "{prompt}");
        assert!(env.fakes.record("skill-claude-alpha").contains("/ask"));
        seen.push(prompt);
    }
    assert_eq!(seen[0], "Plan my week");
    assert_eq!(seen[3], seen[0]);
    assert_ne!(seen[1], seen[0]);
    assert_ne!(seen[2], seen[0]);
    assert_ne!(seen[1], seen[2]);
    env.finish(&[]).await;
}
