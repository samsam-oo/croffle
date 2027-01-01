//! Replies that call tools very often, with fake CLIs of both providers. A
//! quick batch waits for its pace and runs, beside the streamed text and until
//! Stop; different failures go on with a note to the model. A loop of the
//! identical failing call, and calls past the total, are refused so that the
//! model answers. One that goes on regardless ends with `ai_failed` `runaway`
//! and a stopped CLI, without a fallback, and the next queued message is
//! answered.

use std::time::Duration;

use croffle_engine::Fault;
use croffle_engine::ai::ModelOverride;
use croffle_engine::channels::Channels;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{Env, POLL, Turn, WAIT, wait_until};
use crate::fakes::{TOKEN_A, TOKEN_B, escaped};

/// A call that is always answered, no node needed.
const LISTS: &str = r#"/nodes {"op":"list"}"#;

/// The calls that start at once, before one more each second.
const BURST: usize = 20;
/// How often the identical call may fail in a row.
const MAX_ALIKE: usize = 20;

/// What the CLI of `provider` was told of its calls so far.
fn told(env: &Env, provider: &str) -> Vec<String> {
    env.fakes.lines(&format!("tool-{provider}-alpha"))
}

fn count(answers: &[String], what: &str) -> usize {
    answers
        .iter()
        .filter(|answer| answer.contains(what))
        .count()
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
    env.fakes.action("/run ls");
    for provider in ["codex", "claude"] {
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        let (bravo, _) = env.signed_in(provider, "Bravo", TOKEN_B).await;
        env.choose(env.bot, &[(provider, alpha, ""), (provider, bravo, "")])
            .await;
        env.fakes.plan(provider, TOKEN_A, "loop");
        env.fakes.hold_loop();
        let before = env.events.latest().await.expect("latest cursor");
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
        assert_eq!(events.texts("ai_tool").len(), MAX_ALIKE, "{provider}");
        assert_eq!(
            events.texts("error"),
            ["unavailable"; MAX_ALIKE],
            "{provider}: refusals write no event"
        );
        assert_eq!(events.texts("ai_failed"), ["runaway"], "{provider}");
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

        // It was told of the failures first, then to answer, several times.
        let answers = told(&env, provider);
        let refused = count(&answers, "runaway: too many tool calls");
        assert!((5..=200).contains(&refused), "{provider}: {refused}");
        assert_eq!(answers.len(), MAX_ALIKE + refused, "{provider}");
        assert_eq!(count(&answers, "Engine note"), MAX_ALIKE / 4, "{provider}");
        assert_eq!(env.ai_turn().await, None);
    }
    env.finish(&[]).await;
}

/// More calls than may start at once wait and then run, all of them.
#[tokio::test(flavor = "multi_thread")]
async fn a_batch_beyond_the_burst_waits_and_runs() {
    let run = async |provider: &str| {
        let env = Env::start().await;
        env.fakes.actions(&vec![LISTS.to_owned(); BURST + 4]);
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.choose(env.bot, &[(provider, alpha, "")]).await;
        env.fakes.plan(provider, TOKEN_A, "parallel");
        let start = Instant::now();
        let turn = env.say("list them all").await;
        turn.assert_reply("tools done");
        assert!(start.elapsed() >= Duration::from_secs(4), "{provider}");
        assert_eq!(turn.texts("result"), ["ok"; BURST + 4], "{provider}");
        assert!(turn.texts("error").is_empty(), "{provider}");
        assert_eq!(told(&env, provider).len(), BURST + 4, "{provider}");
        env.finish(&[]).await;
    };
    tokio::join!(run("codex"), run("claude"));
}

/// Calls that wait hold up neither the text of the reply nor Stop, and never
/// run after it.
#[tokio::test(flavor = "multi_thread")]
async fn text_and_stop_get_past_calls_that_wait() {
    let run = async |provider: &str| {
        // The CLI is silent for far longer than it may be: its calls wait.
        let env = Env::with_limits(Duration::from_secs(3), croffle_engine::ai::MAX).await;
        env.fakes.actions(&vec![LISTS.to_owned(); 100]);
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.choose(env.bot, &[(provider, alpha, "")]).await;
        env.fakes.plan(provider, TOKEN_A, "parallel");
        let before = env.events.latest().await.expect("latest cursor");
        let turn = queue(&env, "list them all", None);
        until(&env, before, |turn| turn.texts("result").len() > BURST).await;
        // The last word of a stream is held back until more follows.
        let first = queue(&env, "are you there?", None);
        until(&env, before, |turn| turn.texts("ai_steered").len() == 1).await;
        let second = queue(&env, "hurry", None);
        let log = until(&env, before, |turn| {
            turn.texts("ai_steered").len() == 2
                && turn.texts("ai_delta").concat().contains("steered")
        })
        .await;
        let ran = log.texts("ai_tool").len();
        assert!(ran < 60, "{provider}: {ran} of 100 calls ran before it");
        until(&env, before, |turn| turn.texts("result").len() > BURST + 4).await;
        let started = env.wait_for(before, "ai_started").await.cursor;
        env.chat
            .cancel(env.device, env.session, started)
            .await
            .expect("stop the turn");
        for task in [turn, first, second] {
            let done = tokio::time::timeout(WAIT, task).await.expect("in time");
            assert_eq!(done.expect("send task joined"), Ok(()), "{provider}");
        }
        env.fakes.assert_stopped(provider, "alpha").await;
        let ran = Turn::after(&env.events, before, env.session).await;
        assert_eq!(ran.texts("ai_cancelled"), [""], "{provider}");
        assert!(ran.texts("ai_tool").len() < 70, "{provider}");
        // Longer than the next call would have waited.
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let later = Turn::after(&env.events, before, env.session).await;
        assert_eq!(later.kinds(), ran.kinds(), "{provider}");
        env.finish(&[]).await;
    };
    tokio::join!(run("codex"), run("claude"));
}

