//! `ask`, with which a connected app chats with its bot, through the real
//! MCP endpoint: with `questions:ask` alone, a message of the app runs
//! with the bot's context, tools and approvals, like a message typed in
//! croffle, in one ordinary direct chat per connection that the user sees, writes in, and stops like any other.
//! It needs a consent of its own, and ends with it. The turns run on the
//! fake Claude Code CLI in its chat mode, like those of [`crate::ai`].

use croffle_engine::events::Events;
use croffle_engine::node_wire::{Frame, SHELL, decode, encode};
use croffle_engine::nodes;
use croffle_proto::MAX_CHAT_TEXT_BYTES;
use croffle_proto::v1;
use croffle_proto::v1::envelope::Payload;
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use super::*;
use crate::fakes::{Model, TOKEN_B};

/// The one permission a chat needs.
const CHAT: [&str; 1] = ["questions:ask"];
/// A command the risk classifier gates.
const RISKY: &str = "/run rm -rf build";
/// Long enough for the engine to notice that a client hung up.
const HUNG_UP: Duration = Duration::from_millis(500);

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// What `ask` answers to a message that was answered.
struct Answer {
    /// Cursor of the app's message.
    id: i64,
    text: String,
    session: i64,
}

impl Env {
    async fn try_ask(&self, access: &str, text: &str) -> Result<Value, String> {
        self.try_tool(access, "ask", json!({ "text": text })).await
    }

    async fn ask(&self, access: &str, text: &str) -> Answer {
        let answer = self
            .try_ask(access, text)
            .await
            .unwrap_or_else(|fault| panic!("ask: {fault}"));
        let fields = answer.as_object().expect("an answer");
        assert_eq!(fields.len(), 3, "{answer}");
        Answer {
            id: answer["id"].as_i64().expect("message ID"),
            text: answer["answer"].as_str().expect("answer").to_owned(),
            session: answer["session_id"].as_i64().expect("chat ID"),
        }
    }

    /// Stores the approval policy of `Alpha`: `commands` for risky node
    /// commands, automatic for everything else.
    async fn commands(&self, commands: &str) {
        let approvals = json!({
            "commands": commands, "computer": "auto", "channels": "auto", "soul": "auto",
            "skills": "auto", "schedules": "auto", "bots": "auto", "mcp": "auto",
            "mcp_setup": "auto", "manage": "auto",
        });
        let policy = json!({ "bot_id": self.alpha, "approvals": approvals });
        let saved = self.post("/api/ai/approvals", &policy).await;
        assert_eq!(saved.status, 200, "{saved:?}");
    }

    /// Every chat the device lists.
    async fn chats(&self) -> Vec<Value> {
        let bearer = format!("Authorization: Bearer {}", self.key);
        let addr = self.harness.addr();
        let response = support::request(addr, "GET", "/api/chat/tree", &[&bearer]).await;
        body(&response, 200)["chats"]
            .as_array()
            .expect("chats")
            .clone()
    }

    /// The whole log of the chat `session`.
    async fn log(&self, session: i64) -> Vec<v1::Event> {
        let events = Events::new(self.harness.pool.clone());
        let (mut log, mut cursor) = (Vec::new(), 0);
        loop {
            let page = events.page(cursor).await.expect("read events");
            let Some(last) = page.last() else { return log };
            cursor = last.cursor;
            log.extend(page.into_iter().filter(|event| event.session_id == session));
        }
    }

    /// Waits until `ready`.
    async fn until(&self, what: &str, ready: impl AsyncFn() -> bool) {
        let deadline = tokio::time::Instant::now() + WAIT;
        while !ready().await {
            assert!(tokio::time::Instant::now() < deadline, "{what} in time");
            tokio::time::sleep(POLL).await;
        }
    }

    /// Waits until the CLI took up `turns` chat turns.
    async fn running(&self, turns: usize) {
        self.until("a turn", async || {
            self.fakes.lines("threads-claude").len() == turns
        })
        .await;
    }

    /// Waits until the chats hold `messages` messages.
    async fn said(&self, messages: i64) {
        self.until("a message", async || {
            self.count("SELECT count(*) FROM croffle.events WHERE kind = 'user'")
                .await
                == messages
        })
        .await;
    }

    /// Changes what the connection `grant` to `Alpha` may do.
    async fn permit(&self, grant: i64, fields: Value) {
        let mut change = json!({ "id": grant });
        for (name, value) in fields.as_object().expect("fields") {
            change[name] = value.clone();
        }
        self.manage(self.alpha, "permissions", change).await;
    }

    /// Asserts that no turn or approval is left open, and that the CLI of
    /// the last turn is gone.
    async fn settled_down(&self) {
        self.fakes.assert_stopped("claude", "alpha").await;
        for open in [
            "SELECT count(*) FROM croffle.sessions WHERE ai_turn IS NOT NULL",
            "SELECT count(*) FROM croffle.approvals WHERE state = 'pending'",
        ] {
            assert_eq!(self.count(open).await, 0, "{open}");
        }
    }
}

/// The kinds of `log`, streamed pieces aside.
fn kinds(log: &[v1::Event]) -> Vec<&str> {
    log.iter()
        .map(|event| event.kind.as_str())
        .filter(|kind| *kind != "ai_delta")
        .collect()
}

/// The kind and text of the last event of `log`.
fn ending(log: &[v1::Event]) -> (&str, &str) {
    let last = log.last().expect("events");
    (&last.kind, &last.text)
}

/// The user's croffle app, on the socket every device has.
struct App(crate::support::log::Client);

impl App {
    /// Connects the paired device, past everything already in the log.
    async fn open(env: &Env) -> Self {
        let events = Events::new(env.harness.pool.clone());
        Self(
            crate::support::log::Client::connect(
                env.harness.addr(),
                &env.key,
                events.latest().await.expect("latest cursor"),
            )
            .await
            .0,
        )
    }

    async fn send(&mut self, payload: Payload) {
        self.0.send(payload).await;
    }

    async fn say(&mut self, session: i64, text: &str) {
        self.send(Payload::SendChat(v1::SendChat {
            session_id: session,
            text: text.to_owned(),
            model_override: None,
            image_ids: Vec::new(),
            file_ids: Vec::new(),
            reply_to: 0,
        }))
        .await;
    }

    async fn decide(&mut self, approval: i64, approve: bool) {
        self.send(Payload::Decide(v1::Decide {
            approval_id: approval,
            approve,
        }))
        .await;
    }

