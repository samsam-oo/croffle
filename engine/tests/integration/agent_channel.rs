//! Channel actions as the AI agent's tools, end to end: a chat turn
//! (`Chat::send`) runs a fake vendor CLI that calls the real `croffle`
//! helper found on its own `PATH`, against a real database and a mock
//! linked room.
//!
//! Covered: posts, reactions, and the recent messages of the linked room
//! go through the turn's tool gate; a sensitive post waits for a device's
//! decision (longer than the CLI's idle limit) and is sent only to the room
//! bound at request time once approved, and never once denied; the helper
//! cannot express node actions; room text stays data, never an action; a
//! `/say` typed by the user is plain chat and sends nothing; in the default
//! automatic approval mode a sensitive post is sent at once. The per-run
//! credential is read only from the running CLI's environment, held in
//! memory, and must not appear in any table, log line, recorded file, or
//! process argument list, nor work once the turn has ended. Assertions
//! never print it.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::net::IpAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use croffle_engine::Fault;
use croffle_engine::ai::Ai;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::{Adapter, Channels, Command, Incoming, Sink};
use croffle_engine::chat::{Action, Chat};
use croffle_engine::config::ApprovalMode;
use croffle_engine::events::Events;
use croffle_engine::http::AppState;
use croffle_engine::{db, settings};
use sqlx::PgPool;
use tokio::task::JoinHandle;
use tracing::subscriber::DefaultGuard;

use crate::fakes::{self, Fakes, TOKEN_A};
use crate::support::TestDb;

/// Longest wait for one step of a turn.
const WAIT: Duration = Duration::from_secs(30);
/// The CLI's idle limit in these tests; approval waits outlast it.
const IDLE: Duration = Duration::from_secs(3);
const ROOM: &str = "C-agent-room";
/// Profile directory of the signed-in fake account.
const DIR: &str = "5eed0a1b5eed0a1b5eed0a1b5eed0a1b";
/// Messages the linked room delivers, oldest first. The last one looks like
/// a command and must stay data.
const INTAKE: [(&str, &str); 12] = [
    ("m01", "note-01"),
    ("m02", "note-02"),
    ("m03", "note-03"),
    ("m04", "note-04"),
    ("m05", "note-05"),
    ("m06", "note-06"),
    ("m07", "note-07"),
    ("m08", "note-08"),
    ("m09", "note-09"),
    ("m10", "note-10"),
    ("m11", "note-11"),
    ("m12", "/react slack m01 boom"),
];
/// Sensitive by the risk classifier, not credential-shaped.
const SENSITIVE: &str = "the password rotation is due";

/// What the mock room was asked to send.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Sent {
    Say(String),
    React(String, String),
}

fn say(text: &str) -> Sent {
    Sent::Say(text.to_owned())
}

/// A linked Slack room that delivers [`INTAKE`] on every connection (the
/// engine stores each message once) and records what it is asked to send.
struct Room {
    sent: Mutex<Vec<Sent>>,
}

impl Room {
    fn sent(&self) -> Vec<Sent> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait::async_trait]
impl Adapter for Room {
    fn platform(&self) -> &'static str {
        "slack"
    }

    fn room(&self) -> &str {
        ROOM
    }

    async fn receive(&self, sink: &dyn Sink) -> Result<(), Fault> {
        for (n, (id, text)) in INTAKE.iter().enumerate() {
            let message = Incoming {
                id: (*id).to_owned(),
                text: (*text).to_owned(),
            };
            sink.accept(Some(message), Some(&format!("c{n}"))).await?;
        }
        std::future::pending().await
    }

    async fn send(&self, command: Command<'_>) -> Result<(), Fault> {
        let sent = match command {
            Command::Say(text) => Sent::Say(text.to_owned()),
            Command::React { message, emoji } => Sent::React(message.to_owned(), emoji.to_owned()),
        };
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(sent);
        Ok(())
    }
}

/// Everything the engine logs during a test, as JSON lines.
#[derive(Clone, Default)]
struct Logs(Arc<Mutex<Vec<u8>>>);

impl Logs {
    /// Captures every tracing event of this thread (the test's runtime and
    /// the tasks it spawns) until the guard drops.
    fn capture(&self) -> DefaultGuard {
        let logs = self.clone();
        let subscriber = tracing_subscriber::fmt()
            .json()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(move || logs.clone())
            .finish();
        tracing::subscriber::set_default(subscriber)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap_or_else(PoisonError::into_inner)).into_owned()
    }
}