/// A node that is offline fails every call, which the model may work around
/// for as long as it tries something else.
#[tokio::test(flavor = "multi_thread")]
async fn different_failures_in_a_row_go_on_with_a_note() {
    let actions: Vec<String> = (0..BURST + 4).map(|n| format!("/run ls {n}")).collect();
    let run = async |provider: &str| {
        let env = Env::start().await;
        env.fakes.actions(&actions);
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.choose(env.bot, &[(provider, alpha, "")]).await;
        env.fakes.plan(provider, TOKEN_A, "tools");
        let turn = env.say("look around").await;
        turn.assert_reply("tools done");
        assert_eq!(turn.texts("error"), ["unavailable"; BURST + 4]);
        let answers = told(&env, provider);
        for (n, answer) in (1..).zip(&answers) {
            assert!(answer.contains("unavailable"), "{provider}: {answer}");
            assert_eq!(
                answer.contains("Engine note"),
                n % 4 == 0,
                "{provider}: {n}"
            );
        }
        assert_eq!(answers.len(), actions.len(), "{provider}");
        env.finish(&[]).await;
    };
    tokio::join!(run("codex"), run("claude"));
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
    let answers = told(&env, "codex");
    assert_eq!(count(&answers, "invalid"), MAX_ALIKE);
    assert_eq!(count(&answers, "Engine note"), MAX_ALIKE / 4);
    env.fakes.assert_stopped("codex", "alpha").await;
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn loops_that_stop_when_told_and_ordinary_turns_finish() {
    let env = Env::start().await;
    for provider in ["codex", "claude"] {
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.choose(env.bot, &[(provider, alpha, "")]).await;
        env.fakes.action("/run ls");
        env.fakes.plan(provider, TOKEN_A, "heed");
        let turn = env.say("copy it").await;
        turn.assert_reply("Looping. Stopped.");
        assert_eq!(turn.texts("ai_tool").len(), MAX_ALIKE, "{provider}");

        // The next reply starts anew.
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
/// finishes, failures in a row included. They count toward the total of 1000,
/// past which a call is refused and the model answers. Only going on for long
/// ends the turn.
#[tokio::test(flavor = "multi_thread")]
async fn searches_count_toward_the_total_which_leaves_a_last_answer() {
    let run = async |provider: &str| {
        let env = Env::start().await;
        env.fakes.action(&escaped(LISTS));
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.choose(env.bot, &[(provider, alpha, "")]).await;
        env.fakes.plan(provider, TOKEN_A, "searches");
        env.fakes.searches(30);
        let turn = env.say("research it").await;
        turn.assert_reply("searches done");
        assert_eq!(turn.texts("ai_tool").len(), 30, "{provider}");
        assert_eq!(turn.texts("error"), ["unavailable"; 5], "{provider}");
        assert!(told(&env, provider).is_empty());

        env.fakes.plan(provider, TOKEN_A, "spent");
        env.fakes.searches(1000);
        let turn = env.say("research everything").await;
        turn.assert_reply("searches done");
        assert_eq!(turn.texts("ai_tool").len(), 1000, "{provider}");
        let answers = told(&env, provider);
        assert_eq!(count(&answers, "runaway: too many tool calls"), 1);
        assert_eq!(answers.len(), 1, "{provider}");

        env.fakes.searches(1201);
        let turn = env.say("and all the rest").await;
        turn.assert_failed("runaway");
        assert!(turn.texts("ai_tool").len() <= 1200, "{provider}");
        env.fakes.assert_stopped(provider, "alpha").await;
        env.finish(&[]).await;
    };
    tokio::join!(run("codex"), run("claude"));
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
