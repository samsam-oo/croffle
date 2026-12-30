//! `/thread` notes of AI turns end to end: what the user wants kept for one
//! direct chat reaches the later turns of that chat, in resumed and new
//! provider sessions, and nothing else. Other chats of the same bot, other
//! bots in their own chats, group chats, and the documents API never see it.
//! Whatever starts a turn of the chat may change it, and from the first note
//! on the chat is left out of the idle review for good.

use std::time::Duration;

use croffle_engine::channels::Channels;
use croffle_engine::chat::schedule;
use croffle_engine::documents::idle;
use serde_json::{Value, json};

use super::{Env, answer, ending, entry, failed, memory, replayed, tool_log};
use crate::fakes::{CODEX_ALPHA, TOKEN_A};

const NOTE: &str = "- 이 채팅의 암호명은 <OSPREY>";

/// A `/thread` tool action.
fn thread(request: Value) -> String {
    format!("/thread {request}")
}

fn write(version: i64, content: &str) -> String {
    thread(json!({"op": "write", "version": version, "content": content}))
}

fn read() -> String {
    thread(json!({"op": "read"}))
}

fn notes(version: i64, content: &str) -> Value {
    json!({"version": version, "content": content})
}

/// The notes `prompt` carries before `text`; `None` when it is just `text`.
fn noted(prompt: &str, text: &str) -> Option<Value> {
    if prompt == text {
        return None;
    }
    let block = prompt
        .strip_prefix("<croffle-chat-notes>\n")
        .and_then(|rest| rest.strip_suffix(&format!("\n</croffle-chat-notes>\n\n{text}")))
        .unwrap_or_else(|| panic!("no notes block before {text:?}: {prompt}"));
    assert!(!block.contains('<'), "escaped: {block}");
    let line = block.rsplit('\n').next().expect("notes line");
    Some(serde_json::from_str(line).expect("notes JSON"))
}

/// Runs `actions` in one turn of `session` that answers the user's `text`;
/// answers what the tool replied and the turn's tool log.
async fn run(
    env: &Env,
    session: i64,
    text: &str,
    actions: &[String],
) -> (Vec<(bool, String)>, Vec<(String, String)>) {
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(actions);
    let events = env.say(session, text).await;
    env.fakes.plan("codex", TOKEN_A, "reply");
    assert_eq!(ending(&events), "assistant");
    for event in &events {
        assert!(!event.text.contains("OSPREY"), "{}", event.text);
    }
    (env.answers("codex"), tool_log(&events))
}

/// The notes the next message of `session` carries.
async fn next(env: &Env, session: i64, text: &str) -> Option<Value> {
    assert_eq!(ending(&env.say(session, text).await), "assistant");
    noted(&env.prompt("codex"), text)
}

/// Notes must come only from the current notes block, never from replay.
async fn recovered_notes(env: &Env, text: &str, previous: &[&str]) -> Option<Value> {
    env.fakes.plan("codex", TOKEN_A, "lost");
    assert_eq!(ending(&env.say(env.session, text).await), "assistant");
    let prompt = env.prompt("codex");
    let tail = replayed(&prompt, text, previous);
    assert!(!tail.contains("OSPREY"), "{tail}");
    noted(&prompt, tail)
}

/// Has the bot of `source` send the first bot a brief and runs its turn
/// with `actions`; answers what the tool replied in that turn.
async fn brief(env: &Env, source: i64, actions: &[String]) -> Vec<(bool, String)> {
    let send = json!({"op": "send", "target": env.bot, "text": "Tell me your notes."});
    let (answers, _) = run(env, source, "ask croffle", &[format!("/bots {send}")]).await;
    assert!(answers[0].0, "{answers:?}");
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(actions);
    assert_eq!(schedule::pass(&env.chat, &Channels::default()).await, Ok(1));
    env.fakes.plan("codex", TOKEN_A, "reply");
    let prompt = env.prompt("codex");
    assert!(prompt.contains("Tell me your notes."), "{prompt}");
    env.answers("codex")
}