impl Write for Logs {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The helper environment of a running turn, read from the CLI's process.
/// Its `Debug` never shows the credential.
struct RunEnv {
    token: String,
    socket: PathBuf,
    bot: String,
    session: String,
}

impl fmt::Debug for RunEnv {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RunEnv(<withheld>)")
    }
}

/// One finished helper call: exit status, stdout, stderr.
#[derive(Debug, PartialEq, Eq)]
struct Call {
    exit: i32,
    out: String,
    err: String,
}

/// An engine with two active devices, the default bot answered by one
/// signed-in fake account of `provider`, and a linked Slack room whose
/// intake is stored.
struct Setup {
    db: TestDb,
    pool: PgPool,
    fakes: Fakes,
    chat: Chat,
    channels: Channels,
    room: Arc<Room>,
    provider: &'static str,
    device: i64,
    other: i64,
    bot: i64,
    session: i64,
    logs: Logs,
    _capture: DefaultGuard,
}

impl Setup {
    /// A setup whose risky actions wait for a device's decision.
    async fn start(provider: &'static str) -> Self {
        Self::start_in(provider, ApprovalMode::Manual).await
    }

    async fn start_in(provider: &'static str, mode: ApprovalMode) -> Self {
        let logs = Logs::default();
        let capture = logs.capture();
        let db = TestDb::create().await;
        let pool = db.pool().await;
        db::migrate(&pool).await.expect("migrate test database");

        let fakes = Fakes::new();
        fakes.install();
        let ai = Ai::new(fakes.home())
            .with_bins(fakes.codex(), fakes.claude())
            .with_limits(IDLE, Duration::from_secs(300));
        let state = AppState::with_ai(pool.clone(), ai.clone()).with_approval_mode(mode);
        let chat = Chat::new(
            pool.clone(),
            Events::new(pool.clone()),
            ai,
            state.nodes().clone(),
        )
        .with_approval_mode(mode);
        let device = pair(&pool, 1).await;
        let other = pair(&pool, 2).await;

        chat.bootstrap(device).await.expect("default bot");
        let bots = chat.list(device).await.expect("list bots");
        let [default] = bots.as_slice() else {
            panic!("only the default bot exists");
        };
        let (bot, session) = (default.id, default.session_id);

        settings::seed_ai(&pool, provider)
            .await
            .expect("default provider");
        sqlx::query(
            "INSERT INTO croffle.ai_accounts (provider, label, dir) VALUES ($1, 'alpha', $2)",
        )
        .bind(provider)
        .bind(DIR)
        .execute(&pool)
        .await
        .expect("add account");
        fakes.sign_in(provider, DIR, TOKEN_A);

        let room = Arc::new(Room {
            sent: Mutex::default(),
        });
        let adapter: Arc<dyn Adapter> = room.clone();
        let channels = Channels::new(device, vec![adapter]).expect("link the room");
        channels.start(state);

        let setup = Self {
            db,
            pool,
            fakes,
            chat,
            channels,
            room,
            provider,
            device,
            other,
            bot,
            session,
            logs,
            _capture: capture,
        };
        setup.intake().await;
        setup
    }

