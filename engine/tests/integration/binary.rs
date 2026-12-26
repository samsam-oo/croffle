//! The `croffle-engine` executable: argument handling, fail-closed startup,
//! log hygiene, the `healthcheck` subcommand, and graceful shutdown.

use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use croffle_engine::notifications::{GATEWAY_URL, WEB_PUSH_SUBJECT};
use croffle_engine::{ai, config, db};
use serde_json::Value;
use tokio::sync::mpsc;

use crate::accounts::{ACCOUNTS, Device, onboard, parsed, redeem};
use crate::support::{self, FAKE_PASSWORD, TestDb, TestServer};

pub(crate) const BIN: &str = env!("CARGO_BIN_EXE_croffle-engine");
const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);

/// The engine's key variable.
const SECRET_KEY: &str = "CROFFLE_SECRET_KEY";

/// Runs the binary with exactly `env` (the inherited environment is cleared
/// so stray `PG*` or `RUST_LOG` variables cannot change the outcome) and,
/// unless `env` names one, an AI home of its own: without any, the engine
/// would keep its generated key under the working directory.
async fn run(args: &[&str], env: &[(&str, &str)]) -> Output {
    let home = tempfile::tempdir().expect("temporary directory");
    let mut command = Command::new(BIN);
    command
        .env_clear()
        .env(ai::HOME, home.path().join("ai"))
        .args(args)
        .envs(env.iter().copied());
    tokio::task::spawn_blocking(move || command.output())
        .await
        .expect("spawn_blocking joined")
        .expect("run croffle-engine")
}

/// The key an engine with AI home `root`/`ai` generated.
fn generated_key(root: &Path) -> String {
    let key = std::fs::read_to_string(root.join("ai.secrets/engine.key")).expect("generated key");
    assert!(
        key.len() == 64 && key.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "64 hexadecimal digits"
    );
    key
}

fn stdout(output: &Output) -> &str {
    std::str::from_utf8(&output.stdout).expect("stdout is UTF-8")
}

fn combined(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[tokio::test]
async fn unknown_arguments_are_usage_errors() {
    for args in [
        &["serve"][..],
        &["--help"][..],
        &["healthcheck", "extra"][..],
        &["HEALTHCHECK"][..],
        &["pair"][..],
        &["pair", "admin"][..],
        &["pair", "admin", "http://localhost:8080"][..],
        &["devices", "all"][..],
        &["revoke"][..],
        &["revoke", "abc"][..],
        &["revoke", "0"][..],
        &["grant"][..],
        &["grant", "1"][..],
        &["grant", "0", "shell"][..],
        &["grant", "1", "root"][..],
        &["grant", "1", "shell,shell"][..],
        &["import"][..],
        &["import", "codex"][..],
        &["import", "claude"][..],
    ] {
        let output = run(args, &[]).await;
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("usage: croffle-engine"), "{output:?}");
        assert!(stderr.contains("docker compose exec engine"), "{stderr}");
        if args[0] == "import" {
            assert!(stderr.contains("`import` was removed"), "{stderr}");
        }
    }
}

/// Without `DATABASE_URL`, an operator command says what to set and how to
/// run it where it is set, and never falls back to another database.
#[tokio::test]
async fn operator_commands_explain_a_missing_database_url() {
    for args in [&["pair", "device"][..], &["devices"][..]] {
        let output = run(args, &[]).await;
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("DATABASE_URL is required but not set"),
            "{stderr}"
        );
        assert!(
            stderr.contains("next: set DATABASE_URL")
                && stderr.contains("docker compose exec engine croffle-engine"),
            "{stderr}"
        );
    }
}