/// Whether the last run resumed a provider session or started one.
fn last_thread(env: &Env) -> String {
    let lines = env.fakes.lines("threads-codex");
    let line = lines.last().expect("a run");
    line.strip_prefix("alpha ")
        .and_then(|rest| rest.strip_suffix(&format!(" {CODEX_ALPHA} -")))
        .unwrap_or_else(|| panic!("unexpected run {line}"))
        .to_owned()
}

/// Another chat of the lead `bot`: direct without `members`.
async fn chat(env: &Env, bot: i64, members: &[i64]) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, members, title) \
         VALUES ($1, false, $2, 'Another') RETURNING id",
    )
    .bind(bot)
    .bind(members)
    .fetch_one(&env.pool)
    .await
    .expect("add chat")
}

/// Notes are written with a version check and within their bounds, logged
/// without their text, and reach the later messages of their chat once per
/// change, a new provider session included; clearing them does too.
#[tokio::test(flavor = "multi_thread")]
async fn notes_reach_later_messages_of_their_chat() {
    let env = Env::start("codex").await;
    let actions = [
        read(),
        write(0, NOTE),
        write(0, "stale"),
        write(1, " \n"),
        write(1, &"가".repeat(1366)),
        write(1, "a\0b"),
        thread(json!({"op": "read", "version": 1})),
        thread(json!({"op": "read", "session_id": env.session})),
        thread(json!({"op": "delete"})),
        thread(json!({"op": "clear", "version": 0})),
        write(1, NOTE),
    ];
    // Exercise invalid requests across turns, not as a retry loop.
    let (mut answers, mut log) = run(&env, env.session, "keep this here only", &actions[..5]).await;
    for (text, batch, expected) in [
        ("one", &actions[5..8], Some(notes(1, NOTE))),
        ("two", &actions[8..], None),
    ] {
        let (more, events) = run(&env, env.session, text, batch).await;
        assert_eq!(noted(&env.prompt("codex"), text), expected);
        answers.extend(more);
        log.extend(events);
    }
    assert_eq!(answer(&answers[0]), notes(0, ""));
    assert_eq!(answer(&answers[1]), notes(1, NOTE));
    let codes = [
        "conflict", "invalid", "invalid", "invalid", "invalid", "invalid", "invalid", "conflict",
    ];
    assert_eq!(answers[2..10], codes.map(failed));
    assert_eq!(answer(&answers[10]), notes(1, NOTE), "nothing changed");
    let edit = |kind: &str, text: &str| [memory("edit", "thread"), entry(kind, text)];
    let look = |kind: &str, text: &str| [memory("read", "thread"), entry(kind, text)];
    assert_eq!(
        log,
        [
            look("result", "ok"),
            edit("result", "ok"),
            edit("error", "conflict"),
            edit("error", "invalid"),
            edit("error", "invalid"),
            edit("error", "invalid"),
            look("error", "invalid"),
            edit("error", "conflict"),
            edit("result", "ok"),
        ]
        .concat()
    );

    assert_eq!(
        recovered_notes(&env, "three", &["keep this here only", "one", "two"]).await,
        Some(notes(1, NOTE))
    );

    let (answers, _) = run(
        &env,
        env.session,
        "forget it",
        &[thread(json!({"op": "clear", "version": 1})), read()],
    )
    .await;
    assert_eq!(answer(&answers[0]), notes(2, ""));
    assert_eq!(answer(&answers[1]), notes(2, ""));
    assert_eq!(next(&env, env.session, "four").await, Some(notes(2, "")));
    assert_eq!(next(&env, env.session, "five").await, None);
    assert_eq!(
        recovered_notes(
            &env,
            "six",
            &[
                "keep this here only",
                "one",
                "two",
                "three",
                "forget it",
                "four",
                "five",
            ]
        )
        .await,
        None
    );
    env.finish().await;
}

