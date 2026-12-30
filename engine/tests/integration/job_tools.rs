//! `/job` of AI turns against a mock node link: a command starts without
//! waiting for its end, under the rules of the same `/run`, and is listed,
//! read, and stopped by the bot that started it. The passes of
//! [`job::pass`] record how it ended, also after an engine restart, and stop
//! it on its node once its device or grant is gone. The event log never gets
//! the command, its node, or its output, except where a device is asked to
//! approve exactly that command.

use croffle_engine::chat::{self, job};

use super::*;
use crate::support::{begun, chained};

/// Private but not credential-shaped, so only the fixed log texts keep it
/// out of the event log.
const ARGUMENT: &str = "private-argument-canary";
const OUTPUT: &str = "private-output-canary";

fn request(op: &Value) -> String {
    format!("/job {op}")
}

fn start(command: &str) -> String {
    request(&json!({"op": "start", "command": command}))
}

fn report(state: &str, output: &str) -> String {
    json!({"state": state, "output": output, "cut": false}).to_string()
}

fn exited(code: i32, output: &str) -> String {
    json!({"state": "exited", "code": code, "output": output, "cut": true}).to_string()
}

fn parsed(answer: Result<String, Fault>) -> Value {
    serde_json::from_str(&answer.expect("answer")).expect("answer is JSON")
}

/// The next call of `node`, which must be of `tool`: its ID and arguments.
async fn asked(node: &mut Node, tool: &str) -> (u64, Value) {
    let (id, name, arguments) = node.task().await;
    assert_eq!(name, tool, "{arguments}");
    (id, arguments)
}

