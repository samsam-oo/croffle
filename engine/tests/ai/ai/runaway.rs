//! Replies that run away with tool calls, with fake CLIs of both providers:
//! a loop that ignores its refused calls, and retries against a node that
//! is not there, end the turn with `ai_failed` `runaway` and stop the CLI,
//! without a fallback, and the next queued message is answered. A loop that
//! stops when told so, an ordinary turn of several calls, and a quick batch
//! of native web searches finish.

use croffle_engine::Fault;
use croffle_engine::ai::ModelOverride;
use croffle_engine::channels::Channels;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{Env, POLL, Turn, WAIT, wait_until};
use crate::fakes::{TOKEN_A, TOKEN_B, escaped};

/// A call that is always answered, no node needed.
const LISTS: &str = r#"/nodes {"op":"list"}"#;

/// Allow only the extra calls that could have grown back on a slow runner.
fn burst_since(start: Instant) -> usize {
    8 + (start.elapsed().as_secs() / 2) as usize
}

/// The events of the first bot's chat after `after`, once `done` holds.
async fn until(env: &Env, after: i64, done: impl Fn(&Turn) -> bool) -> Turn {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let turn = Turn::after(&env.events, after, env.session).await;
        if done(&turn) {
            return turn;
        }
        assert!(tokio::time::Instant::now() < deadline, "{:?}", turn.kinds());
        tokio::time::sleep(POLL).await;
    }
}