/// Neither another chat of the same bot, another bot, nor a group chat it
/// leads sees or changes the notes, and no document holds them.
#[tokio::test(flavor = "multi_thread")]
async fn notes_stay_out_of_every_other_chat() {
    let env = Env::start("codex").await;
    let (bravo, bravo_session) = env.bot("Bravo", "codex").await;
    let second = chat(&env, env.bot, &[]).await;
    let group = chat(&env, env.bot, &[env.bot, bravo]).await;
    let documents = env.count("croffle.documents").await;
    run(&env, env.session, "only here", &[write(0, NOTE)]).await;

    for session in [second, bravo_session] {
        assert_eq!(next(&env, session, "hi").await, None);
        let (answers, _) = run(&env, session, "what do you know?", &[read()]).await;
        assert_eq!(answer(&answers[0]), notes(0, ""));
    }
    let (answers, _) = run(
        &env,
        group,
        "and here?",
        &[read(), write(0, "x"), write(1, "x")],
    )
    .await;
    assert_eq!(answers, ["forbidden"; 3].map(failed));
    assert!(!env.prompt("codex").contains("OSPREY"));

    // Notes of a second chat are its own.
    run(&env, second, "something else here", &[write(0, "- 둘째")]).await;
    assert_eq!(next(&env, second, "so?").await, Some(notes(1, "- 둘째")));
    assert_eq!(next(&env, env.session, "so?").await, Some(notes(1, NOTE)));

    let found = env
        .api(
            env.bot,
            json!({"op": "search", "q": "OSPREY", "mode": "keyword"}),
        )
        .await;
    assert_eq!(found["results"], json!([]), "{found}");
    assert_eq!(env.count("croffle.documents").await, documents);
    env.finish().await;
}

/// Whatever starts a turn of the chat, it receives, reads, and changes the
/// notes in the chat's own provider session and reads its history, and the
/// user's next message knows of the change.
#[tokio::test(flavor = "multi_thread")]
async fn turns_of_any_cause_use_the_notes() {
    let env = Env::start("codex").await;
    let (_, bravo_session) = env.bot("Bravo", "codex").await;
    let search = |words: &str| format!("/history {}", json!({"op": "search", "q": words}));
    env.say(env.session, "the code name is HERON").await;
    run(&env, env.session, "only here", &[write(0, NOTE)]).await;

    // Work of another bot.
    let calls = [read(), write(1, "- OSPREY moved"), search("HERON")];
    let answers = brief(&env, bravo_session, &calls).await;
    assert!(env.prompt("codex").contains("<croffle-chat-notes>"));
    assert_eq!(last_thread(&env), "resume");
    assert_eq!(answer(&answers[0]), notes(1, NOTE));
    assert_eq!(answer(&answers[1]), notes(2, "- OSPREY moved"));
    let found = answer(&answers[2]);
    assert_eq!(found["results"].as_array().map(Vec::len), Some(1));
    let next_notes = next(&env, env.session, "one").await;
    assert_eq!(next_notes, Some(notes(2, "- OSPREY moved")));
    assert_eq!(last_thread(&env), "resume");

    // A schedule.
    let plan = json!({"op": "create", "kind": "prompt", "text": "look again",
                      "after_seconds": 3600});
    let plan = format!("/schedule {plan}");
    let (answers, _) = run(&env, env.session, "look again later", &[plan]).await;
    assert!(answers[0].0, "{answers:?}");
    sqlx::query("UPDATE croffle.schedules SET due_at = now() - interval '1 second'")
        .execute(&env.pool)
        .await
        .expect("make due");
    let clear = thread(json!({"op": "clear", "version": 2}));
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes.actions(&[read(), clear, search("HERON")]);
    assert_eq!(schedule::pass(&env.chat, &Channels::default()).await, Ok(1));
    env.fakes.plan("codex", TOKEN_A, "reply");
    let answers = env.answers("codex");
    assert_eq!(last_thread(&env), "resume");
    assert_eq!(answer(&answers[0]), notes(2, "- OSPREY moved"));
    assert_eq!(answer(&answers[1]), notes(3, ""));
    assert!(answers[2].0, "{answers:?}");
    assert_eq!(next(&env, env.session, "two").await, Some(notes(3, "")));
    env.finish().await;
}