impl Setup {
    /// Starts `command`, which needs no approval, and answers its ID and
    /// its key on the node.
    async fn started(&mut self, command: &str) -> (i64, String) {
        let task = self.spawn(self.turn, &start(command));
        let (id, arguments) = asked(&mut self.link, "shell_start").await;
        assert_eq!(arguments["command"], command);
        assert_eq!(arguments["seconds"], 24 * 60 * 60);
        let key = arguments["id"].as_str().expect("key").to_owned();
        self.link.answer(id, r#"{"state":"running"}"#, false).await;
        let answer = parsed(finished(task).await);
        let job = answer["id"].as_i64().expect("ID");
        assert_eq!(answer, json!({"id": job, "state": "running", "hours": 24}));
        (job, key)
    }

    /// A pass of the engine's worker in the background.
    fn pass(&self) -> JoinHandle<Result<(), Fault>> {
        let (pool, hub) = (self.pool().clone(), self.hub.clone());
        tokio::spawn(async move { job::pass(&pool, &hub).await })
    }

    /// A pass that finds the command `key` ended as `end`, which is asked
    /// twice: for the state, then for the output.
    async fn ends(&mut self, key: &str, end: &str) {
        let pass = self.pass();
        for tail in [0, 8 * 1024] {
            let (id, arguments) = asked(&mut self.link, "shell_poll").await;
            assert_eq!(arguments, json!({"id": key, "tail": tail}));
            self.link.answer(id, end, false).await;
        }
        assert_eq!(finished(pass).await, Ok(()));
    }

    /// The stored job `id`.
    async fn job(&self, id: i64) -> Option<Stored> {
        sqlx::query_as(
            "SELECT state, reason, settled, output FROM croffle.background_commands \
             WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(self.pool())
        .await
        .expect("read job")
    }

    /// Refuses the call `id` as a node does that does not know the tool or
    /// one of its arguments.
    async fn refuse(&mut self, id: u64, message: &str) {
        let refusal = json!({"jsonrpc": "2.0", "id": id,
            "error": {"code": -32602, "message": message}});
        self.link
            .send(Frame {
                kind: "result".to_owned(),
                id,
                text: refusal.to_string(),
                ..Frame::default()
            })
            .await;
    }

    fn read(&self, id: i64) -> JoinHandle<Result<String, Fault>> {
        self.spawn(self.turn, &request(&json!({"op": "read", "id": id})))
    }

    /// Checks that no event holds a private text.
    async fn nothing_leaked(&self) {
        let events: Vec<String> =
            sqlx::query_scalar("SELECT row_to_json(e)::text FROM croffle.events e")
                .fetch_all(self.pool())
                .await
                .expect("read events");
        for event in events {
            for private in [ARGUMENT, OUTPUT] {
                assert!(!event.contains(private), "{event}");
            }
        }
    }
}

/// State, reason, whether its end is settled, and output of a command.
type Stored = (String, Option<String>, bool, Option<String>);

fn ended(state: &str, output: Option<&str>) -> Option<Stored> {
    Some((state.to_owned(), None, false, output.map(str::to_owned)))
}

#[tokio::test]
async fn a_command_starts_at_once_and_is_listed_read_and_stopped() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, node) = (setup.device.id, setup.node.id);
    let command = format!("cargo test {ARGUMENT}");
    let (job, key) = setup.started(&command).await;
    assert!(
        key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit()),
        "{key}"
    );
    // The turn goes on meanwhile.
    setup.probe().await;

    let listed = parsed(setup.execute(&request(&json!({"op": "list"}))).await);
    let age = &listed["jobs"][0]["started_seconds_ago"];
    assert_eq!(
        listed,
        json!({"jobs": [{"id": job, "node": node, "state": "running", "command": command,
            "started_seconds_ago": age}]})
    );

    let task = setup.read(job);
    let (id, arguments) = asked(&mut setup.link, "shell_poll").await;
    assert_eq!(arguments, json!({"id": key, "tail": 12 * 1024}));
    setup
        .link
        .answer(id, &report("running", OUTPUT), false)
        .await;
    assert_eq!(
        parsed(finished(task).await),
        json!({"id": job, "node": node, "state": "running", "output": OUTPUT, "cut": false})
    );

    let task = setup.spawn(setup.turn, &request(&json!({"op": "stop", "id": job})));
    let (id, arguments) = asked(&mut setup.link, "shell_stop").await;
    assert_eq!(arguments, json!({"id": key}));
    setup.link.answer(id, r#"{"state":"stopped"}"#, false).await;
    assert_eq!(
        parsed(finished(task).await),
        json!({"id": job, "node": node, "state": "stopped", "reason": "request"})
    );
    assert_eq!(
        setup.job(job).await,
        Some(("stopped".to_owned(), Some("request".to_owned()), true, None)),
        "the bot knows how it ended"
    );

    let mut expected = Vec::new();
    for label in ["/job start", ECHO, "/job list", "/job read", "/job stop"] {
        expected.push(entry("ai_tool", 0, device, label));
        let outcome = if label == ECHO {
            "Command finished"
        } else {
            "ok"
        };
        expected.push(entry("result", 0, device, outcome));
    }
    assert_eq!(setup.log().await, expected);
    setup.nothing_leaked().await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_risky_command_waits_for_the_approval_of_exactly_that_command() {
    let mut setup = Setup::start().await;
    let (device, other, node) = (setup.device.id, setup.other.id, setup.node.id);
    // What `/run` runs without asking, `/job` does too.
    setup.started("echo hi").await;
    let quiet = setup.log().await.len();

    let command = "rm -rf \"build dir\"\nmake";
    let action = start(command);
    let shown = format!(
        r#"/job {{"op":"start","node":{node},"command":"rm -rf \"build dir\"\nmake","hours":24}}"#
    );
    let denied = setup.spawn(setup.turn, &action);
    let first = setup.pending(setup.turn, 0).await;
    assert_eq!(setup.chat.decide(other, first, false).await, Ok(None));
    assert_eq!(finished(denied).await, Err(Fault::Forbidden));

    let task = setup.spawn(setup.turn, &action);
    let approval = setup.pending(setup.turn, first).await;
    assert_eq!(setup.chat.decide(other, approval, true).await, Ok(None));
    let (id, arguments) = asked(&mut setup.link, "shell_start").await;
    assert_eq!(arguments["command"], command, "nothing ran before");
    setup.link.answer(id, r#"{"state":"running"}"#, false).await;
    let job = parsed(finished(task).await)["id"].as_i64().expect("ID");
    let sponsor: i64 =
        sqlx::query_scalar("SELECT device_id FROM croffle.background_commands WHERE id = $1")
            .bind(job)
            .fetch_one(setup.pool())
            .await
            .expect("read device");
    assert_eq!(sponsor, other, "it runs for the device that approved it");

    assert_eq!(
        setup.log().await[quiet..],
        [
            entry("approval_requested", first, device, &shown),
            entry("approval_denied", first, other, ""),
            entry("approval_requested", approval, device, &shown),
            entry("approval_approved", approval, other, ""),
            entry("result", approval, other, "ok"),
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_start_that_fails_says_so_and_never_runs_in_the_foreground() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let jobs = "SELECT count(*) FROM croffle.background_commands";

    // A node from before background commands knows no such tool.
    let task = setup.spawn(setup.turn, &start("make"));
    for _ in 0..2 {
        let (id, _) = asked(&mut setup.link, "shell_start").await;
        setup.refuse(id, "unknown tool").await;
    }
    let text = finished(task).await.expect("a tool error");
    assert!(
        text.starts_with("error: ") && text.contains("too old"),
        "{text}"
    );

    for (refusal, expected) in [
        (
            "root directory is unavailable",
            Ok("error: root directory is unavailable".to_owned()),
        ),
        (
            "too many background commands are running on this node",
            Err(Fault::Limited),
        ),
    ] {
        let task = setup.spawn(setup.turn, &start("make"));
        let (id, _) = asked(&mut setup.link, "shell_start").await;
        setup.link.answer(id, refusal, true).await;
        assert_eq!(finished(task).await, expected);
    }
    let left: i64 = sqlx::query_scalar(jobs)
        .fetch_one(setup.pool())
        .await
        .expect("count");
    assert_eq!(left, 0, "nothing started, nothing to look after");

    let credential = start(&format!("echo {}", fake_credential()));
    for (action, fault) in [
        (credential, Fault::Invalid),
        (start(" "), Fault::Invalid),
        (start("echo \0"), Fault::Invalid),
        (request(&json!({"op": "start"})), Fault::Invalid),
        (
            request(&json!({"op": "start", "node": 0, "command": "ls"})),
            Fault::Invalid,
        ),
        (
            request(&json!({"op": "start", "node": setup.node.id + 100, "command": "ls"})),
            Fault::Invalid,
        ),
        (
            request(&json!({"op": "start", "command": "ls", "wait": true})),
            Fault::Invalid,
        ),
        (
            request(&json!({"op": "start", "command": "ls", "hours": 0})),
            Fault::Invalid,
        ),
        (
            request(&json!({"op": "start", "command": "ls", "hours": 169})),
            Fault::Invalid,
        ),
        (request(&json!({"op": "read", "id": 1})), Fault::Invalid),
        (request(&json!({"op": "poll", "id": 1})), Fault::Invalid),
        ("/job".to_owned(), Fault::Invalid),
    ] {
        assert_eq!(setup.execute(&action).await, Err(fault), "{action}");
    }

    // Nothing of all this reached the node.
    setup.probe().await;
    setup.harness.finish().await;
}

/// Whatever kind of chat it is and whatever started the turn, `/job` starts
/// commands, however deep the turn is in its chain.
#[tokio::test]
async fn every_chat_and_turn_starts_commands() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    chained(setup.pool(), setup.turn, setup.turn, 4).await;
    setup.started("make first").await;
    for channel in [false, true] {
        setup.session = sqlx::query_scalar(
            "INSERT INTO croffle.sessions \
                 (bot_id, is_primary, title, channel_only, connected_app) \
             VALUES ($1, false, 'Others', $2, NOT $2) RETURNING id",
        )
        .bind(setup.bot)
        .bind(channel)
        .fetch_one(setup.pool())
        .await
        .expect("add the chat");
        setup.turn = setup.start_turn(setup.bot, setup.session).await;
        setup.started("make").await;
    }
    setup.harness.finish().await;
}

/// The turn at the end of a command may start the next one, but not for good:
/// each counts for the root they share, though none is a step deeper.
#[tokio::test]
async fn commands_that_follow_each_other_end() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let root = setup.turn;
    // What the user's own turn starts is not counted.
    let (_, mut key) = setup.started("make").await;
    assert_eq!(begun(setup.pool(), root).await, 0);
    for step in 1..=24 {
        setup.ends(&key, &exited(1, "try again")).await;
        setup.turn = setup.start_turn(setup.bot, setup.session).await;
        chained(setup.pool(), setup.turn, root, 0).await;
        (_, key) = setup.started("make").await;
        assert_eq!(begun(setup.pool(), root).await, step);
    }
    setup.ends(&key, &exited(1, "try again")).await;
    setup.turn = setup.start_turn(setup.bot, setup.session).await;
    chained(setup.pool(), setup.turn, root, 0).await;
    // Refused before the user is asked, too.
    for approvals in [json!({}), json!({ "commands": "manual" })] {
        sqlx::query(
            "INSERT INTO croffle.settings (key, value) VALUES ($1, $2) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
        )
        .bind(format!("bot.{}.approvals", setup.bot))
        .bind(approvals)
        .execute(setup.pool())
        .await
        .expect("store approvals");
        assert_eq!(setup.execute(&start("make")).await, Err(Fault::Limited));
    }
    let commands: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.background_commands")
        .fetch_one(setup.pool())
        .await
        .expect("count commands");
    assert_eq!((commands, begun(setup.pool(), root).await), (25, 24));
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_time_limit_reaches_the_node_and_an_older_one_keeps_its_hour() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let long = request(&json!({"op": "start", "command": "make", "hours": 168}));
    let task = setup.spawn(setup.turn, &long);
    let (id, arguments) = asked(&mut setup.link, "shell_start").await;
    assert_eq!(arguments["seconds"], 7 * 24 * 60 * 60);
    setup.link.answer(id, r#"{"state":"running"}"#, false).await;
    let answer = parsed(finished(task).await);
    assert_eq!(
        answer,
        json!({"id": answer["id"], "state": "running", "hours": 168})
    );

    // A node that knows no `seconds` refuses them before it starts anything.
    let hour = request(&json!({"op": "start", "command": "make", "hours": 1}));
    for (action, told) in [(long, true), (hour, false)] {
        let task = setup.spawn(setup.turn, &action);
        let (id, first) = asked(&mut setup.link, "shell_start").await;
        setup.refuse(id, "unknown argument").await;
        let (id, second) = asked(&mut setup.link, "shell_start").await;
        assert_eq!(second, json!({"id": first["id"], "command": "make"}));
        setup.link.answer(id, r#"{"state":"running"}"#, false).await;
        let answer = parsed(finished(task).await);
        assert_eq!(answer["hours"], 1, "{answer}");
        let note = answer["note"].as_str().unwrap_or_default();
        assert_eq!(note.contains("after 1 hour"), told, "{answer}");
    }
    let running: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.background_commands WHERE state = 'running'",
    )
    .fetch_one(setup.pool())
    .await
    .expect("count");
    assert_eq!(running, 3);
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_bot_runs_four_and_sees_only_its_own() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let mut jobs = Vec::new();
    for _ in 0..job::MAX_RUNNING {
        jobs.push(setup.started("make").await);
    }
    assert_eq!(setup.execute(&start("make")).await, Err(Fault::Limited));

    let (other, session, turn) = setup.chat_of("other").await;
    for op in ["read", "stop"] {
        let action = request(&json!({"op": op, "id": jobs[0].0}));
        let call = setup.spawn_in(other, session, turn, &action);
        assert_eq!(finished(call).await, Err(Fault::Invalid), "{op}");
    }
    let list = setup.spawn_in(other, session, turn, &request(&json!({"op": "list"})));
    assert_eq!(parsed(finished(list).await), json!({"jobs": []}));

    // One that ended makes room.
    let task = setup.read(jobs[0].0);
    let (id, _) = asked(&mut setup.link, "shell_poll").await;
    setup.link.answer(id, &exited(2, "no rule"), false).await;
    assert_eq!(
        parsed(finished(task).await),
        json!({"id": jobs[0].0, "node": setup.node.id, "state": "failed", "exit_status": 2,
            "output": "no rule", "cut": true})
    );
    setup.started("make").await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn passes_record_the_end_also_after_a_restart_and_a_lost_command() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (done, done_key) = setup.started(&format!("make {ARGUMENT}")).await;
    let pass = setup.pass();
    let (id, arguments) = asked(&mut setup.link, "shell_poll").await;
    assert_eq!(
        arguments,
        json!({"id": done_key, "tail": 0}),
        "no output is moved while it runs"
    );
    setup.link.answer(id, &report("running", ""), false).await;
    assert_eq!(finished(pass).await, Ok(()));
    assert_eq!(setup.job(done).await, ended("running", None));

    // A restarted engine knows it from the table; the node links again.
    let (gone, _) = setup.started("make gone").await;
    chat::recover(setup.pool()).await.expect("recover");
    let hub = Hub::default();
    let ai = Ai::new(std::env::temp_dir().join("croffle-ai-unused"));
    let state = AppState::with_nodes(setup.pool().clone(), ai, hub.clone());
    let server = TestServer::serve(router(state), IngressPolicy::default()).await;
    let old = std::mem::replace(&mut setup.hub, hub);
    // Offline, nothing is concluded.
    assert_eq!(finished(setup.pass()).await, Ok(()));
    assert_eq!(setup.job(done).await, ended("running", None));
    setup.link = Node::connect(server.addr(), &setup.node.key).await;
    let pass = setup.pass();
    for _ in 0..2 {
        let (id, arguments) = asked(&mut setup.link, "shell_poll").await;
        assert_eq!(arguments["id"], done_key);
        setup.link.answer(id, &exited(0, OUTPUT), false).await;
    }
    let (id, _) = asked(&mut setup.link, "shell_poll").await;
    setup.link.answer(id, "no such command", true).await;
    assert_eq!(finished(pass).await, Ok(()));
    assert_eq!(setup.job(done).await, ended("succeeded", Some(OUTPUT)));
    assert_eq!(setup.job(gone).await, ended("lost", None));
    setup.nothing_leaked().await;
    drop(old);
    server.stop().await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_withdrawn_grant_or_device_stops_the_command_on_the_node() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (job, key) = setup.started("make").await;
    // Open to no bot any more, though the link keeps its shell.
    let node = setup.node.id;
    setup
        .hub
        .set_scopes(
            setup.pool(),
            setup.other.id,
            node,
            SHELL | FILES | SCREEN,
            0,
            Some(Some(Vec::new())),
        )
        .await
        .expect("close the node");
    let answer = parsed(finished(setup.read(job)).await);
    assert_eq!(answer["output"], Value::Null, "{answer}");
    let pass = setup.pass();
    let (id, arguments) = asked(&mut setup.link, "shell_stop").await;
    assert_eq!(arguments, json!({"id": key}));
    setup
        .link
        .answer(id, &report("stopped", OUTPUT), false)
        .await;
    assert_eq!(finished(pass).await, Ok(()));
    assert_eq!(
        setup.job(job).await,
        Some(("stopped".to_owned(), Some("access".to_owned()), false, None)),
        "without the output the bot may not see any more"
    );

    setup
        .hub
        .set_scopes(
            setup.pool(),
            setup.other.id,
            node,
            SHELL | FILES | SCREEN,
            0,
            Some(None),
        )
        .await
        .expect("open the node");
    let (job, key) = setup.started("make").await;
    Auth::new(setup.pool().clone())
        .revoke(setup.device.id)
        .await
        .expect("revoke");
    let pass = setup.pass();
    let (id, arguments) = asked(&mut setup.link, "shell_stop").await;
    assert_eq!(arguments, json!({"id": key}));
    // Not answered properly: the next pass tries again.
    setup.link.answer(id, "busy", true).await;
    assert_eq!(finished(pass).await, Ok(()));
    let pass = setup.pass();
    let (id, _) = asked(&mut setup.link, "shell_stop").await;
    setup.link.answer(id, r#"{"state":"stopped"}"#, false).await;
    assert_eq!(finished(pass).await, Ok(()));
    let (state, ..) = setup.job(job).await.expect("job");
    assert_eq!(state, "stopped");

    // A removed node can tell nothing any more.
    let left: i64 = sqlx::query_scalar(
        "UPDATE croffle.background_commands SET state = 'running', reason = NULL, \
             ended_at = NULL WHERE id = $1 RETURNING id",
    )
    .bind(job)
    .fetch_one(setup.pool())
    .await
    .expect("run again");
    Auth::new(setup.pool().clone())
        .revoke(node)
        .await
        .expect("remove node");
    assert_eq!(finished(setup.pass()).await, Ok(()));
    let (state, ..) = setup.job(left).await.expect("job");
    assert_eq!(state, "lost");
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_node_that_hangs_holds_back_no_other_node_and_a_stop_is_made_up_for() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let first_node = setup.node.id;
    let (hung, _) = setup.started("make").await;

    let second = pair(setup.pool(), Kind::Node, 9).await;
    nodes::grant(setup.pool(), second.id, SHELL)
        .await
        .expect("grant");
    let mut link = Node(
        connect_async(format!("ws://{}/node", setup.harness.addr()))
            .await
            .expect("upgrade accepted")
            .0,
    );
    link.send(Frame {
        kind: "auth".to_owned(),
        text: second.key.clone(),
        scopes: SHELL,
        ..Frame::default()
    })
    .await;
    assert_eq!(link.next().await.kind, "ready");
    // Two nodes now: one has to be named.
    assert_eq!(setup.execute(&start("make")).await, Err(Fault::Conflict));
    let action = request(&json!({"op": "start", "node": second.id, "command": "make"}));
    let task = setup.spawn(setup.turn, &action);
    let (id, _) = asked(&mut link, "shell_start").await;
    link.answer(id, r#"{"state":"running"}"#, false).await;
    let quick = parsed(finished(task).await)["id"].as_i64().expect("ID");

    let pass = setup.pass();
    for _ in 0..2 {
        let (id, _) = asked(&mut link, "shell_poll").await;
        link.answer(id, &exited(0, ""), false).await;
    }
    tokio::time::timeout(Duration::from_secs(5), async {
        while setup.job(quick).await != ended("succeeded", None) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("recorded while the other node says nothing");
    assert!(!pass.is_finished());
    pass.abort();

    // The hung node goes away. The bot's stop is kept for its return.
    setup.link.0.close(None).await.expect("close");
    tokio::time::timeout(WAIT, async {
        loop {
            let online = setup.hub.nodes(setup.pool()).await.expect("nodes");
            if online
                .iter()
                .any(|node| node.id == first_node && !node.online)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("offline");
    let read = parsed(finished(setup.read(hung)).await);
    assert_eq!(
        read,
        json!({"id": hung, "node": first_node, "state": "running", "output": null,
            "online": false})
    );
    let stop = request(&json!({"op": "stop", "id": hung}));
    assert_eq!(
        parsed(setup.execute(&stop).await),
        json!({"id": hung, "node": first_node, "state": "stopping", "reason": "request"})
    );
    setup.link = Node::connect(setup.harness.addr(), &setup.node.key).await;
    let pass = setup.pass();
    let (id, _) = asked(&mut setup.link, "shell_stop").await;
    setup.link.answer(id, r#"{"state":"stopped"}"#, false).await;
    assert_eq!(finished(pass).await, Ok(()));
    let (state, reason, ..) = setup.job(hung).await.expect("job");
    assert_eq!(
        (state.as_str(), reason.as_deref()),
        ("stopped", Some("request"))
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_start_without_an_answer_is_stopped_and_credentials_are_withheld() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let task = setup.spawn(setup.turn, &start("make"));
    let (_, arguments) = asked(&mut setup.link, "shell_start").await;
    let key = arguments["id"].clone();
    setup.link.0.close(None).await.expect("close");
    assert_eq!(finished(task).await, Err(Fault::Unavailable));
    setup.link = Node::connect(setup.harness.addr(), &setup.node.key).await;
    let pass = setup.pass();
    let (id, arguments) = asked(&mut setup.link, "shell_stop").await;
    assert_eq!(arguments, json!({"id": key}), "it may have started");
    setup.link.answer(id, "no such command", true).await;
    assert_eq!(finished(pass).await, Ok(()));
    let settled: bool =
        sqlx::query_scalar("SELECT settled AND state = 'lost' FROM croffle.background_commands")
            .fetch_one(setup.pool())
            .await
            .expect("read job");
    assert!(settled, "the bot was told that it failed");

    let (job, key) = setup.started("make").await;
    let secret = fake_credential();
    setup.ends(&key, &exited(1, &secret)).await;
    assert_eq!(setup.job(job).await, ended("failed", None));
    let task = setup.read(job);
    let (id, _) = asked(&mut setup.link, "shell_poll").await;
    setup.link.answer(id, &exited(1, &secret), false).await;
    let answer = parsed(finished(task).await);
    assert_eq!(
        answer,
        json!({"id": job, "node": setup.node.id, "state": "failed", "exit_status": 1,
            "output": null, "withheld": true})
    );
    setup.harness.finish().await;
}
