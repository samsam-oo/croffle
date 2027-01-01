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