    /// The next event of `kind` the app is shown.
    async fn shown(&mut self, kind: &str) -> v1::Event {
        loop {
            match self.0.next().await {
                Payload::Event(event) if event.kind == kind => return event,
                Payload::Error(error) => panic!("{error:?} instead of {kind}"),
                _ => {}
            }
        }
    }
}

/// A mock node that may run commands.
struct Node(Ws);

impl Node {
    async fn link(env: &Env) -> Self {
        let (id, key) = pair(&env.harness, Kind::Node).await;
        nodes::grant(&env.harness.pool, id, SHELL)
            .await
            .expect("grant the shell");
        let (ws, _) = connect_async(format!("ws://{}/node", env.harness.addr()))
            .await
            .expect("upgrade accepted");
        let mut node = Self(ws);
        node.send(Frame {
            kind: "auth".to_owned(),
            text: key,
            scopes: SHELL,
            ..Frame::default()
        })
        .await;
        assert_eq!(node.next().await.kind, "ready");
        node
    }

    async fn send(&mut self, frame: Frame) {
        let bytes = encode(&frame).expect("valid frame");
        self.0
            .send(Message::Binary(bytes.into()))
            .await
            .expect("send frame");
    }

    async fn next(&mut self) -> Frame {
        loop {
            let message = tokio::time::timeout(WAIT, self.0.next())
                .await
                .expect("frame in time")
                .expect("link open")
                .expect("valid frame");
            if let Message::Binary(bytes) = message {
                return decode(&bytes).expect("valid frame");
            }
        }
    }

    /// Takes the next command, which must be `command`, and answers `output`.
    async fn runs(&mut self, command: &str, output: &str) {
        let task = self.next().await;
        let call: Value = serde_json::from_str(&task.text).expect("task is JSON");
        assert_eq!(
            call["params"],
            json!({ "name": "shell", "arguments": { "command": command } })
        );
        let content = json!([{ "type": "text", "text": output }]);
        let result = json!({
            "jsonrpc": "2.0",
            "id": task.id,
            "result": { "content": content, "isError": false },
        });
        self.send(Frame {
            kind: "result".to_owned(),
            id: task.id,
            text: result.to_string(),
            ..Frame::default()
        })
        .await;
    }
}