/// The chats of a connected app and of a channel conversation have notes
/// like the user's own. A direct reference still answers with its own bot.
#[tokio::test(flavor = "multi_thread")]
async fn connected_chats_and_direct_references_keep_their_own_notes() {
    let env = Env::start("codex").await;
    for column in ["connected_app", "channel_only"] {
        let session = chat(&env, env.bot, &[]).await;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE croffle.sessions SET {column} = true WHERE id = $1"
        )))
        .bind(session)
        .execute(&env.pool)
        .await
        .expect("mark the chat");
        let plan = |text: &str| {
            sqlx::query(
                "WITH a AS (INSERT INTO croffle.approvals \
                     (session_id, requested_by, action, state, decided_by, decided_at) \
                     VALUES ($1, $2, '/schedule', 'approved', $2, now()) RETURNING id) \
                 INSERT INTO croffle.schedules (session_id, device_id, approval_id, kind, body, \
                     due_at, zone, recurrence, bot_id) \
                 SELECT $1, $2, id, 'prompt', $4, \
                     date_trunc('second', now()) - interval '1 second', 'UTC', 'once', $3 FROM a",
            )
            .bind(session)
            .bind(env.device)
            .bind(env.bot)
            .bind(text.to_owned())
            .execute(&env.pool)
        };
        plan("note it").await.expect("schedule");
        env.fakes.plan("codex", TOKEN_A, "tools");
        env.fakes.actions(&[write(0, NOTE), read()]);
        assert_eq!(schedule::pass(&env.chat, &Channels::default()).await, Ok(1));
        env.fakes.plan("codex", TOKEN_A, "reply");
        let answers = env.answers("codex");
        assert_eq!(answer(&answers[0]), notes(1, NOTE), "{column}");
        assert_eq!(answer(&answers[1]), notes(1, NOTE), "{column}");
        plan("and now?").await.expect("schedule");
        assert_eq!(schedule::pass(&env.chat, &Channels::default()).await, Ok(1));
        let prompt = env.prompt("codex");
        assert!(
            prompt.contains("<croffle-chat-notes>"),
            "{column}: {prompt}"
        );
    }

    env.bot("Bravo", "codex").await;
    run(&env, env.session, "only here", &[write(0, NOTE)]).await;
    let calls = [read(), write(1, "- from a reference")];
    let (answers, _) = run(&env, env.session, "@Bravo look", &calls).await;
    assert!(!env.prompt("codex").contains("<croffle-group>"));
    assert!(env.prompt("codex").contains("<croffle-mentions>"));
    assert!(env.prompt("codex").contains("<croffle-chat-notes>"));
    assert_eq!(answer(&answers[0]), notes(1, NOTE));
    assert_eq!(answer(&answers[1]), notes(2, "- from a reference"));
    env.finish().await;
}

/// From its first note on a chat is never sent to the idle review: neither
/// its earlier turns nor later ones, also after the notes were cleared.
/// The bot's other chats still are.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_with_notes_is_never_reviewed() {
    let env = Env::start("codex").await;
    let second = chat(&env, env.bot, &[]).await;
    env.say(env.session, "HERON before the note").await;
    run(&env, env.session, "HERON only here", &[write(0, NOTE)]).await;
    env.say(second, "we ship on Fridays").await;
    env.say(env.session, "HERON after the note").await;
    run(
        &env,
        env.session,
        "HERON forget it",
        &[thread(json!({"op": "clear", "version": 1}))],
    )
    .await;

    env.fakes.review(idle::NO_CHANGE);
    idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO)
        .await
        .expect("idle review");
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    assert!(reviews[0].contains("we ship on Fridays"), "{}", reviews[0]);
    assert!(!reviews[0].contains("HERON"), "{}", reviews[0]);

    env.say(env.session, "HERON long after").await;
    idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO)
        .await
        .expect("idle review");
    assert_eq!(env.reviews("codex").len(), 1);
    env.finish().await;
}
