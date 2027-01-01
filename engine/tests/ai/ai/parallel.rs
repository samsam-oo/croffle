//! Tool calls a CLI sends together, with fake CLIs of both providers and mock
//! nodes that answer only when told: calls that cannot affect each other run
//! at the same time, shown by each reaching its node while the other still
//! waits there; the others keep their order. Each outcome names its call, a
//! Stop ends them all, and calls that fail together leave the turn running.

use std::time::Duration;

use croffle_engine::auth::Kind;
use croffle_engine::channels::Channels;
use croffle_engine::chat::{Chat, schedule};
use croffle_engine::config::ApprovalMode;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::node_wire::{FILES, SCREEN, SHELL};
use croffle_engine::nodes::{self, Hub};
use serde_json::{Value, json};

use super::{Env, Turn, WAIT, wait_until};
use crate::fakes::TOKEN_A;
use crate::support::TestServer;
use crate::support::node::{Node, pair};

/// How long a call that must wait is given to reach its node by mistake.
const EARLY: Duration = Duration::from_millis(300);

/// An env whose bot answers with `provider` and sends `calls` together, and
/// its linked nodes.
struct Setup {
    env: Env,
    server: TestServer,
    nodes: Vec<(i64, Node)>,
}

impl Setup {
    /// `calls` gets the IDs of the `count` nodes.
    async fn start(
        provider: &str,
        mode: ApprovalMode,
        count: u8,
        calls: impl FnOnce(&[i64]) -> Vec<String>,
    ) -> Self {
        let mut env = Env::start().await;
        let hub = Hub::default();
        let state = AppState::with_nodes(env.pool.clone(), env.ai.clone(), hub.clone());
        let server = TestServer::serve(http::router(state), IngressPolicy::default()).await;
        env.chat = Chat::new(env.pool.clone(), env.events.clone(), env.ai.clone(), hub)
            .with_approval_mode(mode);
        let mut nodes = Vec::new();
        for host in 0..count {
            let node = pair(&env.pool, Kind::Node, 20 + host).await;
            nodes::grant(&env.pool, node.id, SHELL | FILES | SCREEN)
                .await
                .expect("grant");
            nodes.push((node.id, Node::connect(server.addr(), &node.key).await));
        }
        let (alpha, _) = env.signed_in(provider, "Alpha", TOKEN_A).await;
        env.choose(env.bot, &[(provider, alpha, "")]).await;
        env.fakes.plan(provider, TOKEN_A, "parallel");
        let ids: Vec<i64> = nodes.iter().map(|(id, _)| *id).collect();
        env.fakes.actions(&calls(&ids));
        Self { env, server, nodes }
    }

    async fn finish(self) {
        drop(self.nodes);
        self.server.stop().await;
        self.env.finish(&[]).await;
    }
}

/// The path or command of the next task `node` gets, with its ID.
async fn task(node: &mut Node) -> (u64, String) {
    let (id, _, arguments) = node.task().await;
    let what = arguments["path"].as_str().or(arguments["command"].as_str());
    (id, what.expect("a path or command").to_owned())
}

/// The next `count` tasks `node` gets while none of them is answered, by
/// path: calls that run together reach it in any order.
async fn together(node: &mut Node, count: usize) -> Vec<(u64, String)> {
    let mut tasks = Vec::new();
    for _ in 0..count {
        tasks.push(task(node).await);
    }
    tasks.sort_by(|one, two| one.1.cmp(&two.1));
    tasks
}

/// Nothing reaches `node` for a while.
async fn waits(node: &mut Node) {
    let early = tokio::time::timeout(EARLY, node.task()).await;
    assert!(early.is_err(), "{early:?}");
}

async fn done(task: tokio::task::JoinHandle<Result<(), croffle_engine::Fault>>) {
    let done = tokio::time::timeout(WAIT, task).await.expect("in time");
    assert_eq!(done.expect("send task joined"), Ok(()));
}

/// The call ID and text of each answer the CLI got, as they came.
fn answers(env: &Env, provider: &str) -> Vec<(String, String)> {
    env.fakes
        .lines(&format!("tool-{provider}-alpha"))
        .iter()
        .map(|line| {
            let reply: Value = serde_json::from_str(line).expect("JSON answer");
            let (id, text) = if provider == "codex" {
                let id = reply["id"].as_str().expect("request ID");
                (
                    id.trim_start_matches('t').to_owned(),
                    &reply["result"]["contentItems"][0]["text"],
                )
            } else {
                let reply = &reply["response"]["response"]["mcp_response"];
                // The first call is JSON-RPC request 2.
                let id = reply["id"].as_i64().expect("request ID") - 1;
                (id.to_string(), &reply["result"]["content"][0]["text"])
            };
            (id, text.as_str().expect("text").to_owned())
        })
        .collect()
}

