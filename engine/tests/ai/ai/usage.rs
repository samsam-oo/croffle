//! Usage records of AI runs, and the size at which Claude Code is told to
//! compact during a turn.

use super::*;

const WINDOW: &str = "CLAUDE_CODE_AUTO_COMPACT_WINDOW";

#[derive(Debug, sqlx::FromRow)]
struct Run {
    id: i64,
    kind: String,
    outcome: String,
    bot_id: Option<i64>,
    session_id: Option<i64>,
    turn_id: Option<i64>,
    account_id: Option<i64>,
    model: String,
    effort: Option<String>,
    calls: Option<i64>,
    input_tokens: Option<i64>,
    cache_write_tokens: Option<i64>,
    cache_read_tokens: Option<i64>,
    output_tokens: Option<i64>,
    reasoning_tokens: Option<i64>,
    context_tokens: Option<i64>,
    window_tokens: Option<i64>,
    tool_calls: i64,
    complete: Option<bool>,
    in_order: bool,
}

impl Run {
    /// Fresh input, cache writes and reads, output, and reasoning.
    fn tokens(&self) -> [Option<i64>; 5] {
        [
            self.input_tokens,
            self.cache_write_tokens,
            self.cache_read_tokens,
            self.output_tokens,
            self.reasoning_tokens,
        ]
    }
}