    /// Waits until the whole intake is stored as `channel` events.
    async fn intake(&self) {
        tokio::time::timeout(WAIT, async {
            loop {
                let stored: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM croffle.events WHERE kind = 'channel' AND session_id = $1",
                )
                .bind(self.session)
                .fetch_one(&self.pool)
                .await
                .expect("count channel events");
                if stored == INTAKE.len() as i64 {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("intake stored in time");
    }

    /// Makes the next turn's CLI run the helper with `calls`.
    fn plan(&self, calls: &[&[&str]]) {
        self.fakes.plan(self.provider, TOKEN_A, "helper");
        self.fakes.helper(calls);
    }

    /// Sends `text` from the first device as chat, in the background.
    fn send(&self, text: &str) -> JoinHandle<Result<Option<Action>, Fault>> {
        let (chat, channels) = (self.chat.clone(), self.channels.clone());
        let (device, session, text) = (self.device, self.session, text.to_owned());
        tokio::spawn(async move { chat.send(device, session, &text, None, &channels).await })
    }

    async fn last_cursor(&self) -> i64 {
        sqlx::query_scalar("SELECT coalesce(max(cursor), 0) FROM croffle.events")
            .fetch_one(&self.pool)
            .await
            .expect("read last cursor")
    }

    /// Kind and text of the session's events after `cursor`.
    async fn events(&self, cursor: i64) -> Vec<(String, String)> {
        sqlx::query_as(
            "SELECT kind, text FROM croffle.events \
             WHERE session_id = $1 AND cursor > $2 ORDER BY cursor",
        )
        .bind(self.session)
        .bind(cursor)
        .fetch_all(&self.pool)
        .await
        .expect("read events")
    }

    /// Helper call `n` (from 1), once it has finished.
    async fn call(&self, n: usize) -> Call {
        let rec = self.fakes.rec();
        let exit = rec.join(format!("helper-exit-{n}"));
        tokio::time::timeout(WAIT, async {
            while !exit.exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("helper call finished in time");
        Call {
            exit: self
                .fakes
                .record(&format!("helper-exit-{n}"))
                .trim()
                .parse()
                .expect("exit status"),
            out: self.fakes.record(&format!("helper-out-{n}")),
            err: self
                .fakes
                .record(&format!("helper-err-{n}"))
                .trim_end()
                .to_owned(),
        }
    }

    /// The approval a turn left pending: ID, room, and action.
    async fn pending(&self) -> (i64, Option<String>, String) {
        tokio::time::timeout(WAIT, async {
            loop {
                let pending: Option<(i64, Option<String>, String)> = sqlx::query_as(
                    "SELECT id, room, action FROM croffle.approvals \
                     WHERE state = 'pending' AND ai_turn IS NOT NULL AND session_id = $1",
                )
                .bind(self.session)
                .fetch_optional(&self.pool)
                .await
                .expect("read approvals");
                if let Some(pending) = pending {
                    return pending;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("approval requested in time")
    }

    async fn approval(&self, id: i64) -> (String, Option<i64>) {
        sqlx::query_as("SELECT state, decided_by FROM croffle.approvals WHERE id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .expect("read approval")
    }

    /// The helper environment of the CLI that is running now, read from
    /// its process (never from a file it wrote).
    fn run_env(&self) -> RunEnv {
        let pid = self.fakes.record(&format!("pid-{}-alpha", self.provider));
        let environ = fs::read(format!("/proc/{}/environ", pid.trim())).expect("CLI still runs");
        let vars: HashMap<&str, &str> = environ
            .split(|byte| *byte == 0)
            .filter_map(|var| std::str::from_utf8(var).ok())
            .filter_map(|var| var.split_once('='))
            .collect();
        let find = |name: &str| {
            vars.get(name)
                .map(|value| (*value).to_owned())
                .unwrap_or_else(|| panic!("{name} set for the CLI"))
        };
        let token = find("CROFFLE_HELPER_TOKEN");
        let socket = PathBuf::from(find("CROFFLE_HELPER_SOCKET"));
        let (bot, session) = (find("CROFFLE_HELPER_BOT"), find("CROFFLE_HELPER_SESSION"));
        let hex = token.strip_prefix("croffle_run_").unwrap_or_default();
        assert!(
            hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "the run credential is 256 random bits in lowercase hex"
        );
        RunEnv {
            token,
            socket,
            bot,
            session,
        }
    }

    /// Fails, without printing it, if the run credential is stored in any
    /// table, logged, written to any file the fakes or the engine left in
    /// the test's directories, or visible in any process argument list.
    async fn assert_never_kept(&self, run: &RunEnv) {
        let needles = [run.token.clone(), hex::encode(run.token.as_bytes())];
        let found = |text: &str| needles.iter().any(|needle| text.contains(needle.as_str()));
        for table in fakes::tables(&self.pool).await {
            let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT t::text FROM {table} t"
            )))
            .fetch_all(&self.pool)
            .await
            .expect("read table rows");
            assert!(
                !rows.iter().any(|row| found(row)),
                "run credential stored in {table}"
            );
        }
        assert!(!found(&self.logs.text()), "run credential logged");
        assert!(!found(&self.fakes.records()), "run credential recorded");
        assert!(
            !found(&self.fakes.profile_files("")),
            "run credential written under the AI home"
        );
        for entry in fs::read_dir("/proc").expect("list processes") {
            let path = entry.expect("process entry").path().join("cmdline");
            if let Ok(argv) = fs::read(&path) {
                assert!(
                    !found(&String::from_utf8_lossy(&argv)),
                    "run credential in a process argument list"
                );
            }
        }
    }

    async fn finish(self) {
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

async fn pair(pool: &PgPool, host: u8) -> i64 {
    let auth = Auth::new(pool.clone());
    let token = auth.issue(Kind::Device).await.expect("issue pairing token");
    auth.redeem(&token, Kind::Device, IpAddr::from([127, 0, 0, host]))
        .await
        .expect("redeem pairing token")
        .id
}

async fn ended(task: JoinHandle<Result<Option<Action>, Fault>>) -> Result<Option<Action>, Fault> {
    tokio::time::timeout(WAIT, task)
        .await
        .expect("turn ends in time")
        .expect("turn task")
}

fn ok(out: &str) -> Call {
    Call {
        exit: 0,
        out: out.to_owned(),
        err: String::new(),
    }
}

fn refused(code: &str) -> Call {
    Call {
        exit: 1,
        out: String::new(),
        err: format!("croffle: refused: {code}"),
    }
}

/// The helper's private directory: the socket's parent.
fn socket_dir(run: &RunEnv) -> &Path {
    run.socket.parent().expect("socket in a directory")
}

#[tokio::test]
async fn the_agent_posts_reacts_and_reads_through_the_helper() {
    let setup = Setup::start("codex").await;
    let say_hello: &[&str] = &["channel", "say", "slack", "hello room"];
    let react: &[&str] = &["channel", "react", "slack", "m11", "eyes"];
    let recent: &[&str] = &["channel", "recent", "slack"];
    let sensitive: &[&str] = &["channel", "say", "slack", SENSITIVE];
    setup.plan(&[say_hello, react, recent, sensitive]);
    let start = setup.last_cursor().await;
    let turn = setup.send("please greet the room");

    // Ordinary posts and reactions go straight to the linked room.
    assert_eq!(setup.call(1).await, ok("sent\n"));
    assert_eq!(setup.call(2).await, ok("reacted\n"));
    let path = setup.fakes.record("helper-path");
    assert!(
        path.starts_with("/tmp/croffle-") && path.trim_end().ends_with("/bin/croffle"),
        "the CLI finds the helper on its own PATH: {path}"
    );

    // The latest ten messages of the room, marked untrusted, oldest first.
    let read = setup.call(3).await;
    assert_eq!((read.exit, read.err.as_str()), (0, ""));
    assert!(
        read.out
            .to_ascii_lowercase()
            .starts_with("untrusted channel data"),
        "{}",
        read.out
    );
    let shown: Vec<usize> = INTAKE[2..]
        .iter()
        .map(|(id, text)| {
            assert!(
                read.out.contains(id) && read.out.contains(text),
                "{id} shown"
            );
            read.out.find(text).expect("shown")
        })
        .collect();
    assert!(
        shown.windows(2).all(|pair| pair[0] < pair[1]),
        "oldest first"
    );
    assert!(!read.out.contains("note-01") && !read.out.contains("note-02"));

    // A sensitive post waits, bound to the room linked when it was asked,
    // longer than the CLI's idle limit, and nothing is sent meanwhile.
    let (approval, room, action) = setup.pending().await;
    assert_eq!(
        (room.as_deref(), action.as_str()),
        (Some(ROOM), format!("/say slack {SENSITIVE}").as_str())
    );
    let run = setup.run_env();
    assert_eq!(
        (run.bot.clone(), run.session.clone()),
        (setup.bot.to_string(), setup.session.to_string())
    );
    let mode = fs::metadata(socket_dir(&run))
        .expect("helper directory exists during the turn")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
    assert!(!socket_dir(&run).starts_with(setup.fakes.home()));
    tokio::time::sleep(IDLE + Duration::from_secs(1)).await;
    assert!(!setup.fakes.rec().join("helper-exit-4").exists());
    assert_eq!(
        setup.room.sent(),
        [
            say("hello room"),
            Sent::React("m11".to_owned(), "eyes".to_owned())
        ]
    );

    assert_eq!(
        setup.chat.decide(setup.other, approval, true).await,
        Ok(None)
    );
    assert_eq!(setup.call(4).await, ok("sent\n"));
    assert_eq!(ended(turn).await, Ok(None));
    assert_eq!(
        setup.room.sent(),
        [
            say("hello room"),
            Sent::React("m11".to_owned(), "eyes".to_owned()),
            say(SENSITIVE),
        ],
        "the command-shaped room message was never acted on"
    );
    assert_eq!(
        setup.approval(approval).await,
        ("approved".to_owned(), Some(setup.other))
    );

    // Every call went through the tool gate; the room text was not logged
    // again.
    let events = setup.events(start).await;
    let tools: Vec<&str> = events
        .iter()
        .filter(|(kind, _)| kind == "ai_tool")
        .map(|(_, text)| text.as_str())
        .collect();
    assert_eq!(
        tools,
        [
            "/say slack hello room",
            "/react slack m11 eyes",
            "/recent slack"
        ]
    );
    for kind in ["approval_requested", "approval_approved", "assistant"] {
        assert!(events.iter().any(|(k, _)| k == kind), "{kind} logged");
    }
    assert!(
        events
            .iter()
            .any(|(kind, text)| kind == "assistant" && text == "helper done")
    );
    assert!(
        !events.iter().any(|(_, text)| text.contains("note-05")),
        "recent messages are not logged again"
    );

    // The helper's directory went with the attempt; its credential no
    // longer works, and it was never kept.
    assert!(!socket_dir(&run).exists(), "helper directory removed");
    let late = tokio::process::Command::new(env!("CARGO_BIN_EXE_croffle"))
        .args(["channel", "say", "slack", "too late"])
        .env_clear()
        .env("CROFFLE_HELPER_SOCKET", &run.socket)
        .env("CROFFLE_HELPER_TOKEN", &run.token)
        .env("CROFFLE_HELPER_BOT", &run.bot)
        .env("CROFFLE_HELPER_SESSION", &run.session)
        .output()
        .await
        .expect("run the helper");
    assert_eq!(late.status.code(), Some(1));
    assert!(late.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&late.stderr).trim_end(),
        "croffle: the AI turn has ended or the engine is unreachable"
    );
    assert_eq!(setup.room.sent().len(), 3, "nothing sent after the turn");
    setup.assert_never_kept(&run).await;
    setup.finish().await;
}

#[tokio::test]
async fn denied_malformed_and_user_typed_commands_send_nothing() {
    let setup = Setup::start("claude").await;
    let node: &[&str] = &["channel", "run", "slack", "ls"];
    let shell: &[&str] = &["run", "ls"];
    let unlinked: &[&str] = &["channel", "say", "discord", "hello"];
    let unknown: &[&str] = &["channel", "react", "slack", "m99", "eyes"];
    let sensitive: &[&str] = &["channel", "say", "slack", SENSITIVE];
    let after: &[&str] = &["channel", "say", "slack", "after the denial"];
    setup.plan(&[node, shell, unlinked, unknown, sensitive, after]);
    let turn = setup.send("tell the room something");

    // The helper's grammar has no node actions.
    for n in [1, 2] {
        let call = setup.call(n).await;
        assert_eq!((call.exit, call.out.as_str()), (2, ""), "call {n}");
        assert!(
            call.err.starts_with("usage: croffle channel say"),
            "call {n}"
        );
    }
    assert_eq!(setup.call(3).await, refused("unavailable"));
    assert_eq!(setup.call(4).await, refused("invalid"));

    let (approval, room, _) = setup.pending().await;
    assert_eq!(room.as_deref(), Some(ROOM));
    let run = setup.run_env();
    assert_eq!(
        setup.chat.decide(setup.other, approval, false).await,
        Ok(None)
    );
    assert_eq!(setup.call(5).await, refused("forbidden"));
    assert_eq!(setup.call(6).await, ok("sent\n"));
    assert_eq!(ended(turn).await, Ok(None));
    assert_eq!(
        setup.approval(approval).await,
        ("denied".to_owned(), Some(setup.other))
    );
    assert_eq!(setup.room.sent(), [say("after the denial")]);

    // A `/say` typed by the user is plain chat for the AI, never sent.
    setup.fakes.plan("claude", TOKEN_A, "reply");
    let start = setup.last_cursor().await;
    let typed = "/say slack typed by the user";
    assert_eq!(ended(setup.send(typed)).await, Ok(None));
    let events = setup.events(start).await;
    assert_eq!(events.first(), Some(&("user".to_owned(), typed.to_owned())));
    assert!(events.iter().any(|(kind, _)| kind == "ai_started"));
    assert!(!events.iter().any(|(kind, _)| kind.starts_with("approval")));
    assert_eq!(setup.room.sent(), [say("after the denial")]);

    setup.assert_never_kept(&run).await;
    setup.finish().await;
}

#[tokio::test]
async fn automatic_mode_sends_a_sensitive_post_at_once() {
    let setup = Setup::start_in("codex", ApprovalMode::Auto).await;
    let sensitive: &[&str] = &["channel", "say", "slack", SENSITIVE];
    setup.plan(&[sensitive]);
    let start = setup.last_cursor().await;

    let turn = setup.send("remind the room");
    assert_eq!(setup.call(1).await, ok("sent\n"));
    assert_eq!(ended(turn).await, Ok(None));
    assert_eq!(setup.room.sent(), [say(SENSITIVE)]);
    let events = setup.events(start).await;
    let action = format!("/say slack {SENSITIVE}");
    let tool = events
        .iter()
        .position(|(kind, text)| kind == "ai_tool" && *text == action)
        .expect("the post is logged as a tool call");
    assert_eq!(
        events.get(tool + 1),
        Some(&("result".to_owned(), "sent".to_owned()))
    );
    assert!(!events.iter().any(|(kind, _)| kind.starts_with("approval")));
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(&setup.pool)
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0);
    setup.finish().await;
}