/// With `questions:ask` alone, an app reaches a direct chat's tools, web
/// tools included, and context. Its chat stands in the list with the whole
/// exchange.
#[tokio::test(flavor = "multi_thread")]
async fn an_ask_is_an_ordinary_direct_chat_turn() {
    const QUESTION: &str = "What is left to do?";
    let env = Env::start().await;
    env.sign_in().await;
    env.remember(env.alpha, "Deploys run on Fridays.").await;
    let skill = json!({
        "title": "Release check", "summary": "Before every release.",
        "content": "Read the changelog first.", "metadata": { "kind": "skill" },
    });
    let skill = env.document(env.alpha, "create", skill).await;
    let context = env.document(env.alpha, "context", json!({})).await;
    let memory = &context["memory"];
    let edit = json!({
        "op": "edit", "id": memory["id"], "version": memory["version"],
        "content": "Deploys run on Mondays.",
    });
    let enable = json!({ "op": "enable", "id": skill["id"], "version": skill["version"] });
    let task = json!({ "op": "create", "title": "Renew the domain" });
    let note = json!({ "op": "write", "version": 0, "content": "Only in this chat." });
    env.fakes.actions(&[
        format!("/doc {edit}"),
        format!("/skill {enable}"),
        format!("/task {task}"),
        format!("/thread {note}"),
        r#"/nodes {"op":"list"}"#.to_owned(),
    ]);
    env.fakes.plan("claude", TOKEN_A, "tools");

    let worker = env.connect(env.alpha, &CHAT).await;
    assert_eq!(env.offered(&worker.access).await, ["ask", "get_profile"]);
    let query = json!({ "query": "deploys" });
    env.denied(&worker.access, "search_knowledge", query, "forbidden")
        .await;
    let before = env.chats().await;
    let done = env.ask(&worker.access, "Set everything up.").await;
    assert_eq!(done.text, "tools done");

    // Every call worked, and did what it does in any chat.
    let calls = env.fakes.lines("tool-claude-alpha");
    assert_eq!(calls.len(), 5, "{calls:?}");
    for call in &calls {
        assert!(!call.contains(r#""isError":true"#), "{call}");
    }
    let context = env.document(env.alpha, "context", json!({})).await;
    assert_eq!(context["memory"]["content"], "Deploys run on Mondays.");
    let tasks = "SELECT count(*) FROM croffle.documents d \
         JOIN croffle.bots b ON b.id = d.bot_id AND b.name = 'Alpha' \
         WHERE d.title = 'Renew the domain' AND d.metadata->>'kind' = 'task'";
    assert_eq!(env.count(tasks).await, 1);
    let noted = "SELECT id FROM croffle.sessions WHERE notes = 'Only in this chat.'";
    assert_eq!(env.count(noted).await, done.session);

    // The chat is new, listed, and holds the exchange; the inbox does not.
    let chats = env.chats().await;
    assert_eq!(chats.len(), before.len() + 1, "one chat, made when needed");
    let chat = chats.last().expect("the new chat");
    assert_eq!(chat["id"], done.session);
    assert_eq!(chat["bot_id"], env.alpha);
    assert_eq!(chat["members"], json!([]));
    assert_eq!(chat["title"], "MCP · Example Agent");
    let marked = "SELECT id FROM croffle.sessions WHERE connected_app";
    assert_eq!(env.count(marked).await, done.session, "the only one marked");
    assert_eq!(chat["archived"], false);
    let log = env.log(done.session).await;
    assert_eq!(log[0].kind, "user");
    assert_eq!(log[0].cursor, done.id);
    assert_eq!(log[0].text, "Set everything up.");
    assert_eq!(log[0].actor_id, env.device);
    assert_eq!(ending(&log), ("assistant", "tools done"));
    assert_eq!(env.items().await, 0, "no copy in the inbox");

    // The same message, typed in croffle and asked by an app.
    env.fakes.plan("claude", TOKEN_A, "reply");
    // What the engine offered the last turn over MCP: the answers to
    // `initialize`, `notifications/initialized`, and `tools/list`.
    let offered = || {
        let mut answers = env.fakes.lines("mcp-claude-alpha");
        answers.split_off(answers.len() - 3)
    };
    let primary: i64 =
        sqlx::query_scalar("SELECT id FROM croffle.sessions WHERE bot_id = $1 AND is_primary")
            .bind(env.alpha)
            .fetch_one(&env.harness.pool)
            .await
            .expect("the bot's own chat");
    env.fakes.forget_runs();
    let mut app = App::open(&env).await;
    app.say(primary, QUESTION).await;
    app.shown("assistant").await;
    let (typed, typed_tools) = (env.fakes.runs(), offered());
    env.fakes.forget_runs();
    let asker = env.connect(env.alpha, &CHAT).await;
    let asked = env.ask(&asker.access, QUESTION).await;
    assert_eq!(asked.text, "Hello from alpha");
    let runs = env.fakes.runs();
    // Another chat exists, but this generic request has no shared subject.
    assert!(!runs[0].0.contains("<croffle-recall>"), "{runs:?}");
    assert_eq!(runs, typed);
    assert_eq!(offered(), typed_tools);
    assert_eq!(
        env.fakes.lines("web-claude-alpha"),
        ["live", "live", "live"]
    );

    let [(prompt, guidance)] = typed.as_slice() else {
        panic!("one turn: {typed:?}");
    };
    let context =
        format!(r#"{{"soul":"{PRIVATE}","user":"{PRIVATE}","memory":"Deploys run on Mondays."}}"#);
    assert!(prompt.contains(&context), "{prompt}");
    assert!(prompt.contains("Release check"), "{prompt}");
    assert!(prompt.ends_with(QUESTION), "{prompt}");
    assert!(!guidance.is_empty());
    drop(app);
    env.finish(&[&worker.access, &asker.access, TOKEN_A]).await;
}

/// A connection has one chat, which goes on with every message, the user's
/// own included. Neither another connection to the same bot nor one to
/// another bot reaches it, and no app can name a chat, a bot, or a device.
#[tokio::test(flavor = "multi_thread")]
async fn each_connection_goes_on_in_a_chat_of_its_own() {
    let env = Env::start().await;
    env.sign_in().await;
    env.remember(env.alpha, "Alpha remembers this.").await;
    env.remember(env.bravo, "Bravo remembers this.").await;
    let first = env.connect(env.alpha, &CHAT).await;
    let second = env.connect(env.alpha, &CHAT).await;
    let bravo = env.connect(env.bravo, &CHAT).await;
    env.fakes.plan("claude", TOKEN_A, "echo");

    let one = env
        .ask(&first.access, "The code word is harbor. [[one]]")
        .await;
    let two = env.ask(&second.access, "Hello. [[two]]").await;
    let three = env.ask(&bravo.access, "Hello. [[three]]").await;
    assert_eq!(
        [&one.text, &two.text, &three.text],
        ["echo one", "echo two", "echo three"]
    );
    let sessions = BTreeSet::from([one.session, two.session, three.session]);
    assert_eq!(sessions.len(), 3);
    for (word, own, foreign) in [
        ("[[two]]", "Alpha remembers", "Bravo remembers"),
        ("[[three]]", "Bravo remembers", "Alpha remembers"),
    ] {
        let runs = env.fakes.runs();
        let run = runs.iter().find(|(prompt, _)| prompt.contains(word));
        let (prompt, _) = run.expect("the turn");
        assert!(
            prompt.contains(own) && !prompt.contains(foreign),
            "{prompt}"
        );
    }

    let next = env.ask(&first.access, "Go on. [[four]]").await;
    assert_eq!(
        (next.text.as_str(), next.session),
        ("echo four", one.session)
    );
    let turns = env.fakes.lines("threads-claude");
    let turns: Vec<&str> = turns
        .iter()
        .filter_map(|turn| turn.split(' ').nth(1))
        .collect();
    assert_eq!(turns, ["start", "start", "start", "resume"]);

    // The user joins in from croffle, and the app's next turn knows.
    let mut app = App::open(&env).await;
    app.say(one.session, "The harbor is closed. [[five]]").await;
    let reply = app.shown("assistant").await;
    assert_eq!(
        (reply.session_id, reply.text.as_str()),
        (one.session, "echo five")
    );
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes
        .actions(&[r#"/history {"op":"search","q":"harbor"}"#.to_owned()]);
    let recalled = async |access: &str| {
        env.ask(access, "Look back.").await;
        let answer = env.fakes.lines("tool-claude-alpha").pop();
        answer.expect("a history answer")
    };
    let own = recalled(&first.access).await;
    assert!(own.contains("The code word is harbor."), "{own}");
    assert!(own.contains("The harbor is closed."), "{own}");
    for access in [&second.access, &bravo.access] {
        let other = recalled(access).await;
        assert!(other.contains("results"), "{other}");
        assert!(!other.contains("code word"), "{other}");
        assert!(!other.contains("closed"), "{other}");
    }

    let events = "SELECT count(*) FROM croffle.events";
    let before = env.count(events).await;
    for (field, id) in [
        ("session_id", two.session),
        ("bot_id", env.bravo),
        ("device_id", env.device),
    ] {
        let mut named = json!({ "text": "Hello." });
        named[field] = json!(id);
        env.denied(&first.access, "ask", named, "invalid").await;
    }
    assert_eq!(env.count(events).await, before);
    drop(app);
    env.finish(&[&first.access, &second.access, &bravo.access, TOKEN_A])
        .await;
}

/// `hidden` counts for the message that starts the chat, over the user's
/// default. Later on only the user changes it, by writing there for one.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_may_start_its_chat_hidden_and_the_user_brings_it_back() {
    let env = Env::start().await;
    env.sign_in().await;
    env.fakes.plan("claude", TOKEN_A, "echo");
    let hidden = async |session: i64| {
        let chats = env.chats().await;
        let chat = chats.iter().find(|chat| chat["id"] == session);
        chat.expect("listed")["hidden"] == json!(true)
    };
    let ask = async |access: &str, text: &str, hidden: bool| {
        let args = json!({"text": text, "hidden": hidden});
        env.tool(access, "ask", args).await["session_id"]
            .as_i64()
            .expect("chat ID")
    };

    let quiet = env.connect(env.alpha, &CHAT).await;
    let chat = ask(&quiet.access, "Hello. [[one]]", true).await;
    assert!(hidden(chat).await);
    env.ask(&quiet.access, "Go on. [[two]]").await;
    assert!(hidden(chat).await, "what the app writes shows nothing");
    let mut app = App::open(&env).await;
    app.say(chat, "I am here. [[three]]").await;
    assert_eq!(app.shown("assistant").await.session_id, chat);
    assert!(!hidden(chat).await);
    assert_eq!(ask(&quiet.access, "Again. [[four]]", true).await, chat);
    assert!(!hidden(chat).await, "the user's choice stays");

    let choice = env
        .post("/api/chat/hidden", &json!({"by_default": true}))
        .await;
    assert_eq!(choice.status, 200, "{choice:?}");
    let plain = env.connect(env.alpha, &CHAT).await;
    let session = env.ask(&plain.access, "Hello. [[five]]").await.session;
    assert!(hidden(session).await);
    let open = env.connect(env.alpha, &CHAT).await;
    assert!(!hidden(ask(&open.access, "Hello. [[six]]", false).await).await);
    drop(app);
    env.finish(&[&quiet.access, &plain.access, &open.access, TOKEN_A])
        .await;
}

/// Messages sent at the same time wait for each other as in any chat, and
/// each is given the answer to itself. A client that hangs up loses its
/// answer, not its turn: it ends in the chat and runs once.
#[tokio::test(flavor = "multi_thread")]
async fn asks_wait_their_turn_and_outlive_their_client() {
    let env = Env::start().await;
    env.sign_in().await;
    let client = env.connect(env.alpha, &CHAT).await;
    let mut app = App::open(&env).await;
    env.fakes.plan("claude", TOKEN_A, "echo");
    env.fakes.hold("[[one]]");
    let (one, two) = tokio::join!(env.ask(&client.access, "First. [[one]]"), async {
        env.running(1).await;
        let (two, ()) = tokio::join!(env.ask(&client.access, "Second. [[two]]"), async {
            env.said(2).await;
            env.fakes.open_gate();
        });
        two
    });
    assert_eq!([&one.text, &two.text], ["echo one", "echo two"]);
    assert_eq!(one.session, two.session);
    let log = env.log(one.session).await;
    assert_eq!(
        kinds(&log),
        [
            "user",
            "ai_started",
            "user",
            "assistant",
            "ai_started",
            "assistant"
        ]
    );
    let messages: Vec<(i64, &str)> = log
        .iter()
        .filter(|event| event.kind == "user")
        .map(|event| (event.cursor, event.text.as_str()))
        .collect();
    assert_eq!(
        messages,
        [(one.id, "First. [[one]]"), (two.id, "Second. [[two]]")]
    );
    for answer in ["echo one", "echo two"] {
        assert_eq!(app.shown("assistant").await.text, answer);
    }

    std::fs::remove_file(env.fakes.rec().join("gate")).expect("close the gate");
    env.fakes.hold("[[three]]");
    tokio::select! {
        answer = env.try_ask(&client.access, "Third. [[three]]") => {
            panic!("answered while held: {answer:?}")
        }
        () = env.running(3) => {}
    }
    tokio::time::sleep(HUNG_UP).await;
    env.fakes.open_gate();
    let answer = app.shown("assistant").await;
    assert_eq!(
        (answer.session_id, answer.text.as_str()),
        (one.session, "echo three")
    );
    let last = env.ask(&client.access, "Fourth. [[four]]").await;
    assert_eq!(last.text, "echo four");
    assert_eq!(env.fakes.lines("threads-claude").len(), 4, "nothing reran");
    drop(app);
    env.finish(&[&client.access, TOKEN_A]).await;
}

/// The app is given the whole reply, however many parts the chat stores it
/// in, and may send as much as the user can. What the chat refuses, the app
/// does not get either, and a used-up account is replaced by the next one.
#[tokio::test(flavor = "multi_thread")]
async fn answers_and_limits_are_those_of_the_chat() {
    let env = Env::start().await;
    let (first, second) = (env.account(TOKEN_A).await, env.account(TOKEN_B).await);
    env.answer_with(env.alpha, &[first, second]).await;
    let client = env.connect(env.alpha, &CHAT).await;

    let pieces: Vec<String> = (0..700)
        .map(|n| format!("{n}번째 문장은 서울에서 시작합니다. "))
        .chain(["끝.".to_owned()])
        .collect();
    let reply = pieces.concat();
    assert!(reply.len() > 2 * MAX_CHAT_TEXT_BYTES, "{}", reply.len());
    let pieces: Vec<&str> = pieces.iter().map(String::as_str).collect();
    env.fakes.deltas(&pieces);
    env.fakes.plan("claude", TOKEN_A, "deltas");
    let long = env.ask(&client.access, "Tell me everything.").await;
    assert!(long.text == reply, "{} bytes", long.text.len());
    let log = env.log(long.session).await;
    let parts: Vec<&str> = log
        .iter()
        .filter(|event| event.kind == "assistant_part" || event.kind == "assistant")
        .map(|event| event.text.as_str())
        .collect();
    assert!(parts.len() > 2, "{}", parts.len());
    assert!(parts.concat() == reply, "the chat holds the same reply");

    env.fakes.plan("claude", TOKEN_A, "reply");
    let longest = "a ".repeat(MAX_CHAT_TEXT_BYTES / 2);
    let answer = env.ask(&client.access, &longest).await;
    assert_eq!(answer.text, "Hello from alpha");
    let events = "SELECT count(*) FROM croffle.events";
    let before = env.count(events).await;
    let credential = format!("ghp_{}", "a1B2c3D4e5F6".repeat(3));
    for refused in [
        format!("{longest}a"),
        " \n".to_owned(),
        format!("Use {credential}"),
    ] {
        env.denied(&client.access, "ask", json!({ "text": refused }), "invalid")
            .await;
    }
    assert_eq!(env.count(events).await, before, "nothing was said");

    for (plan, code) in [("leak", "invalid"), ("broken", "unavailable")] {
        env.answer_with(env.alpha, &[first]).await;
        env.fakes.plan("claude", TOKEN_A, plan);
        let refused = env
            .try_ask(&client.access, "And now?")
            .await
            .expect_err("no answer");
        assert!(refused.starts_with("unavailable"), "{plan}: {refused}");
        assert!(!refused.contains(TOKEN_A), "{refused}");
        let log = env.log(long.session).await;
        assert_eq!(ending(&log), ("ai_failed", code), "{plan}");
    }

    env.answer_with(env.alpha, &[first, second]).await;
    env.fakes.plan("claude", TOKEN_A, "limit");
    let answer = env.ask(&client.access, "Who is there?").await;
    assert_eq!(answer.text, "Hello from bravo");
    assert_eq!(answer.session, long.session);
    env.finish(&[&credential, &client.access, TOKEN_A, TOKEN_B])
        .await;
}

/// The bot's approval policy holds for what an app asks: a risky command of
/// the AI waits for the user in croffle, and so does one the app typed,
/// which is reported as waiting instead of holding the app up. Allowed, or
/// with automatic approval, a typed command answers what the node did.
#[tokio::test(flavor = "multi_thread")]
async fn risky_commands_follow_the_approval_policy() {
    let env = Env::start().await;
    env.sign_in().await;
    env.commands("manual").await;
    let client = env.connect(env.alpha, &CHAT).await;

    // Without a node there is nothing to answer, and the chat says so.
    let refused = env.try_ask(&client.access, "/run ls").await;
    let refused = refused.expect_err("no node");
    assert!(refused.starts_with("unavailable"), "{refused}");

    let mut node = Node::link(&env).await;
    let mut app = App::open(&env).await;
    env.fakes.plan("claude", TOKEN_A, "tool");
    env.fakes.action(RISKY);
    for (approve, outcome) in [(false, "forbidden"), (true, "removed")] {
        let (answer, ()) = tokio::join!(env.ask(&client.access, "Clean up."), async {
            let asked = app.shown("approval_requested").await;
            assert_eq!(asked.text, RISKY);
            app.decide(asked.approval_id, approve).await;
            if approve {
                // The first command to reach the node: a denied one never does.
                node.runs("rm -rf build", "removed").await;
            }
        });
        assert_eq!(answer.text, "tool done");
        let told = env.fakes.record("tool-claude-alpha");
        let told = told.lines().last().unwrap_or_default();
        assert!(told.contains(outcome), "{told}");
    }

    // Typed by the app: no AI runs.
    let turns = env.fakes.lines("threads-claude").len();
    let waiting = env.try_ask(&client.access, RISKY).await;
    let waiting = waiting.expect("a pending command");
    let asked = app.shown("approval_requested").await;
    assert_eq!(asked.text, RISKY);
    let log = env.log(asked.session_id).await;
    let said = log.iter().rfind(|event| event.kind == "user");
    let said = said.expect("the command in the chat");
    assert_eq!(said.text, RISKY);
    assert_eq!(
        waiting,
        json!({
            "id": said.cursor, "answer": "", "session_id": asked.session_id,
            "status": "approval_pending", "approval_id": asked.approval_id,
        })
    );
    app.decide(asked.approval_id, true).await;
    node.runs("rm -rf build", "gone").await;
    let result = app.shown("result").await;
    assert_eq!(
        (result.approval_id, result.text.as_str()),
        (asked.approval_id, "gone")
    );

    let (listed, ()) = tokio::join!(
        env.ask(&client.access, "/run ls"),
        node.runs("ls", "README.md")
    );
    assert_eq!(listed.text, "README.md");
    assert_eq!(listed.session, asked.session_id);
    env.commands("auto").await;
    let (removed, ()) = tokio::join!(
        env.ask(&client.access, RISKY),
        node.runs("rm -rf build", "gone again")
    );
    assert_eq!(removed.text, "gone again");
    assert_eq!(env.fakes.lines("threads-claude").len(), turns);
    drop((app, node));
    env.finish(&[&client.access, TOKEN_A]).await;
}

/// An app's message has the bot rename itself like one of the user.
#[tokio::test(flavor = "multi_thread")]
async fn a_connected_app_can_have_the_bot_rename_itself() {
    let env = Env::start().await;
    env.sign_in().await;
    env.commands("auto").await;
    let client = env.connect(env.alpha, &CHAT).await;
    let context = env.document(env.alpha, "context", json!({})).await;
    let soul = &context["soul"];
    let rename = json!({"op":"edit","id":soul["id"],"version":soul["version"],
        "bot_name":"Changed","content":"I am Changed."});
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[format!("/doc {rename}")]);
    env.ask(&client.access, "Rename yourself").await;
    let calls = env.fakes.lines("tool-claude-alpha");
    assert!(
        calls
            .last()
            .is_some_and(|line| !line.contains(r#""isError":true"#)),
        "{calls:?}"
    );
    let current = env.document(env.alpha, "context", json!({})).await;
    assert_eq!(current["soul"]["content"], "I am Changed.");
    assert_eq!(
        env.count("SELECT id FROM croffle.bots WHERE name = 'Changed'")
            .await,
        env.alpha
    );
    env.finish(&[&client.access, TOKEN_A]).await;
}

/// App and paired-user messages keep the connection's bot, with referenced
/// identities as data and no disclosure to another provider.
#[tokio::test(flavor = "multi_thread")]
async fn a_mention_in_an_apps_chat_is_only_a_reference() {
    let env = Env::start().await;
    let (first, second) = (env.account(TOKEN_A).await, env.account(TOKEN_B).await);
    env.answer_with(env.alpha, &[first]).await;
    env.answer_with(env.bravo, &[second]).await;
    let client = env.connect(env.alpha, &CHAT).await;
    let mut app = App::open(&env).await;
    for text in [
        "@Bravo what do you think?".to_owned(),
        format!("앞말@#{}, 그리고 @Bravo!", env.bravo),
        "@Bravo /run ls".to_owned(),
        "@Bravo @Alpha and together?".to_owned(),
        "@Nobody hi".to_owned(),
    ] {
        let answer = env.ask(&client.access, &text).await;
        assert_eq!(answer.text, "Hello from alpha");
        let log = env.log(answer.session).await;
        assert!(log.iter().all(|event| event.bot_id == env.alpha), "{log:?}");
        let record = env.fakes.record("turn-claude-alpha");
        let prompt: Value = serde_json::from_str(record.trim()).expect("JSON turn");
        let prompt = prompt["message"]["content"].as_str().expect("text");
        assert!(prompt.ends_with(&text), "{prompt}");
        if text.contains("@Bravo") {
            assert!(prompt.contains("croffle-mentions"), "{prompt}");
        }
    }
    let one = env.ask(&client.access, "@Bravo again?").await;
    app.say(one.session, "inline @Bravo and you?").await;
    assert_eq!(app.shown("assistant").await.bot_id, env.alpha);
    assert_eq!(env.fakes.record("turn-claude-bravo"), "");
    drop(app);
    env.finish(&[&client.access, TOKEN_A, TOKEN_B]).await;
}

/// An app's message gets its bot to manage croffle exactly as the user's does:
/// with the permission alone, lookups and automatic changes at once.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_gets_its_bot_to_manage_croffle_as_the_user_does() {
    let env = Env::start().await;
    env.sign_in().await;
    env.commands("auto").await;
    let permit = async |manage: bool| {
        let permit = json!({ "bot_id": env.alpha, "permissions": { "manage": manage } });
        let saved = env.post("/api/ai/permissions", &permit).await;
        assert_eq!(saved.status, 200, "{saved:?}");
    };
    permit(false).await;
    let client = env.connect(env.alpha, &CHAT).await;
    env.fakes.plan("claude", TOKEN_A, "tools");
    let model = Model {
        id: "lyra-5",
        label: "Lyra",
        efforts: &[],
        fast: false,
        default: false,
    };
    env.fakes.models("claude", TOKEN_A, &[&[model]]);
    let account = env.count("SELECT min(id) FROM croffle.ai_accounts").await;
    env.fakes.actions(&[
        format!(r#"/manage {{"op":"models","body":{{"account_id":{account}}}}}"#),
        r#"/manage {"op":"create_bot","body":{"name":"Other"}}"#.to_owned(),
    ]);
    let told = || env.fakes.lines("tool-claude-alpha");

    let asked = env.ask(&client.access, "Make a bot like you.").await;
    assert_eq!(asked.text, "tools done");
    assert_eq!(told().len(), 2);
    assert!(
        told().iter().all(|call| call.contains("forbidden")),
        "{:?}",
        told()
    );
    let approvals = "SELECT count(*) FROM croffle.approvals";
    assert_eq!(env.count(approvals).await, 0);
    assert!(env.fakes.probes("claude").is_empty());

    permit(true).await;
    let asked = env.ask(&client.access, "Make a bot like you.").await;
    assert_eq!(asked.text, "tools done");
    assert_eq!(told().len(), 4);
    assert!(told()[2].contains("lyra-5"), "{:?}", told());
    assert!(told()[3].contains("bot_id"), "{:?}", told());
    let others = "SELECT count(*) FROM croffle.bots WHERE name = 'Other'";
    assert_eq!(env.count(others).await, 1);
    let log = env.log(asked.session).await;
    assert!(!kinds(&log).contains(&"approval_requested"), "{log:?}");
    assert!(
        log.iter()
            .any(|event| event.text == r#"/manage create_bot {"name":"Other"}"#),
        "{log:?}"
    );
    env.finish(&[&client.access, TOKEN_A]).await;
}

/// No turn outlives its bot: one that deletes the bot it runs for is stopped,
/// and the bot and its chats are gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_deletes_itself_stops_and_is_gone() {
    let env = Env::start().await;
    env.sign_in().await;
    let client = env.connect(env.alpha, &CHAT).await;
    env.fakes.plan("claude", TOKEN_A, "tools");
    let delete = json!({ "op": "delete_bot", "body": { "bot_id": env.alpha } });
    env.fakes.actions(&[format!("/manage {delete}")]);
    let ended = env.try_ask(&client.access, "Delete yourself.").await;
    assert!(ended.is_err(), "{ended:?}");
    env.until("the bot's end", async || {
        env.count("SELECT count(*) FROM croffle.bots WHERE name = 'Alpha'")
            .await
            == 0
    })
    .await;
    env.settled_down().await;
    let done = "SELECT count(*) FROM croffle.events t JOIN croffle.events r ON r.call_id = t.cursor \
                WHERE t.text LIKE '/manage delete_bot {%' AND r.kind = 'result' AND r.text = 'ok'";
    env.until("its record", async || env.count(done).await == 1)
        .await;
    assert_eq!(
        env.count("SELECT count(*) FROM croffle.approvals WHERE state = 'approved'")
            .await,
        1
    );
    env.finish(&[&client.access, TOKEN_A]).await;
}

/// A question of the bot goes to the user in croffle, never to the app, whose
/// reply follows the answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_question_of_the_bot_is_answered_by_the_user() {
    let env = Env::start().await;
    env.sign_in().await;
    let client = env.connect(env.alpha, &CHAT).await;
    let mut app = App::open(&env).await;
    let prompt = json!({ "title": "Report", "questions": [
        { "id": "tone", "type": "text", "title": "Which tone?" },
    ] });
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[format!("/ask {prompt}")]);
    let (answer, asked) = tokio::join!(env.ask(&client.access, "Write the report."), async {
        let asked = app.shown("ask_requested").await;
        let body = json!({ "request_id": asked.text, "status": "answered",
            "answers": { "tone": { "state": "answered", "value": "Dry" } } });
        let sent = env.post("/api/asking", &body).await;
        assert_eq!(sent.status, 200, "{sent:?}");
        asked
    });
    assert_eq!(answer.text, "tools done");
    assert_eq!(asked.session_id, answer.session);
    let told = env.fakes.record("tool-claude-alpha");
    assert!(told.contains("Dry"), "{told}");
    drop(app);
    env.finish(&[&client.access, TOKEN_A]).await;
}

/// Stop in croffle ends the turn of an app's message and tells the app so;
/// the next message is answered, and the stopped one is not run again.
#[tokio::test(flavor = "multi_thread")]
async fn the_user_can_stop_what_an_app_asked() {
    let env = Env::start().await;
    env.sign_in().await;
    let client = env.connect(env.alpha, &CHAT).await;
    let mut app = App::open(&env).await;
    env.fakes.plan("claude", TOKEN_A, "stream");
    let (stopped, session) = tokio::join!(env.try_ask(&client.access, "Take your time."), async {
        let turn = app.shown("ai_started").await;
        app.shown("ai_delta").await;
        let stop = json!({ "session_id": turn.session_id, "turn": turn.cursor });
        let stop = env.post("/api/ai/cancel", &stop).await;
        assert_eq!(stop.status, 200, "{stop:?}");
        turn.session_id
    });
    let stopped = stopped.expect_err("a stopped turn");
    assert!(stopped.starts_with("conflict"), "{stopped}");
    assert_eq!(ending(&env.log(session).await), ("ai_cancelled", ""));
    env.settled_down().await;

    env.fakes.plan("claude", TOKEN_A, "reply");
    let next = env.ask(&client.access, "Go on.").await;
    assert_eq!(
        (next.text.as_str(), next.session),
        ("Hello from alpha", session)
    );
    assert_eq!(env.fakes.lines("threads-claude").len(), 2);
    drop(app);
    env.finish(&[&client.access, TOKEN_A]).await;
}

/// Taking the permission or the whole connection away stops what the app
/// started, waiting messages and approvals included, even when the
/// permission is back at once. The chat stays with the user.
#[tokio::test(flavor = "multi_thread")]
async fn revoked_access_stops_what_the_app_started() {
    let env = Env::start().await;
    env.sign_in().await;
    env.commands("manual").await;
    let mut app = App::open(&env).await;

    let gone = env.connect(env.alpha, &CHAT).await;
    let grant = only_grant(&env.manage(env.alpha, "get", json!({})).await);
    env.fakes.plan("claude", TOKEN_A, "tool");
    env.fakes.action(RISKY);
    let (answer, session) = tokio::join!(env.try_ask(&gone.access, "Clean up."), async {
        let asked = app.shown("approval_requested").await;
        env.manage(env.alpha, "disconnect", json!({ "id": grant }))
            .await;
        asked.session_id
    });
    assert_eq!(answer, Err(r#"{"error":"unauthorized"}"#.to_owned()));
    env.settled_down().await;
    let log = env.log(session).await;
    assert_eq!(ending(&log), ("ai_failed", "unauthorized"));
    assert!(
        log.iter()
            .any(|event| event.kind == "approval_denied" && event.text == "expired")
    );
    let chats = env.chats().await;
    assert!(chats.iter().any(|chat| chat["id"] == session), "{chats:?}");
    env.locked_out(&gone.access).await;

    // Off and on again before a running turn could look.
    let kept = env.connect(env.alpha, &CHAT).await;
    let grant = only_grant(&env.manage(env.alpha, "get", json!({})).await);
    env.fakes.plan("claude", TOKEN_A, "echo");
    env.fakes.hold("[[one]]");
    let (one, two) = tokio::join!(env.try_ask(&kept.access, "First. [[one]]"), async {
        env.running(2).await;
        let (two, ()) = tokio::join!(env.try_ask(&kept.access, "Second. [[two]]"), async {
            env.said(3).await;
            env.permit(grant, json!({ "scopes": [] })).await;
            env.permit(grant, json!({ "scopes": CHAT, "enable_chat": true }))
                .await;
        });
        two
    });
    for answer in [one, two] {
        let answer = answer.expect_err("the permission was taken away");
        assert!(answer.starts_with("forbidden"), "{answer}");
    }
    env.settled_down().await;
    env.fakes.open_gate();
    let three = env.ask(&kept.access, "Third. [[three]]").await;
    assert_eq!(three.text, "echo three");
    assert_ne!(three.session, session, "a new connection has a new chat");
    let log = env.log(three.session).await;
    assert_eq!(
        kinds(&log),
        [
            "user",
            "ai_started",
            "user",
            "ai_failed",
            "user",
            "ai_started",
            "assistant"
        ]
    );
    assert_eq!(env.fakes.lines("threads-claude").len(), 3, "nothing reran");
    drop(app);
    env.finish(&[&gone.access, &kept.access, TOKEN_A]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_apps_schedule_outlives_its_connection() {
    let env = Env::start().await;
    env.sign_in().await;
    env.commands("auto").await;
    let client = env.connect(env.alpha, &CHAT).await;
    let grant = only_grant(&env.manage(env.alpha, "get", json!({})).await);
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[
        r#"/schedule {"op":"create","kind":"prompt","text":"Check the report","after_seconds":60}"#
            .to_owned(),
    ]);
    let original = env.ask(&client.access, "Check the report later.").await;
    sqlx::query("UPDATE croffle.schedules SET due_at = now() - interval '1 second'")
        .execute(&env.harness.pool)
        .await
        .expect("schedule is due");
    env.manage(env.alpha, "disconnect", json!({"id":grant}))
        .await;
    env.fakes.plan("claude", TOKEN_A, "reply");
    assert_eq!(
        croffle_engine::chat::schedule::pass(
            &env.chat,
            &croffle_engine::channels::Channels::default(),
        )
        .await,
        Ok(1),
    );
    assert_eq!(
        ending(&env.log(original.session).await),
        ("assistant", "Hello from alpha"),
    );
    env.finish(&[&client.access, TOKEN_A]).await;
}

async fn remove_chat_authority(env: &Env, grant: i64, change: &str) {
    match change {
        "disconnect" => {
            env.manage(env.alpha, "disconnect", json!({"id":grant}))
                .await;
        }
        "permission" => {
            env.permit(grant, json!({"scopes":[]})).await;
        }
        "epoch" => {
            env.permit(grant, json!({"scopes":[]})).await;
            env.permit(grant, json!({"scopes":CHAT,"enable_chat":true}))
                .await;
        }
        _ => panic!("unknown authority change"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn delayed_answers_require_the_apps_original_chat_authority() {
    let env = Env::start().await;
    env.sign_in().await;
    let mut app = App::open(&env).await;
    for change in ["disconnect", "permission", "epoch"] {
        for answered_first in [false, true] {
            let client = env.connect(env.alpha, &CHAT).await;
            let grant = only_grant(&env.manage(env.alpha, "get", json!({})).await);
            env.fakes.plan("claude", TOKEN_A, "tools");
            env.fakes.actions(&[
                r#"/ask {"title":"Report","questions":[{"id":"tone","type":"text","title":"Tone?"}]}"#.to_owned(),
            ]);
            let (_, request) = tokio::join!(env.ask(&client.access, "Write a report."), async {
                let asked = app.shown("ask_requested").await;
                sqlx::query("UPDATE croffle.asking SET created_at = now() - interval '2 minutes' WHERE request_id = $1")
                    .bind(&asked.text).execute(&env.harness.pool).await.expect("release card");
                asked.text
            });
            let answer = json!({"request_id":request,"status":"answered",
                "answers":{"tone":{"state":"answered","value":"Dry"}}});
            if answered_first {
                assert_eq!(env.post("/api/asking", &answer).await.status, 200);
            }
            remove_chat_authority(&env, grant, change).await;
            if !answered_first {
                assert_eq!(env.post("/api/asking", &answer).await.status, 409);
            }
            env.fakes.plan("claude", TOKEN_A, "reply");
            assert_eq!(
                croffle_engine::chat::schedule::pass(
                    &env.chat,
                    &croffle_engine::channels::Channels::default()
                )
                .await,
                Ok(0),
                "{change}, answered first: {answered_first}",
            );
            let (status, answers): (String, Option<String>) =
                sqlx::query_as("SELECT status, answers FROM croffle.asking WHERE request_id = $1")
                    .bind(&request)
                    .fetch_one(&env.harness.pool)
                    .await
                    .expect("closed card");
            assert_eq!(status, "interrupted");
            assert_eq!(answers, None);
            if change != "disconnect" {
                env.manage(env.alpha, "disconnect", json!({"id":grant}))
                    .await;
            }
        }
    }
    drop(app);
    env.finish(&[TOKEN_A]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_running_delayed_answer_stops_when_the_app_loses_chat_authority() {
    let env = Env::start().await;
    env.sign_in().await;
    let client = env.connect(env.alpha, &CHAT).await;
    let grant = only_grant(&env.manage(env.alpha, "get", json!({})).await);
    let mut app = App::open(&env).await;
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[
        r#"/ask {"title":"Report","questions":[{"id":"tone","type":"text","title":"Tone?"}]}"#
            .to_owned(),
    ]);
    let (original, request) = tokio::join!(env.ask(&client.access, "Write a report."), async {
        let asked = app.shown("ask_requested").await;
        sqlx::query("UPDATE croffle.asking SET created_at = now() - interval '2 minutes' WHERE request_id = $1")
            .bind(&asked.text).execute(&env.harness.pool).await.expect("release card");
        asked.text
    });
    assert_eq!(
        env.post(
            "/api/asking",
            &json!({
                "request_id":request,"status":"answered",
                "answers":{"tone":{"state":"answered","value":"Dry"}}
            })
        )
        .await
        .status,
        200
    );
    env.fakes.plan("claude", TOKEN_A, "stream");
    let chat = env.chat.clone();
    let pass = tokio::spawn(async move {
        croffle_engine::chat::schedule::pass(&chat, &croffle_engine::channels::Channels::default())
            .await
    });
    app.shown("ai_started").await;
    app.shown("ai_delta").await;
    remove_chat_authority(&env, grant, "epoch").await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(3), pass)
            .await
            .expect("revocation stops the continuation")
            .expect("pass"),
        Ok(1),
    );
    assert_eq!(
        ending(&env.log(original.session).await),
        ("ai_failed", "unauthorized")
    );
    env.fakes.assert_stopped("claude", "alpha").await;
    drop(app);
    env.finish(&[&client.access, TOKEN_A]).await;
}

/// An app gets to chat only by an explicit yes, at consent and whenever it
/// is turned on again: a page that does not know what `questions:ask` means
/// by now cannot allow it, and nothing else of its request is applied.
#[tokio::test]
async fn chatting_needs_a_consent_of_its_own() {
    let env = Env::start().await;
    let client = env.register().await;
    let request = env.request(&client, "questions:ask knowledge:read").await;
    let allow = |scopes: Value| json!({ "op": "allow", "request": request, "bot_id": env.alpha, "scopes": scopes });
    let mut refused = allow(json!(CHAT));
    for confirmed in [None, Some(false)] {
        if let Some(confirmed) = confirmed {
            refused["enable_chat"] = json!(confirmed);
        }
        let response = env.consent(refused.clone()).await;
        assert_eq!(response.status, 400, "{refused}: {response:?}");
    }
    let grants = "SELECT count(*) FROM croffle.connect_grants";
    assert_eq!(env.count(grants).await, 0);
    // The refusals did not use the request up.
    let mut confirmed = allow(json!(["questions:ask", "knowledge:read"]));
    confirmed["enable_chat"] = json!(true);
    let code = param(&env.settled(confirmed).await, "code").expect("authorization code");
    let app = tokens(&client, &env.exchange(&client, &code, VERIFIER).await);
    let grant = only_grant(&env.manage(env.alpha, "get", json!({})).await);
    let held = async || {
        let view = env.manage(env.alpha, "get", json!({})).await;
        view["grants"][0]["scopes"].clone()
    };

    // While it is on, other changes need no confirmation to keep it.
    env.permit(grant, json!({ "scopes": CHAT })).await;
    assert_eq!(env.offered(&app.access).await, ["ask", "get_profile"]);
    env.permit(grant, json!({ "scopes": [] })).await;
    let text = json!({ "text": "Hello." });
    env.denied(&app.access, "ask", text.clone(), "forbidden")
        .await;
    for stale in [
        json!({ "id": grant, "scopes": CHAT }),
        json!({ "id": grant, "scopes": CHAT, "enable_chat": false }),
        // Each of the two confirmations stands for itself alone.
        json!({ "id": grant, "scopes": CHAT, "enable_knowledge": true }),
        json!({ "id": grant, "scopes": ["knowledge:read"], "enable_chat": true }),
    ] {
        env.refused(env.alpha, "permissions", stale).await;
        assert_eq!(held().await, json!([]));
    }
    env.permit(grant, json!({ "scopes": CHAT, "enable_chat": true }))
        .await;
    assert_eq!(held().await, json!(CHAT));

    // Consent is the ceiling: what was never allowed cannot be turned on.
    let reader = env.connect(env.bravo, &["messages:read"]).await;
    let other = only_grant(&env.manage(env.bravo, "get", json!({})).await);
    let more = json!({ "id": other, "scopes": CHAT, "enable_chat": true });
    env.refused(env.bravo, "permissions", more).await;
    env.denied(&reader.access, "ask", text, "forbidden").await;
    env.finish(&[&app.access, &reader.access]).await;
}

/// An app whose message needs no answer is told so, and does not wait or fail.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_is_told_that_the_bot_gave_no_reply() {
    let env = Env::start().await;
    env.sign_in().await;
    env.fakes.plan("claude", TOKEN_A, "deltas");
    env.fakes.deltas(&["NO_REPLY"]);
    let client = env.connect(env.alpha, &CHAT).await;
    let answer = env.try_ask(&client.access, "Thanks!").await.expect("done");
    assert_eq!(
        answer,
        json!({
            "id": answer["id"], "answer": "", "session_id": answer["session_id"],
            "status": "no_reply",
        })
    );
    let session = answer["session_id"].as_i64().expect("chat ID");
    assert_eq!(ending(&env.log(session).await), ("assistant", ""));
    env.finish(&[&client.access, TOKEN_A]).await;
}
