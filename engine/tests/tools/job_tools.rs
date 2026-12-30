//! `/job` of AI turns against a mock node link: a command starts without
//! waiting for its end, under the rules of the same `/run`, and is listed,
//! read, and stopped by the bot that started it. The passes of
//! [`job::pass`] record how it ended, also after an engine restart, and stop
//! it on its node once its device or grant is gone. Devices follow it by its
//! `job_state` events and list, read, and stop it over RPC without the bot.
//! The event log never gets the command, its node, or its output, except where
//! a device is asked to approve exactly that command.

use croffle_engine::chat::{self, job};

use super::*;
use crate::support::{RawResponse, begun, chained, request as get, request_with_body};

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
        let (pool, hub, events) = (self.pool().clone(), self.hub.clone(), self.events.clone());
        tokio::spawn(async move { job::pass(&pool, &hub, &events).await })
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

    /// The log without the `job_state` events.
    async fn calls(&self) -> Vec<(String, i64, i64, String)> {
        let mut log = self.log().await;
        log.retain(|(kind, ..)| kind != "job_state");
        log
    }

    /// The `job_state` events of the chat: actor and content.
    async fn states(&self) -> Vec<(i64, Value)> {
        self.log()
            .await
            .into_iter()
            .filter(|(kind, ..)| kind == "job_state")
            .map(|(_, _, actor, text)| (actor, serde_json::from_str(&text).expect("JSON")))
            .collect()
    }

    /// The actors and states of [`Setup::states`] for the command `id`.
    async fn steps(&self, id: i64) -> Vec<(i64, String)> {
        let states = self.states().await.into_iter();
        states
            .filter(|(_, state)| state["id"] == id)
            .map(|(actor, state)| (actor, state["state"].as_str().expect("state").to_owned()))
            .collect()
    }

    /// Sends `method path` with the device key `key` in the background.
    fn send(&self, method: &'static str, path: &str, key: &str) -> JoinHandle<RawResponse> {
        let (addr, path) = (self.harness.addr(), format!("/api/jobs{path}"));
        let bearer = format!("Authorization: Bearer {key}");
        tokio::spawn(async move {
            if method == "GET" {
                return get(addr, method, &path, &[&bearer]).await;
            }
            let headers = [bearer.as_str(), "Content-Type: application/json"];
            request_with_body(addr, method, &path, &headers, "{}").await
        })
    }

    /// What another device than the one the commands run for gets.
    fn app(&self, method: &'static str, path: &str) -> JoinHandle<RawResponse> {
        self.send(method, path, &self.other.key)
    }

    /// The IDs of the listed commands.
    async fn listed(&self, query: &str) -> Vec<i64> {
        let listing = body(self.app("GET", query)).await;
        assert!(listing["cursor"].as_i64() > Some(0), "{listing}");
        let jobs = listing["jobs"].as_array().expect("jobs");
        jobs.iter()
            .map(|job| job["id"].as_i64().expect("ID"))
            .collect()
    }

    /// The log of the command `id` when its node says `report` of it.
    async fn log_of(&mut self, id: i64, report: &str) -> Value {
        let log = self.app("GET", &format!("/{id}"));
        let (call, arguments) = asked(&mut self.link, "shell_poll").await;
        assert_eq!(arguments["tail"], 12 * 1024);
        self.link.answer(call, report, false).await;
        body(log).await
    }

    /// Closes the node's link and waits until the engine sees that.
    async fn offline(&mut self) {
        self.link.0.close(None).await.expect("close");
        tokio::time::timeout(WAIT, async {
            loop {
                let nodes = self.hub.nodes(self.pool()).await.expect("nodes");
                if nodes
                    .iter()
                    .any(|node| node.id == self.node.id && !node.online)
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("offline");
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

/// The JSON of an accepted request.
async fn body(sent: JoinHandle<RawResponse>) -> Value {
    let response = sent.await.expect("request");
    assert_eq!(response.status, 200, "{response:?}");
    serde_json::from_str(&response.body).expect("JSON")
}

/// Output and why there is none in the log of a command: `cut`, `withheld`,
/// and `online` follow it.
fn shown(log: &Value) -> Value {
    json!([log["output"], log["cut"], log["withheld"], log["online"]])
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
    assert_eq!(setup.calls().await, expected);
    setup.nothing_leaked().await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_risky_command_waits_for_the_approval_of_exactly_that_command() {
    let mut setup = Setup::start().await;
    let (device, other, node) = (setup.device.id, setup.other.id, setup.node.id);
    // What `/run` runs without asking, `/job` does too.
    setup.started("echo hi").await;
    let quiet = setup.calls().await.len();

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
        setup.calls().await[quiet..],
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
             ON CONFLICT (workspace_id, key) DO UPDATE SET value = EXCLUDED.value",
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
        while setup.job(quick).await != ended("succeeded", Some("")) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("recorded while the other node says nothing");
    assert!(!pass.is_finished());
    pass.abort();

    // The hung node goes away. The bot's stop is kept for its return.
    setup.offline().await;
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
    assert_eq!(setup.states().await, [], "no device is told of it");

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

#[tokio::test]
async fn devices_follow_a_named_command_and_see_nothing_private() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, node) = (setup.device.id, setup.node.id);
    let command = format!("make {ARGUMENT}");
    let name = " 사이트\u{202e} 전체\n링크 \u{200b} 검사\u{7} ";
    let action = request(&json!({"op": "start", "command": command, "name": name}));
    let task = setup.spawn(setup.turn, &action);
    let (id, arguments) = asked(&mut setup.link, "shell_start").await;
    let key = arguments["id"].as_str().expect("key").to_owned();
    setup.link.answer(id, r#"{"state":"running"}"#, false).await;
    let job = parsed(finished(task).await)["id"].as_i64().expect("ID");

    let name = "사이트 전체 링크 검사";
    let states = setup.states().await;
    let started = states[0].1["started"].as_i64().expect("start");
    assert_eq!(
        states,
        [(
            device,
            json!({"id": job, "state": "running", "name": name, "started": started})
        )]
    );
    let listed = parsed(setup.execute(&request(&json!({"op": "list"}))).await);
    assert_eq!(listed["jobs"][0]["name"], name);

    let chats = async |setup: &Setup| {
        let bearer = format!("Authorization: Bearer {}", setup.other.key);
        let tree = get(setup.harness.addr(), "GET", "/api/chat/tree", &[&bearer]).await;
        assert_eq!(tree.status, 200, "{tree:?}");
        tree.body
    };
    let before = chats(&setup).await;
    setup.ends(&key, &exited(0, OUTPUT)).await;
    assert_eq!(chats(&setup).await, before, "the chat does not move");
    let states = setup.states().await;
    let ended = states[1].1["ended"].as_i64().expect("end");
    assert!(ended >= started);
    assert_eq!(
        states[1..],
        [(
            device,
            json!({"id": job, "state": "succeeded", "name": name, "started": started,
                "ended": ended})
        )]
    );
    setup.nothing_leaked().await;

    // The app is told the end even once the device is gone.
    let (job, _) = setup.started("make").await;
    Auth::new(setup.pool().clone())
        .revoke(node)
        .await
        .expect("remove node");
    assert_eq!(finished(setup.pass()).await, Ok(()));
    assert_eq!(
        setup.steps(job).await,
        [(device, "running".to_owned()), (device, "lost".to_owned())]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_name_is_short_and_no_credential_and_else_the_command_stands_for_it() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let secret = json!({"op": "start", "command": "make", "name": fake_credential()});
    assert_eq!(setup.execute(&request(&secret)).await, Err(Fault::Invalid));
    let long = "빌드".repeat(40);
    let script = format!("\n  set -e  # {}\nmake", "x".repeat(60));
    for (command, name, expected) in [
        ("make", Some(long.as_str()), "빌드".repeat(30)),
        ("make", Some(" \u{200b}\n"), "make".to_owned()),
        // Nothing after it in the event may turn it into a credential.
        (
            "make",
            Some("Rotate the api_key:"),
            "Rotate the api_key:".to_owned(),
        ),
        (&script, None, format!("set -e # {}…", "x".repeat(51))),
    ] {
        let task = setup.spawn(
            setup.turn,
            &request(&json!({"op": "start", "command": command, "name": name})),
        );
        let (id, arguments) = asked(&mut setup.link, "shell_start").await;
        let key = arguments["id"].as_str().expect("key").to_owned();
        setup.link.answer(id, r#"{"state":"running"}"#, false).await;
        parsed(finished(task).await);
        let listing = body(setup.app("GET", "")).await;
        assert_eq!(listing["jobs"][0]["name"], expected);
        setup.ends(&key, &exited(0, "")).await;
    }
    setup.harness.finish().await;
}

#[tokio::test]
async fn the_app_stops_a_command_without_a_turn_also_on_an_offline_node() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, other) = (setup.device.id, setup.other.id);
    let step = |actor: i64, state: &str| (actor, state.to_owned());
    let stopped = Some(("stopped".to_owned(), Some("user".to_owned()), true, None));

    let (job, key) = setup.started("make").await;
    let stop = setup.app("POST", &format!("/{job}/stop"));
    let (id, arguments) = asked(&mut setup.link, "shell_stop").await;
    assert_eq!(arguments, json!({"id": key}));
    setup.link.answer(id, r#"{"state":"stopped"}"#, false).await;
    let answer = body(stop).await;
    assert_eq!(
        (
            &answer["id"],
            &answer["state"],
            &answer["session_id"],
            &answer["bot_id"]
        ),
        (
            &json!(job),
            &json!("stopped"),
            &json!(setup.session),
            &json!(setup.bot)
        )
    );
    assert_eq!(setup.job(job).await, stopped, "its end starts no turn");
    assert_eq!(
        setup.steps(job).await,
        [
            step(device, "running"),
            step(other, "stopping"),
            step(other, "stopped")
        ]
    );
    // Once more changes nothing.
    assert_eq!(
        body(setup.app("POST", &format!("/{job}/stop"))).await,
        answer
    );

    // It ended by itself first: the bot hears of that, with the output.
    let (job, _) = setup.started("make").await;
    let stop = setup.app("POST", &format!("/{job}/stop"));
    let (id, _) = asked(&mut setup.link, "shell_stop").await;
    setup.link.answer(id, &exited(0, ""), false).await;
    let (id, _) = asked(&mut setup.link, "shell_poll").await;
    setup.link.answer(id, &exited(0, OUTPUT), false).await;
    assert_eq!(body(stop).await["state"], "succeeded");
    assert_eq!(setup.job(job).await, ended("succeeded", Some(OUTPUT)));

    let (job, _) = setup.started("make").await;
    setup.offline().await;
    for _ in 0..2 {
        let answer = body(setup.app("POST", &format!("/{job}/stop"))).await;
        assert_eq!(answer["state"], "stopping", "{answer}");
    }
    assert_eq!(
        parsed(
            setup
                .execute(&request(&json!({"op": "stop", "id": job})))
                .await
        ),
        json!({"id": job, "node": setup.node.id, "state": "stopping", "reason": "user"})
    );
    setup.link = Node::connect(setup.harness.addr(), &setup.node.key).await;
    let pass = setup.pass();
    let (id, _) = asked(&mut setup.link, "shell_stop").await;
    setup.link.answer(id, r#"{"state":"stopped"}"#, false).await;
    assert_eq!(finished(pass).await, Ok(()));
    assert_eq!(setup.job(job).await, stopped);
    assert_eq!(
        setup.steps(job).await,
        [
            step(device, "running"),
            step(other, "stopping"),
            step(device, "stopped")
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn the_app_tells_apart_why_a_log_is_empty_and_leaves_the_end_to_the_bot() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (secret, command) = (fake_credential(), format!("make {ARGUMENT}"));
    let (talks, _) = setup.started(&command).await;
    let log = setup.log_of(talks, &report("running", OUTPUT)).await;
    assert_eq!(shown(&log), json!([OUTPUT, false, false, true]));
    assert_eq!(
        (&log["command"], &log["job"]["state"]),
        (&json!(command), &json!("running"))
    );
    let log = setup.log_of(talks, &report("running", "")).await;
    assert_eq!(shown(&log), json!(["", false, false, true]));
    let log = setup.log_of(talks, &report("running", &secret)).await;
    assert_eq!(shown(&log), json!([null, false, true, true]));

    // The app learns of the end first. That is none of the bot's reading.
    let log = setup.log_of(talks, &exited(1, OUTPUT)).await;
    assert_eq!(log["job"]["state"], "failed");
    assert!(log["job"]["ended_at_ms"].is_i64(), "{log}");
    assert_eq!(setup.job(talks).await, ended("failed", Some(OUTPUT)));

    let (silent, key) = setup.started("make").await;
    setup.ends(&key, &exited(0, "")).await;
    let (hides, key) = setup.started("make").await;
    setup.ends(&key, &exited(0, &secret)).await;
    let (stopped, _) = setup.started("make").await;
    let stop = setup.app("POST", &format!("/{stopped}/stop"));
    let (id, _) = asked(&mut setup.link, "shell_stop").await;
    setup.link.answer(id, r#"{"state":"stopped"}"#, false).await;
    body(stop).await;
    let (runs, _) = setup.started("make").await;

    // Without the node there is what was stored.
    setup.offline().await;
    let stored =
        async |setup: &Setup, id: i64| shown(&body(setup.app("GET", &format!("/{id}"))).await);
    assert_eq!(
        stored(&setup, talks).await,
        json!([OUTPUT, true, false, false])
    );
    assert_eq!(
        stored(&setup, silent).await,
        json!(["", true, false, false])
    );
    assert_eq!(
        stored(&setup, hides).await,
        json!([null, false, true, false])
    );
    assert_eq!(
        stored(&setup, stopped).await,
        json!([null, false, false, false])
    );
    assert_eq!(
        stored(&setup, runs).await,
        json!([null, false, false, false])
    );

    // A day later it is gone, whatever it was.
    sqlx::query(
        "UPDATE croffle.background_commands SET created_at = created_at - interval '2 days', \
             ended_at = ended_at - interval '2 days'",
    )
    .execute(setup.pool())
    .await
    .expect("age");
    assert_eq!(finished(setup.pass()).await, Ok(()));
    for id in [talks, silent, hides] {
        let output = &stored(&setup, id).await;
        assert_eq!(
            (&output[0], &output[2]),
            (&json!(null), &json!(false)),
            "{id}"
        );
    }
    setup.nothing_leaked().await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn lists_hold_what_devices_may_see() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let home = setup.session;
    let (done, key) = setup.started("make").await;
    setup.ends(&key, &exited(0, "")).await;
    let (first, _) = setup.started("make").await;
    let mut hidden = 0;
    let mut elsewhere = (0, 0);
    for channel in [true, false] {
        let session: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
             VALUES ($1, false, 'Others', $2) RETURNING id",
        )
        .bind(setup.bot)
        .bind(channel)
        .fetch_one(setup.pool())
        .await
        .expect("add the chat");
        let turn = setup.start_turn(setup.bot, session).await;
        let task = setup.spawn_in(setup.bot, session, turn, &start("make"));
        let (id, _) = asked(&mut setup.link, "shell_start").await;
        setup.link.answer(id, r#"{"state":"running"}"#, false).await;
        let job = parsed(finished(task).await)["id"].as_i64().expect("ID");
        if channel {
            hidden = job;
            assert_eq!(
                setup
                    .app("GET", &format!("?session_id={session}"))
                    .await
                    .expect("request")
                    .status,
                400
            );
        } else {
            elsewhere = (job, session);
        }
    }
    // Not confirmed by the node yet.
    let starting: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.background_commands \
             (session_id, bot_id, turn, device_id, node_id, node_job, command) \
         SELECT session_id, bot_id, turn, device_id, node_id, md5('starting'), command \
         FROM croffle.background_commands WHERE id = $1 RETURNING id",
    )
    .bind(first)
    .fetch_one(setup.pool())
    .await
    .expect("add command");

    assert_eq!(setup.listed("").await, [first, elsewhere.0]);
    assert_eq!(
        setup.listed(&format!("?session_id={home}")).await,
        [done, first]
    );
    assert_eq!(
        setup.listed(&format!("?session_id={}", elsewhere.1)).await,
        [elsewhere.0]
    );
    for (method, path) in [
        ("GET", format!("/{hidden}")),
        ("GET", format!("/{starting}")),
        ("GET", "/0".to_owned()),
        ("GET", format!("/{}", i64::MAX)),
        ("GET", "?session_id=0".to_owned()),
        ("GET", format!("?session_id={home}&session_id={home}")),
        ("GET", "?chat=1".to_owned()),
        ("POST", format!("/{hidden}/stop")),
        ("POST", format!("/{starting}/stop")),
    ] {
        let response = setup.app(method, &path).await.expect("request");
        assert!(response.is_rpc(), "{method} {path}: {response:?}");
        response.assert_json(400, r#"{"error":"invalid"}"#);
    }

    // Non-numeric paths cannot represent an RPC target. Assert their actual
    // HTTP retirement separately from the invalid structured calls above.
    crate::support::raw_request(
        setup.harness.addr(),
        "GET",
        "/api/jobs/x",
        &[&format!("Authorization: Bearer {}", setup.other.key)],
    )
    .await
    .assert_json(404, r#"{"error":"not_found"}"#);

    // Only for a device that is still paired.
    let revoked = setup.other.key.clone();
    Auth::new(setup.pool().clone())
        .revoke(setup.other.id)
        .await
        .expect("revoke");
    for (key, status) in [(revoked, 401), (setup.node.key.clone(), 403)] {
        for (method, path) in [
            ("GET", String::new()),
            ("GET", format!("/{first}")),
            ("POST", format!("/{first}/stop")),
        ] {
            let response = setup.send(method, &path, &key).await.expect("request");
            assert_eq!(response.status, status, "{method} {path}");
        }
    }
    assert_eq!(setup.job(first).await, ended("running", None));
    setup.harness.finish().await;
}
