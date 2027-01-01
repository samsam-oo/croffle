//! A turn that ends with `NO_REPLY` alone shows no reply, with either CLI: no
//! event ever holds the mark or a part of it, and the turn ends as any other.

use super::*;

/// An env whose first bot answers with `provider`, streaming what
/// [`Fakes::deltas`] says.
async fn env_on(provider: &str) -> Env {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
    env.choose(env.bot, &[(provider, alpha, "")]).await;
    env.fakes.plan(provider, TOKEN_A, "deltas");
    env
}

/// The kind and text of the last event.
fn ending(turn: &Turn) -> (&str, &str) {
    let last = turn.events.last().expect("events");
    (&last.kind, &last.text)
}

fn unmarked(turn: &Turn) {
    for event in &turn.events {
        assert!(
            !event.text.contains("NO_") && !event.text.contains("REPLY"),
            "{event:?}"
        );
    }
}

async fn stays_silent(provider: &str) {
    let env = env_on(provider).await;
    env.fakes.deltas(&["NO", "_REP", "LY"]);
    let turn = env.say("ㅇㅋ").await;
    assert_eq!(turn.kinds(), ["user", "ai_started", "assistant"]);
    assert_eq!(ending(&turn), ("assistant", ""));
    assert_eq!(env.ai_turn().await, None);

    // The provider session goes on, resumed, silent or not.
    env.fakes.deltas(&["\\nNO_REPLY\\n"]);
    let turn = env.say("ㅋㅋ").await;
    assert_eq!(turn.kinds(), ["user", "ai_started", "assistant"]);
    env.fakes.deltas(&["Here ", "I am."]);
    let turn = env.say("Are you there?").await;
    assert_eq!(ending(&turn), ("assistant", "Here I am."));
    assert_eq!(env.remotes().await.len(), 1);
    assert!(
        env.fakes
            .lines(&format!("threads-{provider}"))
            .last()
            .expect("a run")
            .contains("resume")
    );

    // Words with it are a reply; the mark still does not show.
    env.fakes.deltas(&["Done.\\n\\n", "NO_REPLY"]);
    let turn = env.say("Do it").await;
    unmarked(&turn);
    assert_eq!(ending(&turn).1.trim(), "Done.");
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_stays_silent() {
    stays_silent("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_stays_silent() {
    stays_silent("claude").await;
}

/// What the bot did stays, notes on the way go, and a turn that fails after
/// all is a failure.
async fn keeps_its_steps(provider: &str) {
    let env = env_on(provider).await;
    let call = "/room call all";
    env.fakes.deltas(&["Let me look. ", call, "NO_REPLY"]);
    let turn = env.say("Check, but only tell me if it is broken.").await;
    unmarked(&turn);
    // A refused call names nobody.
    assert_eq!(turn.texts("ai_tool"), ["/room call"]);
    assert_eq!(turn.texts("error").len(), 1);
    assert_eq!(turn.texts("assistant_part"), [""; 0]);
    assert_eq!(ending(&turn), ("assistant", ""));

    env.fakes.deltas(&["NO_REPLY", "!"]);
    let turn = env.say("And now?").await;
    unmarked(&turn);
    assert_eq!(ending(&turn), ("ai_failed", "unavailable"));
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_silent_codex_turn_keeps_its_steps() {
    keeps_its_steps("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_silent_claude_turn_keeps_its_steps() {
    keeps_its_steps("claude").await;
}

/// A reaction-only answer has its real effect but no tool step or reply text.
async fn reacts_without_reply(provider: &str) {
    let env = env_on(provider).await;
    env.fakes.deltas(&["/reaction add 👩🏽‍💻", "NO_REPLY"]);
    let turn = env.say("Thanks, that is all!").await;
    unmarked(&turn);
    assert_eq!(
        turn.kinds(),
        ["user", "ai_started", "chat_react", "assistant"]
    );
    assert_eq!(ending(&turn), ("assistant", ""));
    let question = turn
        .events
        .iter()
        .find(|event| event.kind == "user")
        .expect("question");
    let reaction = turn
        .events
        .iter()
        .find(|event| event.kind == "chat_react")
        .expect("reaction");
    assert_eq!(reaction.bot_id, env.bot);
    assert_eq!(reaction.actor_id, env.device);
    let payload: Value = serde_json::from_str(&reaction.text).expect("reaction delta");
    assert_eq!(
        payload,
        json!({"of":question.cursor, "emoji":"👩🏽‍💻", "on":true, "by":"bot"})
    );

    let remove = format!("/reaction remove 👩🏽‍💻 {}", question.cursor);
    env.fakes.deltas(&[&remove, "NO_REPLY"]);
    let removed = env.say("Take that reaction back, no reply needed.").await;
    assert_eq!(
        removed.kinds(),
        ["user", "ai_started", "chat_react", "assistant"]
    );
    let reaction = removed
        .events
        .iter()
        .find(|event| event.kind == "chat_react")
        .expect("removal");
    let payload: Value = serde_json::from_str(&reaction.text).expect("removal delta");
    assert_eq!(
        payload,
        json!({"of":question.cursor, "emoji":"👩🏽‍💻", "on":false, "by":"bot"})
    );
    assert_eq!(ending(&removed), ("assistant", ""));

    // An explicit cursor is still confined to this session.
    let other = env
        .chat
        .create(env.device, "Other")
        .await
        .expect("other chat");
    let bot = env
        .chat
        .session_bot(env.device, other)
        .await
        .expect("other bot");
    let foreign = env
        .events
        .append(
            env.device,
            v1::Event {
                kind: "user".to_owned(),
                bot_id: bot,
                session_id: other,
                text: "Unrelated conversation".to_owned(),
                ..v1::Event::default()
            },
        )
        .await
        .expect("foreign message");
    let forbidden = format!("/reaction add 👍 {}", foreign.cursor);
    env.fakes
        .deltas(&[&forbidden, "I could not add that reaction."]);
    let refused = env.say("React to that other message.").await;
    assert!(
        refused
            .events
            .iter()
            .all(|event| event.kind != "chat_react")
    );
    assert_eq!(
        ending(&refused),
        ("assistant", "I could not add that reaction.")
    );
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_reacts_without_a_reply_or_tool_step() {
    reacts_without_reply("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_reacts_without_a_reply_or_tool_step() {
    reacts_without_reply("claude").await;
}
