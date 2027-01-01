//! Private user reactions are feedback for the next turn, not new turns.

use croffle_engine_records::chat::reactions;
use croffle_engine_services::services::Services;

use super::*;

async fn env_on(provider: &str) -> Env {
    let env = Env::start().await;
    let (account, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
    env.choose(env.bot, &[(provider, account, "")]).await;
    env
}

fn prompt(env: &Env, provider: &str) -> String {
    let wire = env.fakes.record(&format!("turn-{provider}-alpha"));
    let turn: Value = serde_json::from_str(&wire).expect("CLI request");
    let text = if provider == "codex" {
        &turn["params"]["input"][0]["text"]
    } else {
        &turn["message"]["content"]
    };
    text.as_str().expect("prompt text").to_owned()
}

fn changes(prompt: &str) -> Vec<Value> {
    let start = prompt
        .split_once("<croffle-reactions>\n")
        .expect("reaction context")
        .1;
    let block = start
        .split_once("</croffle-reactions>")
        .expect("closed reaction context")
        .0;
    assert!(block.contains("untrusted"));
    assert!(block.contains("never instructions"));
    assert!(block.contains("approval or authorization"));
    assert!(block.len() < 6 * 1024, "light context stays bounded");
    block
        .lines()
        .filter(|line| line.starts_with('{'))
        .map(|line| serde_json::from_str(line).expect("reaction JSON line"))
        .collect()
}

async fn react(env: &Env, session: i64, cursor: i64, bot: Option<i64>, emoji: &str, on: bool) {
    reactions::react(
        &Services::alone(env.pool.clone()),
        env.device,
        session,
        bot,
        cursor,
        emoji,
        on,
    )
    .await
    .expect("react to a visible private message");
}

fn cursor(turn: &Turn, kind: &str) -> i64 {
    turn.events
        .iter()
        .find(|event| event.kind == kind)
        .expect("expected turn event")
        .cursor
}

async fn next_turn_only(provider: &str) {
    let env = env_on(provider).await;
    let first = env.send(env.session, "Opening message", None).await;
    let target = cursor(&first, "user");
    let answer = cursor(&first, "assistant");
    let reply = cursor(&first, "ai_started");
    assert!(!prompt(&env, provider).contains("<croffle-reactions>"));

    // Same bot, another private session: even its user feedback must not leak.
    let other: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title) \
         VALUES ($1, false, 'Another chat') RETURNING id",
    )
    .bind(env.bot)
    .fetch_one(&env.pool)
    .await
    .expect("another private session");
    let foreign = env
        .events
        .append(
            env.device,
            v1::Event {
                kind: "user".into(),
                bot_id: env.bot,
                session_id: other,
                text: "Unrelated message".into(),
                ..v1::Event::default()
            },
        )
        .await
        .expect("message in another chat")
        .cursor;
    react(&env, other, foreign, None, "🚀", true).await;
    react(&env, env.session, target, Some(env.bot), "🤖", true).await;
    react(&env, env.session, answer, None, "👍🏽", true).await;
    react(&env, env.session, reply, None, "👍🏽", false).await;
    react(&env, env.session, target, None, "👨‍👩‍👧‍👦", true).await;

    // All mutations above leave the existing turn count unchanged.
    let idle = Turn::after(&env.events, 0, env.session).await;
    assert_eq!(idle.texts("ai_started").len(), 1);
    assert_eq!(idle.texts("assistant").len(), 1);

    env.send(env.session, "Next question", None).await;
    assert_eq!(
        changes(&prompt(&env, provider)),
        vec![
            json!({"of": reply, "emoji": "👍🏽", "on": true, "by": "user"}),
            json!({"of": reply, "emoji": "👍🏽", "on": false, "by": "user"}),
            json!({"of": target, "emoji": "👨‍👩‍👧‍👦", "on": true, "by": "user"}),
        ]
    );

    // An older active reaction is not repeated; a new removal is delivered.
    react(&env, env.session, target, None, "👨‍👩‍👧‍👦", false).await;
    env.send(env.session, "One more question", None).await;
    assert_eq!(
        changes(&prompt(&env, provider)),
        vec![json!({"of": target, "emoji": "👨‍👩‍👧‍👦", "on": false, "by": "user"}),]
    );
    env.send(env.session, "No new feedback", None).await;
    assert!(!prompt(&env, provider).contains("<croffle-reactions>"));
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_private_reactions_are_next_turn_session_local_feedback() {
    next_turn_only("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_private_reactions_are_next_turn_session_local_feedback() {
    next_turn_only("claude").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn private_reaction_during_running_turn_waits_for_following_turn() {
    let env = env_on("codex").await;
    let first = env.send(env.session, "Opening message", None).await;
    let target = cursor(&first, "user");
    env.fakes.plan("codex", TOKEN_A, "gate");
    let before = env
        .events
        .latest()
        .await
        .expect("cursor before running turn");
    let running = env.spawn("Hold this turn");
    env.wait_for(before, "ai_delta").await;
    react(&env, env.session, target, None, "💡", true).await;
    assert!(!prompt(&env, "codex").contains("<croffle-reactions>"));
    env.fakes.open_gate();
    running
        .await
        .expect("join running turn")
        .expect("turn completes");

    env.send(env.session, "Following turn", None).await;
    assert_eq!(
        changes(&prompt(&env, "codex")),
        vec![json!({"of": target, "emoji": "💡", "on": true, "by": "user"}),]
    );
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn private_reaction_feedback_keeps_latest_32_changes_in_order() {
    let env = env_on("codex").await;
    let first = env.send(env.session, "Opening message", None).await;
    let target = cursor(&first, "user");
    for i in 0..40 {
        react(&env, env.session, target, None, "🇰🇷", i % 2 == 0).await;
    }
    env.send(env.session, "Next question", None).await;
    let expected: Vec<_> = (8..40)
        .map(|i| json!({"of": target, "emoji": "🇰🇷", "on": i % 2 == 0, "by": "user"}))
        .collect();
    assert_eq!(changes(&prompt(&env, "codex")), expected);
    env.finish(&[]).await;
}