#[tokio::test]
async fn pairing_links_are_never_built_on_untrusted_urls() {
    for base in [
        "http://engine.example.com",
        "http://203.0.113.7:8080",
        "https://user:pl4ceholder-not-a-secret@engine.example.com",
        "https://engine.example.com/path",
        "https://engine.example.com/?pl4ceholder-not-a-secret",
        "ftp://localhost",
    ] {
        let output = run(&["pair", "device", base], &[]).await;
        assert_eq!(output.status.code(), Some(2), "{base}: {output:?}");
        assert!(output.stdout.is_empty(), "{base}: {output:?}");
        let text = combined(&output);
        assert!(text.contains("the origin must be"), "{text}");
        assert!(!text.contains("engine.example.com"), "value echoed: {text}");
        assert!(!text.contains(FAKE_PASSWORD), "value echoed: {text}");
    }
}

fn operator_token(output: &Output, prefix: &str) -> Value {
    assert!(output.status.success(), "{output:?}");
    let token = stdout(output)
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix('\n'))
        .expect("one pairing link on stdout");
    assert_eq!(token.len(), 64);
    assert!(
        token
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    );
    assert!(!String::from_utf8_lossy(&output.stderr).contains(token));
    Value::String(token.to_owned())
}

pub(super) async fn device_token(db: &TestDb) -> Value {
    let (url, _) = db.url_with_password();
    let output = run(
        &["pair", "device", "https://engine.example.com"],
        &[("DATABASE_URL", &url)],
    )
    .await;
    operator_token(&output, "https://engine.example.com/#pair=")
}

/// The operator commands migrate a fresh database themselves, print a
/// pairing link only on stdout (on `http://localhost:8080` unless another
/// origin is given) with the next step on stderr, and manage devices
/// without key material.
#[tokio::test(flavor = "multi_thread")]
async fn operator_commands_pair_list_and_revoke() {
    let test_db = TestDb::create().await;
    let (url, password) = test_db.url_with_password();
    let env = [("DATABASE_URL", url.as_str())];

    let empty = run(&["devices"], &env).await;
    assert!(empty.status.success(), "{empty:?}");
    assert!(empty.stdout.is_empty(), "{empty:?}");
    assert!(
        String::from_utf8_lossy(&empty.stderr).contains("croffle-engine pair device"),
        "{empty:?}"
    );

    let output = run(&["pair", "device"], &env).await;
    let token = operator_token(&output, "http://localhost:8080/#pair=");
    let hint = String::from_utf8_lossy(&output.stderr);
    for phrase in ["owner", "username", "display name", "5 minutes"] {
        assert!(hint.contains(phrase), "{hint}");
    }
    assert!(!hint.contains("#pair="), "the link is only on stdout");
    assert!(!stdout(&output).contains(&password));

    let pool = test_db.pool().await;
    support::assert_migrated(&pool).await;
    let server = TestServer::start(pool.clone()).await;
    let addr = server.addr();
    assert_eq!(redeem(addr, &token, "device").await.status, 422);
    let response = onboard(addr, &token, "alice", "Alice Kim").await;
    let paired = Device::from_pairing(addr, response).await;
    let profile = paired.get(ACCOUNTS).await;
    assert_eq!(profile["me"]["username"], "alice");
    assert_eq!(profile["me"]["name"], "Alice Kim");
    assert_eq!(profile["me"]["role"], "owner");

    let node = run(&["pair", "node", "https://engine.example.com"], &env).await;
    let node_token = operator_token(&node, "https://engine.example.com/#pair=");
    let paired_node = parsed(redeem(addr, &node_token, "node").await, 200);
    assert_eq!(paired_node["kind"], "node");
    let node_number = paired_node["id"].as_i64().expect("node ID");

    let listed = run(&["devices"], &env).await;
    assert!(listed.status.success(), "{listed:?}");
    assert_eq!(
        stdout(&listed),
        format!(
            "{} device active\n{node_number} node active\n",
            paired.number
        )
    );
    assert!(!combined(&listed).contains(&paired.key));

    // Scopes are granted to nodes only, and withdrawn with `none`.
    let node_id = node_number.to_string();
    for scopes in ["shell,files,screen,browser,mcp", "files", "none"] {
        let granted = run(&["grant", &node_id, scopes], &env).await;
        assert!(granted.status.success(), "{scopes}: {granted:?}");
        assert!(granted.stdout.is_empty(), "{granted:?}");
    }
    let id = paired.number.to_string();
    let refused = run(&["grant", &id, "shell"], &env).await;
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(
        combined(&refused).contains("failed: invalid"),
        "{refused:?}"
    );
    assert!(
        combined(&refused).contains("next: that ID is not an active paired node"),
        "{refused:?}"
    );

    // A revoked device is removed from the list; revoking it again
    // succeeds, while an ID that was never paired is refused.
    for _ in 0..2 {
        let revoked = run(&["revoke", &id], &env).await;
        assert!(revoked.status.success(), "{revoked:?}");
        assert!(revoked.stdout.is_empty(), "{revoked:?}");
    }
    let listed = run(&["devices"], &env).await;
    assert_eq!(stdout(&listed), format!("{node_number} node active\n"));
    assert_eq!(paired.read(ACCOUNTS).await.status, 401);
    let unknown = (node_number + 1).to_string();
    let refused = run(&["revoke", &unknown], &env).await;
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(
        combined(&refused).contains("no device or node has that ID"),
        "{refused:?}"
    );

    // Losing the last device never reopens owner setup.
    let recovery = device_token(&test_db).await;
    let reset = onboard(addr, &recovery, "eve", "Eve").await;
    assert_eq!(reset.status, 401);
    let recovered = Device::from_pairing(addr, redeem(addr, &recovery, "device").await).await;
    assert_eq!(recovered.get(ACCOUNTS).await["me"], profile["me"]);

    server.stop().await;
    pool.close().await;
    test_db.drop_database().await;
}