/// The first event of each call and the outcomes, as logged.
fn calls(turn: &Turn) -> Vec<(&str, &str)> {
    turn.events
        .iter()
        .filter(|event| {
            ["ai_tool", "approval_requested", "result", "error"].contains(&event.kind.as_str())
        })
        .map(|event| (event.kind.as_str(), event.text.as_str()))
        .collect()
}

async fn reads_overlap(provider: &str) {
    let reads = |nodes: &[i64]| {
        ["a", "b"]
            .map(|path| format!("/read@{} {path}", nodes[0]))
            .to_vec()
    };
    let mut setup = Setup::start(provider, ApprovalMode::Auto, 1, reads).await;
    let before = setup.env.events.latest().await.expect("latest cursor");
    let turn = setup.env.spawn("read both");
    let (id, node) = &mut setup.nodes[0];
    let reads = together(node, 2).await;
    let [one, two] = &reads[..] else {
        unreachable!()
    };
    assert_eq!((one.1.as_str(), two.1.as_str()), ("a", "b"));
    node.answer(two.0, "of b", false).await;
    wait_until(|| answers(&setup.env, provider).len() == 1).await;
    node.answer(one.0, "of a", false).await;
    done(turn).await;

    let owned = |id: &str, text: &str| (id.to_owned(), text.to_owned());
    assert_eq!(
        answers(&setup.env, provider),
        [owned("2", "of b"), owned("1", "of a")]
    );
    let turn = Turn::after(&setup.env.events, before, setup.env.session).await;
    turn.assert_reply("tools done");
    let (a, b) = (format!("/read@{id} a"), format!("/read@{id} b"));
    assert_eq!(turn.texts("ai_tool"), [a.as_str(), b.as_str()]);
    assert_eq!(
        turn.outcomes(),
        [(b.as_str(), "of b"), (a.as_str(), "of a")]
    );
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_reads_sent_together_overlap() {
    reads_overlap("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_reads_sent_together_overlap() {
    reads_overlap("claude").await;
}

/// The CLI is told that calls may be sent together, only by a hint and in
/// words: nothing about a call's gate changes with it.
#[tokio::test(flavor = "multi_thread")]
async fn claude_may_schedule_the_tool_in_parallel() {
    let setup = Setup::start("claude", ApprovalMode::Auto, 0, |_| Vec::new()).await;
    setup.env.say("hello").await.assert_reply("tools done");
    let listed = setup.env.fakes.lines("mcp-claude-alpha").remove(2);
    let listed: Value = serde_json::from_str(&listed).expect("JSON answer");
    let tools = &listed["response"]["response"]["mcp_response"]["result"]["tools"];
    assert_eq!(tools[0]["annotations"], json!({"readOnlyHint": true}));
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_waits_for_the_reads_before_it_and_the_next_read_for_the_write() {
    let mixed = |nodes: &[i64]| {
        let node = nodes[0];
        vec![
            format!("/read@{node} a"),
            format!("/read@{node} b"),
            format!("/write@{node} a\nnew"),
            format!("/read@{node} a"),
        ]
    };
    for provider in ["codex", "claude"] {
        let mut setup = Setup::start(provider, ApprovalMode::Auto, 1, mixed).await;
        let before = setup.env.events.latest().await.expect("latest cursor");
        let turn = setup.env.spawn("change it");
        let (id, node) = &mut setup.nodes[0];
        let reads = together(node, 2).await;
        let [one, two] = &reads[..] else {
            unreachable!()
        };
        assert_eq!((one.1.as_str(), two.1.as_str()), ("a", "b"));
        waits(node).await;
        node.answer(one.0, "old a", false).await;
        waits(node).await;
        node.answer(two.0, "old b", false).await;
        let (write, name, arguments) = node.task().await;
        assert_eq!(
            (name.as_str(), arguments),
            ("write_file", json!({"path": "a", "content": "new"}))
        );
        waits(node).await;
        node.answer(write, "written", false).await;
        let last = task(node).await;
        assert_eq!(last.1, "a");
        node.answer(last.0, "new a", false).await;
        done(turn).await;

        let turn = Turn::after(&setup.env.events, before, setup.env.session).await;
        let (a, b) = (format!("/read@{id} a"), format!("/read@{id} b"));
        let write = format!("/write@{id} a\nnew");
        assert_eq!(
            calls(&turn),
            [
                ("ai_tool", a.as_str()),
                ("ai_tool", b.as_str()),
                ("result", "old a"),
                ("result", "old b"),
                ("ai_tool", write.as_str()),
                ("result", "written"),
                ("ai_tool", a.as_str()),
                ("result", "new a"),
            ],
            "{provider}"
        );
        assert_eq!(
            turn.outcomes(),
            [
                (a.as_str(), "old a"),
                (b.as_str(), "old b"),
                (write.as_str(), "written"),
                (a.as_str(), "new a")
            ]
        );
        setup.finish().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn writes_on_different_nodes_overlap() {
    let writes = |nodes: &[i64]| {
        nodes
            .iter()
            .map(|node| format!("/write@{node} a\nnew"))
            .collect()
    };
    let mut setup = Setup::start("codex", ApprovalMode::Auto, 2, writes).await;
    let before = setup.env.events.latest().await.expect("latest cursor");
    let turn = setup.env.spawn("change both");
    let mut waiting = Vec::new();
    for (_, node) in &mut setup.nodes {
        waiting.push(node.task().await.0);
    }
    for ((_, node), id) in setup.nodes.iter_mut().zip(waiting) {
        node.answer(id, "written", false).await;
    }
    done(turn).await;
    let turn = Turn::after(&setup.env.events, before, setup.env.session).await;
    turn.assert_reply("tools done");
    assert_eq!(turn.outcomes().len(), 2);
    setup.finish().await;
}

/// More reads of one node than it takes at once still all run: some wait
/// their turn, and a call of something else does not fail for it either.
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_never_asks_more_of_a_node_than_it_takes() {
    let reads = |nodes: &[i64]| {
        (0..7)
            .map(|file| format!("/read@{} {file}", nodes[0]))
            .collect()
    };
    let mut setup = Setup::start("claude", ApprovalMode::Auto, 1, reads).await;
    let before = setup.env.events.latest().await.expect("latest cursor");
    let turn = setup.env.spawn("read all");
    let node = &mut setup.nodes[0].1;
    let mut open = together(node, nodes::MAX_TASKS - 1).await;
    waits(node).await;
    for next in 0..7 {
        let (id, file) = open.remove(0);
        assert_eq!(file, next.to_string());
        node.answer(id, &file, false).await;
        if next + nodes::MAX_TASKS <= 7 {
            open.push(task(node).await);
        }
    }
    done(turn).await;
    let turn = Turn::after(&setup.env.events, before, setup.env.session).await;
    turn.assert_reply("tools done");
    assert!(turn.texts("error").is_empty(), "{:?}", turn.kinds());
    assert_eq!(turn.outcomes().len(), 7);
    setup.finish().await;
}

/// An approved call keeps its approval, and one beside it that needed none
/// names its own event, whichever ends first.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_that_waits_for_the_user_leaves_the_others_running() {
    let mixed = |nodes: &[i64]| {
        vec![
            format!("/run@{} rm -rf build", nodes[0]),
            format!("/read@{} a", nodes[1]),
        ]
    };
    let mut setup = Setup::start("codex", ApprovalMode::Manual, 2, mixed).await;
    let before = setup.env.events.latest().await.expect("latest cursor");
    let turn = setup.env.spawn("tidy up");
    let requested = setup.env.wait_for(before, "approval_requested").await;
    let (id, _) = task(&mut setup.nodes[1].1).await;
    setup.nodes[1].1.answer(id, "of a", false).await;
    wait_until(|| answers(&setup.env, "codex").len() == 1).await;
    let decided = setup
        .env
        .chat
        .decide(setup.env.device, requested.approval_id, true)
        .await;
    assert!(matches!(decided, Ok(None)), "{decided:?}");
    let (id, command) = task(&mut setup.nodes[0].1).await;
    assert_eq!(command, "rm -rf build");
    setup.nodes[0].1.answer(id, "gone", false).await;
    done(turn).await;

    let turn = Turn::after(&setup.env.events, before, setup.env.session).await;
    let read = format!("/read@{} a", setup.nodes[1].0);
    assert_eq!(turn.outcomes(), [(read.as_str(), "of a")]);
    let approved: Vec<_> = turn
        .events
        .iter()
        .filter(|event| event.kind == "result" && event.approval_id != 0)
        .map(|event| (event.approval_id, event.call_id, event.text.as_str()))
        .collect();
    assert_eq!(approved, [(requested.approval_id, 0, "gone")]);
    setup.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_ends_every_running_call_and_none_logs_an_outcome_after() {
    let mixed = |nodes: &[i64]| {
        vec![
            format!("/read@{} a", nodes[0]),
            format!("/read@{} b", nodes[0]),
            // Never starts.
            format!("/write@{} a\nnew", nodes[0]),
        ]
    };
    for provider in ["codex", "claude"] {
        let mut setup = Setup::start(provider, ApprovalMode::Auto, 1, mixed).await;
        let env = &setup.env;
        let before = env.events.latest().await.expect("latest cursor");
        let turn = env.spawn("read both");
        let node = &mut setup.nodes[0].1;
        let open = [task(node).await, task(node).await];
        let started = env.wait_for(before, "ai_started").await.cursor;
        env.chat
            .cancel(env.device, env.session, started)
            .await
            .expect("stop the turn");
        done(turn).await;
        env.fakes.assert_stopped(provider, "alpha").await;
        for (id, _) in open {
            node.answer(id, "too late", false).await;
        }
        // The next reply runs its calls, and only its own are logged.
        env.fakes.plan(provider, TOKEN_A, "reply");
        env.say("still there?").await;
        let log = Turn::after(&env.events, before, env.session).await;
        assert_eq!(log.texts("ai_tool").len(), 2, "{provider}");
        assert!(log.texts("result").is_empty(), "{:?}", log.kinds());
        assert!(log.texts("error").is_empty(), "{:?}", log.kinds());
        assert_eq!(log.texts("ai_cancelled"), [""], "{provider}");
        assert!(answers(env, provider).is_empty(), "{provider}");
        setup.finish().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_late_answer_allows_retry_of_a_failed_command_but_not_a_successful_one() {
    late_answer_replay("[exit status 0]").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_withheld_command_output_does_not_make_the_action_retryable() {
    late_answer_replay(concat!(
        "gh",
        "p_0123456789abcdefghijABCDEFGHIJ012345\n[exit status 0]",
    ))
    .await;
}

async fn late_answer_replay(success: &str) {
    let mut setup = Setup::start("claude", ApprovalMode::Auto, 1, |_| Vec::new()).await;
    let env = &setup.env;
    let (node, worker) = &mut setup.nodes[0];
    let first = format!("/run@{node} make prepare");
    let retry = format!("/run@{node} make publish");
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[
        first.clone(), retry.clone(),
        r#"/ask {"title":"Publish","questions":[{"id":"again","type":"boolean","title":"Retry?"}]}"#.to_owned(),
    ]);
    let before = env.events.latest().await.expect("cursor");
    let turn = env.spawn("Prepare and publish");
    for (expected, result) in [
        ("make prepare", success),
        ("make publish", "[exit status 2]"),
    ] {
        let (id, command) = task(worker).await;
        assert_eq!(command, expected);
        worker.answer(id, result, false).await;
    }
    let request = env.wait_for(before, "ask_requested").await.text;
    sqlx::query("UPDATE croffle.asking SET created_at = now() - interval '2 minutes'")
        .execute(&env.pool)
        .await
        .expect("release tool");
    done(turn).await;
    let response = env
        .post(
            "/api/asking",
            &json!({
                "request_id":request, "status":"answered",
                "answers":{"again":{"state":"answered","value":true}}
            }),
        )
        .await;
    assert_eq!(response.status, 200);
    env.fakes.actions(&[first, retry]);
    let chat = env.chat.clone();
    let pass = tokio::spawn(async move { schedule::pass(&chat, &Channels::default()).await });
    let (id, command) = tokio::time::timeout(WAIT, task(worker))
        .await
        .expect("retry");
    assert_eq!(command, "make publish");
    worker.answer(id, "[exit status 0]", false).await;
    assert_eq!(pass.await.expect("pass"), Ok(1));
    setup.finish().await;
}

/// The same command sent several times at once, which fails the same way
/// each time, ends only a turn that nobody watches, and only once.
#[tokio::test(flavor = "multi_thread")]
async fn a_repeated_command_failure_ends_only_an_unwatched_turn() {
    const FAILED: &str = "gone\n[exit status 2]";
    for provider in ["codex", "claude"] {
        let same = |nodes: &[i64]| vec![format!("/run@{} ls missing", nodes[0]); 8];
        let mut setup = Setup::start(provider, ApprovalMode::Auto, 1, same).await;
        setup.env.chat = setup.env.chat.clone().with_repeat_stop(Some(6));

        let turn = setup.env.spawn("list it");
        for _ in 0..8 {
            let (id, _) = task(&mut setup.nodes[0].1).await;
            setup.nodes[0].1.answer(id, FAILED, false).await;
        }
        done(turn).await;
        let watched = answers(&setup.env, provider);
        assert_eq!(watched.len(), 8, "{provider}");
        assert!(watched.iter().all(|(_, text)| text == FAILED), "{provider}");

        let env = &setup.env;
        sqlx::query(
            "WITH a AS (INSERT INTO croffle.approvals \
                 (session_id, requested_by, action, state, decided_by, decided_at) \
                 VALUES ($1, $2, '/schedule', 'approved', $2, now()) RETURNING id) \
             INSERT INTO croffle.schedules (session_id, device_id, approval_id, kind, body, \
                 due_at, zone, recurrence, bot_id) \
             SELECT $1, $2, id, 'prompt', 'list it', \
                 date_trunc('second', now()) - interval '1 second', 'UTC', 'once', $3 FROM a",
        )
        .bind(env.session)
        .bind(env.device)
        .bind(env.bot)
        .execute(&env.pool)
        .await
        .expect("add a due prompt");
        let before = env.events.latest().await.expect("latest cursor");
        let chat = env.chat.clone();
        let pass = tokio::spawn(async move { schedule::pass(&chat, &Channels::default()).await });
        for failure in 1..=6 {
            if failure == 6 {
                // The CLI has all it gets before the turn ends.
                wait_until(|| answers(&setup.env, provider).len() == 8 + 5).await;
            }
            let (id, _) = task(&mut setup.nodes[0].1).await;
            setup.nodes[0].1.answer(id, FAILED, false).await;
        }
        let passed = tokio::time::timeout(WAIT, pass).await.expect("in time");
        assert_eq!(passed.expect("pass joined"), Ok(1), "{provider}");

        let env = &setup.env;
        env.fakes.assert_stopped(provider, "alpha").await;
        let turn = Turn::after(&env.events, before, env.session).await;
        turn.assert_failed("runaway");
        assert_eq!(turn.texts("ai_failed"), ["runaway"], "{provider}");
        assert_eq!(turn.texts("result"), ["Command failed"; 6], "{provider}");
        assert!(turn.fallbacks().is_empty(), "{provider}");
        let answers = answers(env, provider);
        let noted: Vec<_> = answers.iter().filter(|(_, text)| text != FAILED).collect();
        assert_eq!((answers.len(), noted.len()), (13, 1), "{provider}");
        assert!(noted[0].1.starts_with(FAILED), "{provider}: {noted:?}");
        assert_eq!(env.ai_turn().await, None, "{provider}");

        env.fakes.plan(provider, TOKEN_A, "reply");
        let next = env.say("still there?").await;
        assert_eq!(next.terminal().0, "assistant", "{provider}");
        setup.finish().await;
    }
}

/// Each of them fails for itself: the model is told that calls keep failing,
/// and the turn goes on.
#[tokio::test(flavor = "multi_thread")]
async fn failing_calls_sent_together_leave_the_turn_running() {
    for provider in ["codex", "claude"] {
        // No such node.
        let reads = |_: &[i64]| (0..8).map(|file| format!("/read@999 {file}")).collect();
        let setup = Setup::start(provider, ApprovalMode::Auto, 0, reads).await;
        let turn = setup.env.say("read them").await;
        turn.assert_reply("tools done");
        let failed = turn.outcomes();
        assert_eq!(failed.len(), 8, "{provider}: {failed:?}");
        assert!(failed.iter().all(|(_, fault)| *fault == "invalid"));
        let answers = answers(&setup.env, provider);
        assert!(answers.iter().all(|(_, text)| text.starts_with("invalid")));
        let noted = answers.iter().filter(|(_, text)| text != "invalid");
        assert_eq!(noted.count(), 2, "{provider}: {answers:?}");
        setup.finish().await;
    }
}