/// Sends `text` in line behind every earlier message, with `model` for it
/// alone, if any.
fn queue(
    env: &Env,
    text: &str,
    model: Option<ModelOverride>,
) -> tokio::task::JoinHandle<Result<(), Fault>> {
    let ticket = env.chat.queue(env.session).expect("a place in line");
    let (chat, device, text) = (env.chat.clone(), env.device, text.to_owned());
    tokio::spawn(async move {
        chat.send_queued(ticket, device, &text, model.as_ref(), &Channels::default())
            .await
            .map(drop)
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn an_endless_loop_is_ended_and_the_next_message_answered() {
    let env = Env::start().await;
    env.fakes.action(&escaped(LISTS));
    for provider in ["codex", "claude"] {
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        let (bravo, _) = env.signed_in(provider, "Bravo", TOKEN_B).await;
        env.choose(env.bot, &[(provider, alpha, ""), (provider, bravo, "")])
            .await;
        env.fakes.plan(provider, TOKEN_A, "loop");
        env.fakes.hold_loop();
        let before = env.events.latest().await.expect("latest cursor");
        let start = Instant::now();
        let looping = queue(&env, "copy it", None);
        until(&env, before, |turn| !turn.texts("ai_tool").is_empty()).await;
        env.fakes.plan(provider, TOKEN_A, "reply");
        let pid = env.fakes.record(&format!("pid-{provider}-alpha"));
        // Another model, so that it waits instead of steering the loop.
        let model = ModelOverride::new(provider, "other", None, false, None, None);
        let next = queue(&env, "and now?", Some(model.expect("valid override")));
        until(&env, before, |turn| turn.texts("user").len() == 2).await;
        env.fakes.release_loop();

        for task in [looping, next] {
            let done = tokio::time::timeout(WAIT, task).await.expect("in time");
            assert_eq!(done.expect("send task joined"), Ok(()), "{provider}");
        }
        assert!(
            !std::path::Path::new(&format!("/proc/{}", pid.trim())).exists(),
            "{provider}: the looping CLI is gone"
        );

        let events = Turn::after(&env.events, before, env.session).await;
        // The burst, and what grew back while it ran: far from every call.
        let calls = events.texts("ai_tool").len();
        assert!(
            (8..=burst_since(start)).contains(&calls),
            "{provider}: {calls} calls"
        );
        assert_eq!(events.texts("ai_failed"), ["runaway"], "{provider}");
        assert!(events.texts("error").is_empty(), "refusals write no event");
        assert!(
            events.fallbacks().is_empty(),
            "{provider}: no other account"
        );
        assert_eq!(events.texts("ai_delta")[0], "Looping. ", "{provider}");
        let replies: String = events.texts("assistant").concat();
        assert!(replies.starts_with("Hello from alpha"), "{replies}");
        let kinds = events.kinds();
        let failed = kinds.iter().position(|kind| *kind == "ai_failed");
        assert!(
            !kinds[failed.expect("an ending")..].contains(&"ai_tool"),
            "{provider}: nothing runs after the end: {kinds:?}"
        );

        // The CLI was told so for each refused call but the last.
        let answers = env.fakes.lines(&format!("tool-{provider}-alpha"));
        let refused = answers
            .iter()
            .filter(|answer| answer.contains("runaway: too many tool calls"))
            .count();
        assert_eq!(refused, 2, "{provider}");
        assert_eq!(answers.len(), calls + 2, "{provider}");
        assert_eq!(env.ai_turn().await, None);
    }
    env.finish(&[]).await;
}

/// All calls sent at once never wait in line past the limits.
#[tokio::test(flavor = "multi_thread")]
async fn calls_sent_at_once_are_dropped_with_the_turn() {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in("claude", "Alpha", TOKEN_A).await;
    env.choose(env.bot, &[("claude", alpha, "")]).await;
    env.fakes.actions(&vec![LISTS.to_owned(); 138]);
    env.fakes.plan("claude", TOKEN_A, "parallel");
    let start = Instant::now();
    let turn = env.say("copy it").await;
    turn.assert_failed("runaway");
    let calls = turn.texts("ai_tool").len();
    assert!(calls <= burst_since(start), "{calls} calls ran");
    env.fakes.assert_stopped("claude", "alpha").await;
    env.finish(&[]).await;
}

/// A script cannot get another burst by changing the tool or its arguments.
#[tokio::test(flavor = "multi_thread")]
async fn a_fast_batch_of_different_successful_reads_is_stopped() {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in("codex", "Alpha", TOKEN_A).await;
    env.choose(env.bot, &[("codex", alpha, "")]).await;
    let actions: Vec<String> = (0..20)
        .map(|n| {
            if n % 2 == 0 {
                format!(r#"/nodes {{"op":"list","offset":{n}}}"#)
            } else {
                format!(r#"/history {{"op":"search","q":"page {n}"}}"#)
            }
        })
        .collect();
    env.fakes.actions(&actions);
    env.fakes.plan("codex", TOKEN_A, "tools");
    let start = Instant::now();
    let turn = env.say("check the pages").await;
    turn.assert_failed("runaway");
    let calls = turn.texts("ai_tool").len();
    assert!((8..=burst_since(start)).contains(&calls), "{calls} calls");
    assert_eq!(turn.texts("result"), vec!["ok"; calls]);
    assert!(turn.texts("error").is_empty());
    env.fakes.assert_stopped("codex", "alpha").await;
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retries_against_an_offline_node_end_the_turn() {
    let env = Env::start().await;
    env.fakes.action("/run ls");
    for provider in ["codex", "claude"] {
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.choose(env.bot, &[(provider, alpha, "")]).await;
        env.fakes.plan(provider, TOKEN_A, "loop");
        let turn = env.say("list the files").await;
        turn.assert_failed("runaway");
        assert_eq!(turn.texts("error"), ["unavailable"; 4], "{provider}");
        assert_eq!(turn.texts("ai_tool").len(), 4, "{provider}");
        env.fakes.assert_stopped(provider, "alpha").await;

        env.fakes.plan(provider, TOKEN_A, "reply");
        assert_eq!(env.say("still there?").await.terminal().0, "assistant");
    }
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn malformed_calls_count_as_well() {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in("codex", "Alpha", TOKEN_A).await;
    env.choose(env.bot, &[("codex", alpha, "")]).await;
    // Closes the arguments early, so that the call has one too many.
    env.fakes.action(r#"/run ls","more":"x"#);
    env.fakes.plan("codex", TOKEN_A, "loop");
    let turn = env.say("list the files").await;
    turn.assert_failed("runaway");
    assert!(turn.texts("ai_tool").is_empty(), "{:?}", turn.kinds());
    assert_eq!(env.fakes.lines("tool-codex-alpha").len(), 3);
    env.fakes.assert_stopped("codex", "alpha").await;
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn loops_that_stop_when_told_and_ordinary_turns_finish() {
    let env = Env::start().await;
    for provider in ["codex", "claude"] {
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.choose(env.bot, &[(provider, alpha, "")]).await;
        env.fakes.action(&escaped(LISTS));
        env.fakes.plan(provider, TOKEN_A, "heed");
        let start = Instant::now();
        let turn = env.say("copy it").await;
        turn.assert_reply("Looping. Stopped.");
        let calls = turn.texts("ai_tool").len();
        assert!((8..=burst_since(start)).contains(&calls), "{provider}");

        // The middle lookup breaks the streak of offline calls. All eight
        // calls fit in a fresh reply, even right after the earlier refusal.
        let actions = [
            LISTS,
            "/run ls",
            "/read notes.txt",
            "/run pwd",
            LISTS,
            "/run whoami",
            "/read plan.txt",
            LISTS,
        ]
        .map(str::to_owned);
        env.fakes.actions(&actions);
        env.fakes.plan(provider, TOKEN_A, "tools");
        let turn = env.say("look around").await;
        turn.assert_reply("tools done");
        assert_eq!(turn.texts("ai_tool").len(), actions.len(), "{provider}");
        assert_eq!(turn.texts("error"), ["unavailable"; 5], "{provider}");
    }
    env.finish(&[]).await;
}

/// Native web searches have already run when they are reported: a quick batch
/// finishes, failures in a row included, and only the total of 200 ends the
/// turn.
#[tokio::test(flavor = "multi_thread")]
async fn a_fast_batch_of_web_searches_finishes_up_to_the_total() {
    let env = Env::start().await;
    for provider in ["codex", "claude"] {
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.choose(env.bot, &[(provider, alpha, "")]).await;
        env.fakes.plan(provider, TOKEN_A, "searches");
        env.fakes.searches(20);
        let turn = env.say("research it").await;
        turn.assert_reply("searches done");
        assert_eq!(turn.texts("ai_tool").len(), 20, "{provider}");
        assert_eq!(turn.texts("error"), ["unavailable"; 5], "{provider}");

        env.fakes.searches(201);
        let turn = env.say("research everything").await;
        turn.assert_failed("runaway");
        assert_eq!(turn.texts("ai_tool").len(), 200, "{provider}");
        env.fakes.assert_stopped(provider, "alpha").await;
    }
    env.finish(&[]).await;
}

/// In a group, the member that runs away ends alone; its sibling answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_group_member_that_loops_ends_alone() {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in("codex", "Alpha", TOKEN_A).await;
    let (bravo, _) = env.signed_in("claude", "Bravo", TOKEN_B).await;
    let (other, _) = env.bot("Scout").await;
    env.choose(env.bot, &[("codex", alpha, "")]).await;
    env.choose(other, &[("claude", bravo, "")]).await;
    let created = env
        .post(
            "/api/chat/tree",
            &json!({"op": "chat", "bot_id": env.bot, "members": [env.bot, other],
                "title": "Room", "folder_id": null}),
        )
        .await;
    assert_eq!(created.status, 200, "{created:?}");
    let room = serde_json::from_str::<Value>(&created.body).expect("JSON")["id"]
        .as_i64()
        .expect("chat ID");
    env.fakes.action("/run ls");
    env.fakes.plan("codex", TOKEN_A, "loop");
    env.fakes.plan("claude", TOKEN_B, "reply");
    let turn = env.say_in(room, "@all hello").await;
    let ends: Vec<(i64, &str, &str)> = [(env.bot, "ai_failed"), (other, "assistant")]
        .into_iter()
        .filter_map(|(bot, kind)| {
            turn.events
                .iter()
                .find(|event| event.bot_id == bot && event.kind == kind)
        })
        .map(|event| (event.bot_id, event.kind.as_str(), event.text.as_str()))
        .collect();
    assert_eq!(
        ends,
        [
            (env.bot, "ai_failed", "runaway"),
            (other, "assistant", "Hello from bravo")
        ]
    );
    wait_until(|| !env.fakes.record("pid-codex-alpha").is_empty()).await;
    env.fakes.assert_stopped("codex", "alpha").await;
    env.finish(&[]).await;
}