/// A partial or malformed opt-in integration stops startup before the engine
/// listens, naming the integration but never the value.
#[tokio::test(flavor = "multi_thread")]
async fn invalid_integrations_fail_startup_without_echoing_values() {
    let test_db = TestDb::create().await;
    let (url, _) = test_db.url_with_password();
    let plain = |host: &str| format!("http://{host}.example.com/{FAKE_PASSWORD}");
    let (gateway, report) = (plain("gateway"), plain("reports"));
    for (variable, value, integration) in [
        ("CROFFLE_TELEGRAM_TOKEN", FAKE_PASSWORD, "channels"),
        (GATEWAY_URL, gateway.as_str(), "notifications"),
        (WEB_PUSH_SUBJECT, plain("contact").as_str(), "notifications"),
        ("CROFFLE_REPORT_URL", report.as_str(), "telemetry"),
    ] {
        let env = [
            ("DATABASE_URL", url.as_str()),
            ("BIND_ADDR", "127.0.0.1:0"),
            (variable, value),
        ];
        let output = tokio::time::timeout(STARTUP_TIMEOUT, run(&[], &env))
            .await
            .expect("startup fails promptly");
        assert_eq!(output.status.code(), Some(1), "{variable}: {output:?}");
        let text = combined(&output);
        assert!(text.contains("invalid integration configuration"), "{text}");
        assert!(
            text.contains(&format!(r#""integration":"{integration}""#)),
            "{text}"
        );
        assert!(!text.contains(FAKE_PASSWORD), "value leaked: {text}");
        assert!(!text.contains("example.com"), "value leaked: {text}");
        assert!(!text.contains("listening"), "{text}");
    }
    test_db.drop_database().await;
}

/// A malformed key stops startup before the engine listens, naming the
/// variable but never the value, and no other key is generated instead.
#[tokio::test(flavor = "multi_thread")]
async fn a_malformed_secret_key_fails_startup_without_echoing_it() {
    let test_db = TestDb::create().await;
    let (url, _) = test_db.url_with_password();
    let temp = tempfile::tempdir().expect("temporary directory");
    let home = temp.path().join("ai");
    let home = home.to_str().expect("UTF-8 temporary path");
    let short = "5a".repeat(32)[1..].to_owned();
    for value in [short.as_str(), FAKE_PASSWORD] {
        let env = [
            ("DATABASE_URL", url.as_str()),
            ("BIND_ADDR", "127.0.0.1:0"),
            (ai::HOME, home),
            (SECRET_KEY, value),
        ];
        let output = tokio::time::timeout(STARTUP_TIMEOUT, run(&[], &env))
            .await
            .expect("startup fails promptly");
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let text = combined(&output);
        assert!(text.contains(SECRET_KEY), "{text}");
        assert!(!text.contains(value), "value leaked: {text}");
        assert!(!text.contains("listening"), "{text}");
        assert!(!temp.path().join("ai.secrets").exists(), "no key generated");
    }
    test_db.drop_database().await;
}

#[tokio::test]
async fn missing_database_url_fails_closed() {
    let output = run(&[], &[]).await;
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout
        .lines()
        .find(|line| line.contains("invalid configuration"))
        .expect("a log line explains the failure");
    assert!(
        line.starts_with('{') && line.ends_with('}'),
        "JSON log: {line}"
    );
    assert!(line.contains(r#""level":"ERROR""#), "{line}");
    assert!(line.contains("DATABASE_URL"), "{line}");
}

#[tokio::test]
async fn invalid_settings_fail_without_echoing_values() {
    let good_url = format!("postgres://croffle_engine:{FAKE_PASSWORD}@db.example.com/croffle");
    let bad_url = format!("mysql://croffle_engine:{FAKE_PASSWORD}@db.example.com/croffle");
    let bad_bind = format!("{FAKE_PASSWORD}:3000");
    let cases: [(&[(&str, &str)], &str); 13] = [
        (&[("DATABASE_URL", &bad_url)], "DATABASE_URL"),
        (
            &[("DATABASE_URL", &good_url), ("BIND_ADDR", &bad_bind)],
            "BIND_ADDR",
        ),
        (
            &[("DATABASE_URL", &good_url), ("BIND_ADDR", "")],
            "BIND_ADDR",
        ),
        (
            &[("DATABASE_URL", &good_url), ("RUST_LOG", "sqlx=trace")],
            "RUST_LOG",
        ),
        (
            &[
                ("DATABASE_URL", &good_url),
                ("CROFFLE_ALLOW_PUBLIC", "true"),
            ],
            "CROFFLE_ALLOW_PUBLIC",
        ),
        (
            &[
                ("DATABASE_URL", &good_url),
                ("CROFFLE_PROXY_KEY", FAKE_PASSWORD),
            ],
            "CROFFLE_PROXY_KEY",
        ),
        (
            &[("DATABASE_URL", &good_url), ("CROFFLE_PROXY_KEY", "")],
            "CROFFLE_PROXY_KEY",
        ),
        (
            &[("DATABASE_URL", &good_url), ("CROFFLE_WEB_ROOT", "")],
            "CROFFLE_WEB_ROOT",
        ),
        (
            &[("DATABASE_URL", &good_url), (config::AI, FAKE_PASSWORD)],
            config::AI,
        ),
        (
            &[("DATABASE_URL", &good_url), (config::AI, "echo")],
            config::AI,
        ),
        (
            &[
                ("DATABASE_URL", &good_url),
                (config::APPROVAL_MODE, FAKE_PASSWORD),
            ],
            config::APPROVAL_MODE,
        ),
        (
            &[("DATABASE_URL", &good_url), (config::APPROVAL_MODE, "")],
            config::APPROVAL_MODE,
        ),
        (
            &[
                ("DATABASE_URL", &good_url),
                (config::APPROVAL_MODE, "Manual"),
            ],
            config::APPROVAL_MODE,
        ),
    ];
    for (env, variable) in cases {
        let output = run(&[], env).await;
        assert_eq!(output.status.code(), Some(1), "{env:?}: {output:?}");
        let text = combined(&output);
        assert!(text.contains(variable), "{text}");
        assert!(!text.contains(FAKE_PASSWORD), "value leaked: {text}");
        assert!(!text.contains("db.example.com"), "value leaked: {text}");
    }
}

/// A relative AI profile root stops startup before the database is touched,
/// without echoing the path.
#[tokio::test]
async fn relative_ai_home_fails_startup_without_echoing_it() {
    let good_url = format!("postgres://croffle_engine:{FAKE_PASSWORD}@db.example.com/croffle");
    let root = format!("profiles-{FAKE_PASSWORD}");
    let output = run(&[], &[("DATABASE_URL", &good_url), (ai::HOME, &root)]).await;
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = combined(&output);
    assert!(text.contains("invalid AI configuration"), "{text}");
    assert!(!text.contains(FAKE_PASSWORD), "value leaked: {text}");
    assert!(!text.contains("database connection failed"), "{text}");
}

/// A configured web root must load; the error names neither the path nor
/// anything read from it, and nothing is served.
#[tokio::test]
async fn missing_web_root_fails_startup_without_echoing_it() {
    let good_url = format!("postgres://croffle_engine:{FAKE_PASSWORD}@db.example.com/croffle");
    let root = format!("/nonexistent/croffle-web-{FAKE_PASSWORD}");
    let output = run(
        &[],
        &[("DATABASE_URL", &good_url), ("CROFFLE_WEB_ROOT", &root)],
    )
    .await;
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = combined(&output);
    assert!(text.contains("cannot load the web UI"), "{text}");
    assert!(text.contains("CROFFLE_WEB_ROOT"), "{text}");
    assert!(!text.contains(FAKE_PASSWORD), "value leaked: {text}");
    assert!(!text.contains("listening"), "{text}");
}

#[tokio::test]
async fn unreachable_database_fails_startup_without_leaking() {
    let url = format!(
        "postgres://croffle_engine:{FAKE_PASSWORD}@localhost/croffle?host=/nonexistent/croffle-test-socket-dir"
    );
    let output = tokio::time::timeout(STARTUP_TIMEOUT, run(&[], &[("DATABASE_URL", &url)]))
        .await
        .expect("startup gives up within its time bound");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = combined(&output);
    assert!(text.contains("database connection failed"), "{text}");
    assert!(!text.contains(FAKE_PASSWORD), "password leaked: {text}");
    assert!(!text.contains("nonexistent"), "URL leaked: {text}");
}

#[tokio::test]
async fn healthcheck_fails_when_nothing_listens() {
    let addr = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        listener.local_addr().expect("listener address")
    };
    let output = run(&["healthcheck"], &[("BIND_ADDR", &addr.to_string())]).await;
    assert_eq!(output.status.code(), Some(1), "{output:?}");
}

#[tokio::test]
async fn healthcheck_rejects_invalid_bind_addr() {
    let output = run(&["healthcheck"], &[("BIND_ADDR", "not-an-address")]).await;
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(combined(&output).contains("BIND_ADDR"), "{output:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn healthcheck_fails_when_database_is_unavailable() {
    let pool = db::connect_lazy(support::unreachable_options());
    let server = TestServer::start(pool.clone()).await;
    let output = run(
        &["healthcheck"],
        &[("BIND_ADDR", &server.addr().to_string())],
    )
    .await;
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(combined(&output).contains("503"), "{output:?}");
    server.stop().await;
    pool.close().await;
}

/// A running `croffle-engine` process whose stdout is collected line by
/// line.
#[cfg(unix)]
pub(crate) struct EngineProcess {
    child: std::process::Child,
    lines: mpsc::UnboundedReceiver<String>,
    reader: std::thread::JoinHandle<()>,
    log: Vec<String>,
    pub(crate) addr: SocketAddr,
    /// Holds the AI home of an engine started without one.
    _home: tempfile::TempDir,
}

#[cfg(unix)]
impl EngineProcess {
    /// Starts the engine on an ephemeral port with only `DATABASE_URL`,
    /// `BIND_ADDR`, `env`, and, unless `env` names one, an AI home of its
    /// own set, and waits for its `listening` log line.
    pub(crate) async fn start(database_url: &str, env: &[(&str, &str)]) -> Self {
        let home = tempfile::tempdir().expect("temporary directory");
        let mut child = Command::new(BIN)
            .env_clear()
            .env(ai::HOME, home.path().join("ai"))
            .env("DATABASE_URL", database_url)
            .env("BIND_ADDR", "127.0.0.1:0")
            .envs(env.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start croffle-engine");
        let stdout = child.stdout.take().expect("piped stdout");
        let (lines_tx, mut lines) = mpsc::unbounded_channel::<String>();
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if lines_tx.send(line).is_err() {
                    break;
                }
            }
        });

        let mut log = Vec::new();
        let addr = tokio::time::timeout(STARTUP_TIMEOUT, async {
            while let Some(line) = lines.recv().await {
                let addr = listening_addr(&line);
                log.push(line);
                if addr.is_some() {
                    return addr;
                }
            }
            None
        })
        .await;
        let Ok(Some(addr)) = addr else {
            child.kill().expect("kill engine that failed to start");
            let output = child.wait_with_output().expect("collect engine output");
            panic!("engine did not report its address: {log:?} {output:?}");
        };
        Self {
            child,
            lines,
            reader,
            log,
            addr,
            _home: home,
        }
    }

    /// Sends SIGTERM, waits for exit, and returns the exit output (stderr
    /// only; stdout is in the log) and every stdout line.
    pub(crate) async fn stop(self) -> (Output, Vec<String>) {
        self.signal("TERM");
        self.exited().await
    }

    /// Sends the signal `name` (as `kill` spells it, such as `USR1`).
    pub(crate) fn signal(&self, name: &str) {
        let signalled = Command::new("kill")
            .args([&format!("-{name}"), &self.child.id().to_string()])
            .status()
            .expect("run kill");
        assert!(signalled.success(), "SIG{name} delivered");
    }

    /// Whether the engine still runs.
    pub(crate) fn running(&mut self) -> bool {
        self.child.try_wait().expect("check engine").is_none()
    }

    /// Reads the log until a line contains `needle`.
    pub(crate) async fn wait_for_log(&mut self, needle: &str) {
        let found = tokio::time::timeout(STARTUP_TIMEOUT, async {
            while let Some(line) = self.lines.recv().await {
                let found = line.contains(needle);
                self.log.push(line);
                if found {
                    return true;
                }
            }
            false
        })
        .await;
        assert_eq!(found, Ok(true), "{needle} logged: {:?}", self.log);
    }

    /// Waits for the engine to exit on its own, as [`EngineProcess::stop`]
    /// does after its signal.
    pub(crate) async fn exited(self) -> (Output, Vec<String>) {
        let Self {
            child,
            mut lines,
            reader,
            mut log,
            ..
        } = self;
        let output = tokio::time::timeout(
            STARTUP_TIMEOUT,
            tokio::task::spawn_blocking(move || child.wait_with_output()),
        )
        .await
        .expect("engine exits in time")
        .expect("spawn_blocking joined")
        .expect("collect engine output");
        reader.join().expect("stdout reader finished");
        while let Ok(line) = lines.try_recv() {
            log.push(line);
        }
        (output, log)
    }
}

/// Checks a stopped engine: clean exit, nothing on stderr, and only JSON
/// log lines free of the password, database name, and request paths.
#[cfg(unix)]
fn assert_clean_run(output: &Output, log: &[String], password: &str, database: &str) {
    assert!(output.status.success(), "graceful exit: {output:?} {log:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.is_empty(), "nothing on stderr: {stderr}");
    for line in log {
        assert!(
            line.starts_with('{') && line.ends_with('}'),
            "JSON log: {line}"
        );
        assert!(!line.contains(password), "password leaked: {line}");
        assert!(!line.contains(database), "database URL leaked: {line}");
        assert!(!line.contains("tok3n"), "request path leaked: {line}");
    }
    assert!(
        log.iter()
            .any(|line| line.contains(r#""message":"stopped""#)),
        "{log:?}"
    );
}

/// Starts two engines at once against a fresh database and AI home (as in a
/// rolling update), exercises them, stops them with SIGTERM, then starts a
/// third to confirm that a repeated startup changes nothing, the generated
/// key included.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn concurrent_and_repeated_startup_migrate_once_and_serve() {
    let test_db = TestDb::create().await;
    let (url, password) = test_db.url_with_password();
    let temp = tempfile::tempdir().expect("temporary directory");
    let home = temp.path().join("ai");
    let env = [(ai::HOME, home.to_str().expect("UTF-8 temporary path"))];

    let (first, second) = tokio::join!(
        EngineProcess::start(&url, &env),
        EngineProcess::start(&url, &env)
    );
    let key = generated_key(temp.path());
    let check_pool = test_db.pool().await;
    support::assert_migrated(&check_pool).await;
    let settled = support::catalog_objects(&check_pool).await;

    for engine in [&first, &second] {
        support::get(engine.addr, "/healthz")
            .await
            .assert_json(200, r#"{"status":"ok"}"#);
    }
    support::get(
        first.addr,
        "/pairing/tok3n-placeholder?token=tok3n-placeholder",
    )
    .await
    .assert_json(404, r#"{"error":"not_found"}"#);
    let healthcheck = run(&["healthcheck"], &[("BIND_ADDR", &first.addr.to_string())]).await;
    assert!(healthcheck.status.success(), "{healthcheck:?}");

    let (first_output, first_log) = first.stop().await;
    let (second_output, second_log) = second.stop().await;
    assert_clean_run(&first_output, &first_log, &password, test_db.name());
    assert_clean_run(&second_output, &second_log, &password, test_db.name());
    let first_text = first_log.join("\n");
    assert!(
        first_text.contains(r#""http.route":"/healthz""#),
        "{first_text}"
    );
    assert!(
        first_text.contains(r#""http.route":"<unmatched>""#),
        "{first_text}"
    );

    let third = EngineProcess::start(&url, &env).await;
    support::get(third.addr, "/healthz")
        .await
        .assert_json(200, r#"{"status":"ok"}"#);
    let (third_output, third_log) = third.stop().await;
    assert_clean_run(&third_output, &third_log, &password, test_db.name());
    assert_eq!(generated_key(temp.path()), key);
    support::assert_migrated(&check_pool).await;
    assert_eq!(support::catalog_objects(&check_pool).await, settled);

    check_pool.close().await;
    test_db.drop_database().await;
}

/// The engine environment of `deploy/compose.yaml` with every optional
/// value at its default: the opt-in channels, phone notifications, telemetry,
/// and the initial AI provider are present but empty, which means off, so the
/// engine starts and serves without creating anything in the AI profile
/// volume and stores no provider as the default. The empty secret key means
/// a generated one, kept outside that volume and never logged.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn compose_defaults_leave_optional_integrations_off() {
    use std::os::unix::fs::DirBuilderExt as _;
    let test_db = TestDb::create().await;
    let (url, password) = test_db.url_with_password();
    let proxy_key = "cd".repeat(32);
    let temp = tempfile::tempdir().expect("temporary directory");
    let profiles = temp.path().join("ai");
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&profiles)
        .expect("AI profile root");
    let root = profiles.to_str().expect("UTF-8 temporary path");
    let mut env = vec![
        ("CROFFLE_PROXY_KEY", proxy_key.as_str()),
        ("CROFFLE_ALLOW_PUBLIC", "0"),
        ("CROFFLE_PUBLIC_HOOKS", "0"),
        (ai::HOME, root),
        (config::APPROVAL_MODE, "auto"),
    ];
    env.extend(
        [
            config::AI,
            SECRET_KEY,
            "CROFFLE_CHANNEL_DEVICE",
            "CROFFLE_SLACK_TOKEN",
            "CROFFLE_SLACK_APP_TOKEN",
            "CROFFLE_SLACK_ROOM",
            "CROFFLE_DISCORD_TOKEN",
            "CROFFLE_DISCORD_ROOM",
            "CROFFLE_TELEGRAM_TOKEN",
            "CROFFLE_TELEGRAM_ROOM",
            GATEWAY_URL,
            WEB_PUSH_SUBJECT,
            "CROFFLE_REPORT_URL",
        ]
        .map(|variable| (variable, "")),
    );

    let engine = EngineProcess::start(&url, &env).await;
    support::get(engine.addr, "/healthz")
        .await
        .assert_json(200, r#"{"status":"ok"}"#);
    let (output, log) = engine.stop().await;
    assert_clean_run(&output, &log, &password, test_db.name());
    let secret_key = generated_key(temp.path());
    for line in &log {
        assert!(!line.contains("channel enabled"), "{line}");
        assert!(!line.contains(&proxy_key), "proxy key leaked: {line}");
        assert!(!line.contains(&secret_key), "secret key leaked: {line}");
        assert!(!line.contains(root), "profile path logged: {line}");
    }
    let created = std::fs::read_dir(&profiles)
        .expect("read the AI profile root")
        .count();
    assert_eq!(created, 0, "startup creates no profile");
    let pool = test_db.pool().await;
    let stored: (serde_json::Value, Option<i64>) =
        sqlx::query_as("SELECT value, updated_by FROM croffle.settings WHERE key = 'ai.default'")
            .fetch_one(&pool)
            .await
            .expect("read the stored default");
    assert_eq!(stored, (serde_json::Value::Null, None), "no provider");
    let learning: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.skill_learning")
        .fetch_one(&pool)
        .await
        .expect("read the start of skill learning");
    assert_eq!(learning, 1, "skill learning needs no variable");
    pool.close().await;
    test_db.drop_database().await;
}

/// `CROFFLE_AI` only seeds the stored default provider of a fresh database;
/// a later start with another value keeps what is stored.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn initial_ai_provider_is_stored_once() {
    let test_db = TestDb::create().await;
    let (url, password) = test_db.url_with_password();
    let temp = tempfile::tempdir().expect("temporary directory");
    let root = temp.path().join("ai");
    let root = root.to_str().expect("UTF-8 temporary path");
    let pool = test_db.pool().await;
    for provider in ["claude", "codex"] {
        let engine = EngineProcess::start(&url, &[(config::AI, provider), (ai::HOME, root)]).await;
        let (output, log) = engine.stop().await;
        assert_clean_run(&output, &log, &password, test_db.name());
        let stored: Option<serde_json::Value> =
            sqlx::query_scalar("SELECT value FROM croffle.settings WHERE key = 'ai.default'")
                .fetch_optional(&pool)
                .await
                .expect("read the stored default");
        assert_eq!(stored, Some(serde_json::json!("claude")), "{provider}");
    }
    pool.close().await;
    test_db.drop_database().await;
}

/// Extracts the address from the engine's `listening` log line.
#[cfg(unix)]
fn listening_addr(line: &str) -> Option<SocketAddr> {
    if !line.contains(r#""message":"listening""#) {
        return None;
    }
    let start = line.find(r#""addr":""#)? + r#""addr":""#.len();
    let end = start + line[start..].find('"')?;
    line[start..end].parse().ok()
}
