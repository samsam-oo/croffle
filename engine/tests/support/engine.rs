//! The `croffle-engine` executable: one command, or a server until stopped.

use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use croffle_engine::ai;
use serde_json::Value;
use tokio::sync::mpsc;

use super::TestDb;

const BIN: &str = env!("CARGO_BIN_EXE_croffle-engine");
pub const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);

/// Runs the binary with exactly `env` (the inherited environment is cleared
/// so stray `PG*` or `RUST_LOG` variables cannot change the outcome) and,
/// unless `env` names one, an AI home of its own: without any, the engine
/// would keep its generated key under the working directory.
pub async fn run(args: &[&str], env: &[(&str, &str)]) -> Output {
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

pub fn stdout(output: &Output) -> &str {
    std::str::from_utf8(&output.stdout).expect("stdout is UTF-8")
}

pub fn operator_token(output: &Output, prefix: &str) -> Value {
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

pub async fn device_token(db: &TestDb) -> Value {
    let (url, _) = db.url_with_password();
    let output = run(
        &["pair", "device", "https://engine.example.com"],
        &[("DATABASE_URL", &url)],
    )
    .await;
    operator_token(&output, "https://engine.example.com/#pair=")
}

/// A running `croffle-engine` process whose stdout is collected line by
/// line.
#[cfg(unix)]
pub struct EngineProcess {
    child: std::process::Child,
    lines: mpsc::UnboundedReceiver<String>,
    reader: std::thread::JoinHandle<()>,
    log: Vec<String>,
    pub addr: SocketAddr,
    /// Holds the AI home of an engine started without one.
    _home: tempfile::TempDir,
}

#[cfg(unix)]
impl EngineProcess {
    /// Starts the engine on an ephemeral port with only `DATABASE_URL`,
    /// `BIND_ADDR`, `env`, and, unless `env` names one, an AI home of its
    /// own set, and waits for its `listening` log line.
    pub async fn start(database_url: &str, env: &[(&str, &str)]) -> Self {
        Self::start_command(database_url, env, &[]).await
    }

    /// Runs an explicit long-lived command, such as the health-only candidate.
    pub async fn start_command(database_url: &str, env: &[(&str, &str)], args: &[&str]) -> Self {
        let home = tempfile::tempdir().expect("temporary directory");
        let mut child = Command::new(BIN)
            .args(args)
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
    pub async fn stop(self) -> (Output, Vec<String>) {
        self.signal("TERM");
        self.exited().await
    }

    /// Sends the signal `name` (as `kill` spells it, such as `USR1`).
    pub fn signal(&self, name: &str) {
        let signalled = Command::new("kill")
            .args([&format!("-{name}"), &self.child.id().to_string()])
            .status()
            .expect("run kill");
        assert!(signalled.success(), "SIG{name} delivered");
    }

    /// Whether the engine still runs.
    pub fn running(&mut self) -> bool {
        self.child.try_wait().expect("check engine").is_none()
    }

    /// Reads the log until a line contains `needle`.
    pub async fn wait_for_log(&mut self, needle: &str) {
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
    pub async fn exited(self) -> (Output, Vec<String>) {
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