/// The first `count` records but those of `helper` runs, which name chats
/// in the background; a record is written beside the reply.
async fn runs(env: &Env, count: usize) -> Vec<Run> {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let runs: Vec<Run> = sqlx::query_as(
            "SELECT *, started_at <= ended_at AS in_order FROM croffle.ai_usage \
             WHERE kind <> 'helper' ORDER BY started_at, id",
        )
        .fetch_all(&env.pool)
        .await
        .expect("read usage records");
        assert!(runs.len() <= count, "{runs:?}");
        if runs.len() == count {
            assert!(runs.iter().all(|run| run.in_order), "{runs:?}");
            return runs;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{count} records: {runs:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// The parts of `run` in order: beside the conversation or not, the model,
/// and [`Run::tokens`].
async fn parts(env: &Env, run: &Run) -> Vec<(bool, String, [Option<i64>; 5])> {
    type Row = (
        bool,
        String,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT side, model, input_tokens, cache_write_tokens, cache_read_tokens, \
                output_tokens, reasoning_tokens \
         FROM croffle.ai_usage_parts WHERE run_id = $1 AND NOT fast AND NOT long ORDER BY part",
    )
    .bind(run.id)
    .fetch_all(&env.pool)
    .await
    .expect("read usage parts");
    rows.into_iter()
        .map(|(side, model, input, write, read, output, reasoning)| {
            (side, model, [input, write, read, output, reasoning])
        })
        .collect()
}

fn started(turn: &Turn) -> Option<i64> {
    let started = turn.events.iter().find(|event| event.kind == "ai_started");
    started.map(|event| event.cursor)
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_runs_add_up_their_calls_once() {
    let env = Env::start().await;
    let (account, _) = env.signed_in("claude", "Claude", TOKEN_A).await;
    env.choose(env.bot, &[("claude", account, "")]).await;
    env.fakes.plan("claude", TOKEN_A, "metered");
    let first = env.say("first").await;
    first.assert_reply("metered reply");
    // The next one resumes the session, on the CLI prepared for it.
    let second = env.say("second").await;
    second.assert_reply("metered reply");
    for (run, turn) in runs(&env, 2).await.iter().zip([&first, &second]) {
        assert_eq!((run.kind.as_str(), run.outcome.as_str()), ("chat", "ok"));
        assert_eq!(
            (run.bot_id, run.session_id, run.turn_id, run.account_id),
            (
                Some(env.bot),
                Some(env.session),
                started(turn),
                Some(account)
            )
        );
        // The CLI's default model, by the name the CLI gave it.
        assert_eq!((run.model.as_str(), &run.effort), ("fake", &None));
        assert_eq!(run.calls, Some(2));
        assert_eq!(
            run.tokens(),
            [Some(30), Some(300), Some(3000), Some(100), None]
        );
        assert_eq!(run.context_tokens, Some(2280), "the last call alone");
        assert_eq!(run.window_tokens, Some(200_000));
        assert_eq!(run.tool_calls, 0);
        // The CLI's own totals lack the cache, so nothing can be compared.
        assert_eq!(run.complete, Some(false));
        let all = (false, "fake".to_owned(), run.tokens());
        assert_eq!(parts(&env, run).await, [all]);
    }
    env.finish(&[]).await;
}

/// What the CLI used beside the conversation counts once, in the run that
/// used it, although its totals go on over every process of the session.
#[tokio::test(flavor = "multi_thread")]
async fn a_resumed_claude_run_counts_only_its_own_side_calls() {
    let env = Env::start().await;
    let (account, _) = env.signed_in("claude", "Claude", TOKEN_A).await;
    env.choose(env.bot, &[("claude", account, "")]).await;
    env.fakes.plan("claude", TOKEN_A, "metered-side");
    env.say("first").await.assert_reply("metered reply");
    env.say("second").await.assert_reply("metered reply");
    for run in runs(&env, 2).await {
        assert_eq!((run.calls, run.complete), (Some(2), Some(true)));
        assert_eq!(
            run.tokens(),
            [Some(363), Some(300), Some(3000), Some(133), None]
        );
        let main = [Some(30), Some(300), Some(3000), Some(100), None];
        let side = [Some(333), Some(0), Some(0), Some(33), None];
        assert_eq!(
            parts(&env, &run).await,
            [
                (false, "fake".to_owned(), main),
                (true, "claude-haiku-4-5".to_owned(), side)
            ]
        );
    }
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_codex_run_counts_the_compaction_its_total_leaves_out() {
    let env = Env::start().await;
    let (account, _) = env.signed_in("codex", "Codex", TOKEN_A).await;
    env.choose(env.bot, &[("codex", account, "gpt-fake")]).await;
    env.fakes.plan("codex", TOKEN_A, "metered-compact");
    env.say("first").await.assert_reply("metered reply");
    env.say("second").await.assert_reply("metered reply");
    let runs = runs(&env, 2).await;
    assert_eq!((runs[0].calls, runs[0].complete), (Some(2), Some(true)));
    assert_eq!(
        runs[0].tokens(),
        [Some(240), None, Some(1060), Some(90), Some(15)]
    );
    let part = |side, tokens| (side, "fake".to_owned(), tokens);
    assert_eq!(
        parts(&env, &runs[0]).await,
        [
            part(false, [Some(140), None, Some(260), Some(40), Some(10)]),
            part(true, [Some(100), None, Some(800), Some(50), Some(5)]),
        ]
    );
    // The resumed thread goes on in the same file.
    let second = [Some(100), None, Some(700), Some(80), Some(8)];
    assert_eq!((runs[1].calls, runs[1].complete), (Some(1), Some(true)));
    assert_eq!(runs[1].tokens(), second);
    assert_eq!(parts(&env, &runs[1]).await, [part(false, second)]);
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_runs_leave_out_repeats_and_the_threads_earlier_turns() {
    let env = Env::start().await;
    let (account, _) = env.signed_in("codex", "Codex", TOKEN_A).await;
    env.choose(env.bot, &[("codex", account, "gpt-fake")]).await;
    env.fakes.plan("codex", TOKEN_A, "metered");
    env.say("first").await.assert_reply("metered reply");
    env.say("second").await.assert_reply("metered reply");
    let runs = runs(&env, 2).await;
    assert_eq!(runs[0].calls, Some(2));
    assert_eq!(
        runs[0].tokens(),
        [Some(140), None, Some(260), Some(40), Some(10)]
    );
    assert_eq!(runs[0].context_tokens, Some(330));
    assert_eq!(runs[1].calls, Some(1));
    assert_eq!(
        runs[1].tokens(),
        [Some(100), None, Some(700), Some(80), Some(8)]
    );
    assert!(runs.iter().all(|run| run.model == "gpt-fake"));
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn failed_and_cancelled_runs_are_recorded_and_unknown_use_stays_unknown() {
    let env = Env::start().await;
    let (alpha, _) = env.signed_in("claude", "Alpha", TOKEN_A).await;
    let (bravo, _) = env.signed_in("codex", "Bravo", TOKEN_B).await;
    let (out, _) = env.account("codex", "Signed out").await;
    env.choose(
        env.bot,
        &[
            ("codex", out, ""),
            ("claude", alpha, ""),
            ("codex", bravo, ""),
        ],
    )
    .await;
    env.fakes.plan("claude", TOKEN_A, "limit");
    let turn = env.say("hello").await;
    turn.assert_reply("Hello from bravo\n\nBye.");
    let first = runs(&env, 2).await;
    // The signed-out account got no prompt and has no record.
    for (run, (outcome, account)) in first.iter().zip([("failed", alpha), ("ok", bravo)]) {
        assert_eq!(run.outcome, outcome);
        assert_eq!(run.account_id, Some(account));
        assert_eq!(run.turn_id, started(&turn));
        assert_eq!(run.tokens(), [None; 5]);
        assert!(parts(&env, run).await.is_empty());
        assert_eq!((run.calls, run.context_tokens), (None, None));
    }

    env.choose(env.bot, &[("claude", alpha, "")]).await;
    env.fakes.plan("claude", TOKEN_A, "metered-hang");
    let before = env.events.latest().await.expect("latest cursor");
    let task = env.spawn("stop this");
    env.wait_for(before, "ai_delta").await;
    let turn = env.wait_for(before, "ai_started").await.cursor;
    assert_eq!(env.chat.cancel(env.device, env.session, turn).await, Ok(()));
    let sent = tokio::time::timeout(WAIT, task).await.expect("stopped");
    assert_eq!(sent.expect("joined"), Ok(()));
    let cancelled = runs(&env, 3).await.pop().expect("a third record");
    assert_eq!(cancelled.outcome, "cancelled");
    assert_eq!(cancelled.turn_id, Some(turn));
    assert_eq!(cancelled.calls, Some(1));
    assert_eq!(
        cancelled.tokens(),
        [Some(10), Some(100), Some(1000), Some(1), None]
    );
    assert_eq!(cancelled.complete, Some(false));

    // A removed account leaves its records behind, without itself.
    assert_eq!(env.remove(alpha).await.status, 200);
    let kept: Vec<_> = runs(&env, 3).await.iter().map(|r| r.account_id).collect();
    assert_eq!(kept, [None, Some(bravo), None]);
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_hits_its_time_limit_is_recorded_as_failed() {
    let env = Env::with_limits(IDLE, Duration::from_secs(3)).await;
    let (account, _) = env.signed_in("claude", "Claude", TOKEN_A).await;
    env.choose(env.bot, &[("claude", account, "")]).await;
    env.fakes.plan("claude", TOKEN_A, "metered-hang");
    env.say("hello").await.assert_failed("unavailable");
    let run = runs(&env, 1).await.pop().expect("a record");
    assert_eq!((run.outcome.as_str(), run.calls), ("failed", Some(1)));
    assert_eq!(run.complete, Some(false));
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn records_name_what_a_run_was_for() {
    let env = Env::start().await;
    let (account, _) = env.signed_in("claude", "Claude", TOKEN_A).await;
    let (second, _) = env.bot("Second").await;
    let (guest, _) = env.bot("Guest").await;
    for bot in [env.bot, second, guest] {
        env.choose(bot, &[("claude", account, "")]).await;
    }
    env.fakes.title("Greeting");
    env.fakes.plan("claude", TOKEN_A, "metered");
    env.say("hello").await.assert_reply("metered reply");
    let made = env
        .post(
            "/api/chat/tree",
            &json!({"op": "chat", "bot_id": env.bot, "members": [env.bot, second],
                "title": "New chat", "folder_id": null}),
        )
        .await;
    assert_eq!(made.status, 200, "{made:?}");
    let room = serde_json::from_str::<Value>(&made.body).expect("JSON")["id"]
        .as_i64()
        .expect("group ID");
    env.say_in(room, "also @Guest and you?").await;
    env.say_in(room, "@Second hello").await;
    let told: Vec<_> = runs(&env, 3)
        .await
        .into_iter()
        .map(|run| (run.kind, run.bot_id, run.session_id, run.input_tokens))
        .collect();
    let run = |kind: &str, bot, session| (kind.to_owned(), Some(bot), Some(session), Some(30));
    assert_eq!(
        told,
        [
            run("chat", env.bot, env.session),
            run("guest", guest, room),
            run("group", second, room),
        ]
    );

    // Naming the group was the engine's own run, for no bot.
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let helper: Vec<(String, Option<i64>, Option<i64>)> = sqlx::query_as(
            "SELECT outcome, bot_id, session_id FROM croffle.ai_usage WHERE kind = 'helper'",
        )
        .fetch_all(&env.pool)
        .await
        .expect("read helper records");
        if !helper.is_empty() {
            assert_eq!(helper, [("ok".to_owned(), None, None)]);
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "a helper record");
        tokio::time::sleep(POLL).await;
    }
    env.finish(&[]).await;
}

/// The size of the last chat run of `provider`.
fn window(env: &Env, provider: &str) -> Option<String> {
    let vars = env.fakes.env(provider, "alpha");
    assert!(!vars.is_empty(), "a run of {provider}");
    vars.into_iter()
        .find_map(|(name, value)| (name == WINDOW).then_some(value))
}

/// The size reaches a turn, the CLI prepared for the next one, and the
/// fork that compacts, by the model each runs, and never Codex.
#[tokio::test(flavor = "multi_thread")]
async fn every_claude_run_gets_its_models_window_and_codex_none() {
    let env = Env::start().await;
    let (claude, _) = env.signed_in("claude", "Claude", TOKEN_A).await;
    let (codex, _) = env.signed_in("codex", "Codex", TOKEN_A).await;
    env.choose(env.bot, &[("claude", claude, "claude-opus-5-6")])
        .await;
    env.fakes.plan("claude", TOKEN_A, "metered");
    env.say("first").await.assert_reply("metered reply");
    // The process that answered has a turn record since before its reply;
    // the prepared one, which may have started already, has none.
    wait_until(|| {
        let pid = last_line(&env, "pid-claude-alpha");
        let turn = env.fakes.record(&format!("run-claude-alpha-{pid}-turn"));
        !pid.is_empty() && turn.is_empty()
    })
    .await;
    let prepared = last_line(&env, "pid-claude-alpha");
    assert_eq!(window(&env, "claude").as_deref(), Some("1000000"));
    env.say("second").await.assert_reply("metered reply");
    assert!(
        env.fakes
            .record(&format!("run-claude-alpha-{prepared}-turn"))
            .contains("second"),
        "answered by the prepared process"
    );

    env.say_with("third", "claude", "claude-sonnet-5-5")
        .await
        .assert_reply("metered reply");
    // Whichever ran last, that turn or the process prepared after it.
    assert_eq!(window(&env, "claude").as_deref(), Some("200000"));

    env.fakes.plan("claude", TOKEN_A, "hot");
    env.fakes.open_gate();
    // This much context is compacted a second after the reply.
    env.say("fourth").await.assert_reply("answer seven");
    wait_until(|| !env.fakes.lines("fork-claude-alpha").is_empty()).await;
    let fork = env.fakes.record("env-claude-alpha-fork");
    assert!(
        fork.lines().any(|line| line == format!("{WINDOW}=1000000")),
        "{fork}"
    );
    let compaction = runs(&env, 5).await.pop().expect("a fifth record");
    assert_eq!(compaction.kind, "compaction");
    assert_eq!(compaction.outcome, "ok");
    assert_eq!(
        (compaction.bot_id, compaction.session_id, compaction.turn_id),
        (Some(env.bot), Some(env.session), None)
    );
    assert_eq!(compaction.tokens(), [None; 5], "the CLI reported none");

    env.choose(env.bot, &[("codex", codex, "")]).await;
    env.say("fifth")
        .await
        .assert_reply("Hello from alpha\n\nBye.");
    assert_eq!(window(&env, "codex"), None);
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_engine_setting_wins_over_the_model_or_leaves_it_to_the_cli() {
    let env = Env::start().await;
    let (account, _) = env.signed_in("claude", "Claude", TOKEN_A).await;
    env.choose(env.bot, &[("claude", account, "claude-opus-5-6")])
        .await;
    for (value, expected) in [
        ("150000", Some("150000")),
        ("5", Some("100000")),
        ("off", None),
        ("auto", None),
        ("lots", Some("1000000")),
    ] {
        let ai = env.ai.clone().with_autocompact(value);
        let (tx, mut pieces) = tokio::sync::mpsc::channel(8);
        let drain = tokio::spawn(async move { while pieces.recv().await.is_some() {} });
        ai.run(&env.pool, env.bot, env.session, "hello", None, tx)
            .await
            .expect("a reply");
        drain.await.expect("drained");
        assert_eq!(window(&env, "claude").as_deref(), expected, "{value}");
    }
    env.finish(&[]).await;
}
