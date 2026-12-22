//! The `croffle-engine` executable: argument handling, fail-closed startup,
//! log hygiene, the `healthcheck` subcommand, and graceful shutdown.

use std::io::{BufRead, BufReader};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use croffle_engine::auth::{Auth, Kind};
use croffle_engine::{ai, config, db};
use tokio::sync::mpsc;

use crate::support::{self, FAKE_PASSWORD, TestDb, TestServer};

pub(crate) const BIN: &str = env!("CARGO_BIN_EXE_croffle-engine");
const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);

/// Runs the binary with exactly `env` (the inherited environment is cleared
/// so stray `PG*` or `RUST_LOG` variables cannot change the outcome).
async fn run(args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(BIN);
    command.env_clear().args(args).envs(env.iter().copied());
    tokio::task::spawn_blocking(move || command.output())
        .await
        .expect("spawn_blocking joined")
        .expect("run croffle-engine")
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
    assert!(output.status.success(), "{output:?}");
    let hint = String::from_utf8_lossy(&output.stderr);
    assert!(hint.contains("within 5 minutes"), "{hint}");
    assert!(
        !hint.contains("#pair="),
        "the link is only on stdout: {hint}"
    );
    let link = stdout(&output);
    let token = link
        .strip_prefix("http://localhost:8080/#pair=")
        .and_then(|rest| rest.strip_suffix('\n'))
        .expect("one pairing link on stdout");
    assert!(
        token.len() == 64
            && token
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "{link}"
    );
    assert!(!link.contains(&password), "{link}");

    let pool = test_db.pool().await;
    support::assert_migrated(&pool).await;
    let paired = Auth::new(pool.clone())
        .redeem(token, Kind::Device, IpAddr::V4(Ipv4Addr::LOCALHOST))
        .await
        .expect("the printed token pairs a device");
    let node = run(&["pair", "node", "https://engine.example.com"], &env).await;
    assert!(node.status.success(), "{node:?}");
    let node_token = stdout(&node)
        .strip_prefix("https://engine.example.com/#pair=")
        .and_then(|rest| rest.strip_suffix('\n'))
        .map(str::to_owned)
        .expect("one node pairing link on stdout");
    let paired_node = Auth::new(pool.clone())
        .redeem(&node_token, Kind::Node, IpAddr::V4(Ipv4Addr::LOCALHOST))
        .await
        .expect("the printed token pairs a node");

    let listed = run(&["devices"], &env).await;
    assert!(listed.status.success(), "{listed:?}");
    assert_eq!(
        stdout(&listed),
        format!(
            "{} device active\n{} node active\n",
            paired.id, paired_node.id
        )
    );
    assert!(!combined(&listed).contains(&paired.key));

    // Scopes are granted to nodes only, and withdrawn with `none`.
    let node_id = paired_node.id.to_string();
    for scopes in ["shell,files,screen", "files", "none"] {
        let granted = run(&["grant", &node_id, scopes], &env).await;
        assert!(granted.status.success(), "{scopes}: {granted:?}");
        assert!(granted.stdout.is_empty(), "{granted:?}");
    }
    let refused = run(&["grant", &paired.id.to_string(), "shell"], &env).await;
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(
        combined(&refused).contains("failed: invalid"),
        "{refused:?}"
    );
    assert!(
        combined(&refused).contains("next: that ID is not an active paired node"),
        "{refused:?}"
    );

    let id = paired.id.to_string();
    let revoked = run(&["revoke", &id], &env).await;
    assert!(revoked.status.success(), "{revoked:?}");
    let listed = run(&["devices"], &env).await;
    assert_eq!(
        stdout(&listed),
        format!("{id} device revoked\n{} node active\n", paired_node.id)
    );
    assert!(
        Auth::new(pool.clone()).verify(&paired.key).await.is_err(),
        "a revoked key no longer verifies"
    );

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
    let (ollo, report) = (plain("hosted"), plain("reports"));
    for (variable, value, integration) in [
        ("CROFFLE_TELEGRAM_TOKEN", FAKE_PASSWORD, "channels"),
        ("CROFFLE_OLLO_URL", ollo.as_str(), "hosted"),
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
        (&[("DATABASE_URL", &good_url), (config::AI, "")], config::AI),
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
}

#[cfg(unix)]
impl EngineProcess {
    /// Starts the engine on an ephemeral port with only `DATABASE_URL`,
    /// `BIND_ADDR`, and `env` set, and waits for its `listening` log line.
    pub(crate) async fn start(database_url: &str, env: &[(&str, &str)]) -> Self {
        let mut child = Command::new(BIN)
            .env_clear()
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
        }
    }

    /// Sends SIGTERM, waits for exit, and returns the exit output (stderr
    /// only; stdout is in the log) and every stdout line.
    pub(crate) async fn stop(self) -> (Output, Vec<String>) {
        let Self {
            child,
            mut lines,
            reader,
            mut log,
            ..
        } = self;
        let signalled = Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()
            .expect("run kill");
        assert!(signalled.success(), "SIGTERM delivered");
        let output = tokio::task::spawn_blocking(move || child.wait_with_output())
            .await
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

/// Starts two engines at once against a fresh database (as in a rolling
/// update), exercises them, stops them with SIGTERM, then starts a third to
/// confirm that a repeated startup changes nothing.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn concurrent_and_repeated_startup_migrate_once_and_serve() {
    let test_db = TestDb::create().await;
    let (url, password) = test_db.url_with_password();

    let (first, second) = tokio::join!(
        EngineProcess::start(&url, &[]),
        EngineProcess::start(&url, &[])
    );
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

    let third = EngineProcess::start(&url, &[]).await;
    support::get(third.addr, "/healthz")
        .await
        .assert_json(200, r#"{"status":"ok"}"#);
    let (third_output, third_log) = third.stop().await;
    assert_clean_run(&third_output, &third_log, &password, test_db.name());
    support::assert_migrated(&check_pool).await;
    assert_eq!(support::catalog_objects(&check_pool).await, settled);

    check_pool.close().await;
    test_db.drop_database().await;
}

/// The engine environment of `deploy/compose.yaml` with every optional
/// value at its default: the opt-in channels, hosted push, and telemetry
/// are present but empty, which means off, so the engine starts and serves
/// without creating anything in the AI profile volume.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn compose_defaults_leave_optional_integrations_off() {
    let test_db = TestDb::create().await;
    let (url, password) = test_db.url_with_password();
    let proxy_key = "cd".repeat(32);
    let profiles = tempfile::tempdir().expect("AI profile root");
    let root = profiles.path().to_str().expect("UTF-8 temporary path");
    let mut env = vec![
        ("CROFFLE_PROXY_KEY", proxy_key.as_str()),
        ("CROFFLE_ALLOW_PUBLIC", "0"),
        (config::AI, "echo"),
        ("CROFFLE_PUBLIC_HOOKS", "0"),
        (ai::HOME, root),
        (config::APPROVAL_MODE, "auto"),
    ];
    env.extend(
        [
            "CROFFLE_CHANNEL_DEVICE",
            "CROFFLE_SLACK_TOKEN",
            "CROFFLE_SLACK_APP_TOKEN",
            "CROFFLE_SLACK_ROOM",
            "CROFFLE_DISCORD_TOKEN",
            "CROFFLE_DISCORD_ROOM",
            "CROFFLE_TELEGRAM_TOKEN",
            "CROFFLE_TELEGRAM_ROOM",
            "CROFFLE_OLLO_URL",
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
    for line in &log {
        assert!(!line.contains("channel enabled"), "{line}");
        assert!(!line.contains(&proxy_key), "proxy key leaked: {line}");
        assert!(!line.contains(root), "profile path logged: {line}");
    }
    let created = std::fs::read_dir(profiles.path())
        .expect("read the AI profile root")
        .count();
    assert_eq!(created, 0, "startup creates no profile");
    test_db.drop_database().await;
}

/// `CROFFLE_AI` only seeds the stored default provider of a fresh database;
/// a later start with another value keeps what is stored.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn initial_ai_provider_is_stored_once() {
    let test_db = TestDb::create().await;
    let (url, password) = test_db.url_with_password();
    let profiles = tempfile::tempdir().expect("AI profile root");
    let root = profiles.path().to_str().expect("UTF-8 temporary path");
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
