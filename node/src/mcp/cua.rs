//! Client for the MIT-licensed cua-driver executable.
//!
//! Each action starts `<driver> mcp --text-only`, speaks MCP (protocol
//! revision `2025-06-18`) as newline-delimited JSON-RPC over the child's
//! stdio: `initialize`, `notifications/initialized`, then exactly one
//! `tools/call`. Closing stdin ends the session; the child is killed on
//! timeout or drop. `--text-only` makes the driver withhold image content,
//! and any non-text content block is dropped here as well.
//!
//! cua-driver is a separate program. Nothing from it is linked into the node.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;
use tokio::time::timeout;

use super::PROTOCOL_VERSION;

/// Operator setting: absolute path of the cua-driver executable. Unset,
/// empty, or relative leaves Computer Use disabled.
pub const DRIVER_ENV: &str = "CROFFLE_CUA_DRIVER";

/// Time allowed for one complete driver session.
const LIMIT: Duration = Duration::from_secs(15);
/// Time allowed for the driver to exit after stdin closes.
const REAP: Duration = Duration::from_secs(2);
/// Largest accepted line from the driver.
const MAX_LINE: u64 = 256 * 1024;
/// Most messages skipped while waiting for one response.
const MAX_MESSAGES: usize = 64;

/// One desktop has one pointer and keyboard: actions run one at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::const_new(());

/// The text a driver tool call returned, and whether the tool reported failure.
#[derive(Debug, PartialEq)]
pub(super) struct Reply {
    pub text: String,
    pub error: bool,
}

/// A configured cua-driver executable.
#[derive(Debug)]
pub(super) struct Driver {
    program: PathBuf,
    limit: Duration,
}

impl Driver {
    /// Reads [`DRIVER_ENV`]; `None` means Computer Use is disabled.
    pub(super) fn from_env() -> Option<Self> {
        let program = PathBuf::from(std::env::var_os(DRIVER_ENV)?);
        program.is_absolute().then_some(Self {
            program,
            limit: LIMIT,
        })
    }

    #[cfg(test)]
    pub(super) fn new(program: PathBuf, limit: Duration) -> Self {
        Self { program, limit }
    }

    /// Runs one cua-driver tool call in a fresh driver session.
    pub(super) async fn call(&self, tool: &str, arguments: Value) -> Result<Reply, &'static str> {
        let _turn = ONE_AT_A_TIME.lock().await;
        let mut command = Command::new(&self.program);
        command
            .args(["mcp", "--text-only"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        for (key, _) in std::env::vars_os() {
            if hidden(&key) {
                command.env_remove(key);
            }
        }
        let mut child = command
            .spawn()
            .map_err(|_| "computer use backend could not start")?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("computer use backend could not start");
        };
        let Ok(reply) = timeout(self.limit, session(stdin, stdout, tool, arguments)).await else {
            // Best effort: the child is also killed when dropped.
            let _killed = child.kill().await;
            return Err("computer use backend timed out");
        };
        if timeout(REAP, child.wait()).await.is_err() {
            let _killed = child.kill().await;
        }
        reply
    }
}

/// Environment entries never passed to the driver: croffle's own settings.
fn hidden(key: &OsStr) -> bool {
    key.to_str()
        .is_none_or(|key| key.to_ascii_uppercase().starts_with("CROFFLE_"))
}

async fn session(
    mut stdin: ChildStdin,
    stdout: ChildStdout,
    tool: &str,
    arguments: Value,
) -> Result<Reply, &'static str> {
    let mut stdout = BufReader::new(stdout);
    send(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": {"name": "croffle-node", "version": env!("CARGO_PKG_VERSION")},
            },
        }),
    )
    .await?;
    let initialized = receive(&mut stdout, 1).await?;
    if initialized["result"]["protocolVersion"].as_str() != Some(PROTOCOL_VERSION) {
        return Err("computer use backend speaks an unsupported protocol");
    }
    send(
        &mut stdin,
        &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    )
    .await?;
    send(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {"name": tool, "arguments": arguments},
        }),
    )
    .await?;
    let response = receive(&mut stdout, 2).await?;
    drop(stdin);
    reply(&response)
}

async fn send(stdin: &mut ChildStdin, message: &Value) -> Result<(), &'static str> {
    let mut line = message.to_string().into_bytes();
    line.push(b'\n');
    stdin
        .write_all(&line)
        .await
        .map_err(|_| "computer use backend closed the session")?;
    stdin
        .flush()
        .await
        .map_err(|_| "computer use backend closed the session")
}

/// Reads messages until the response with `id`, skipping notifications.
async fn receive(stdout: &mut BufReader<ChildStdout>, id: u64) -> Result<Value, &'static str> {
    let mut line = Vec::new();
    for _ in 0..MAX_MESSAGES {
        line.clear();
        let read = (&mut *stdout)
            .take(MAX_LINE)
            .read_until(b'\n', &mut line)
            .await
            .map_err(|_| "computer use backend closed the session")?;
        if read == 0 {
            return Err("computer use backend closed the session");
        }
        if line.last() != Some(&b'\n') {
            return Err("computer use backend sent an invalid response");
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let message: Value = serde_json::from_slice(&line)
            .map_err(|_| "computer use backend sent an invalid response")?;
        if message.get("method").is_none() && message["id"].as_u64() == Some(id) {
            return Ok(message);
        }
    }
    Err("computer use backend sent an invalid response")
}

/// Extracts the text content of a `tools/call` response.
fn reply(response: &Value) -> Result<Reply, &'static str> {
    if response.get("error").is_some() {
        return Err("computer use backend rejected the action");
    }
    let result = &response["result"];
    let content = result["content"]
        .as_array()
        .ok_or("computer use backend sent an invalid response")?;
    let error = match result.get("isError") {
        None => false,
        Some(flag) => flag
            .as_bool()
            .ok_or("computer use backend sent an invalid response")?,
    };
    let text = content
        .iter()
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let text = match (text.is_empty(), error) {
        (false, _) => text,
        (true, false) => "action completed".to_owned(),
        (true, true) => "action failed".to_owned(),
    };
    Ok(Reply { text, error })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn croffle_settings_never_reach_the_driver() {
        assert!(hidden(OsStr::new("CROFFLE_NODE_STATE")));
        assert!(hidden(OsStr::new("croffle_node_scopes")));
        assert!(!hidden(OsStr::new("DISPLAY")));
        assert!(!hidden(OsStr::new("WAYLAND_DISPLAY")));
    }

    #[test]
    fn reply_keeps_text_and_drops_other_content() {
        let response = json!({"jsonrpc": "2.0", "id": 2, "result": {"content": [
            {"type": "image", "data": "AA==", "mimeType": "image/png"},
            {"type": "text", "text": "clicked"},
            {"type": "text", "text": "done"},
        ]}});
        assert_eq!(
            reply(&response),
            Ok(Reply {
                text: "clicked\ndone".to_owned(),
                error: false
            })
        );
        let failed = json!({"result": {"content": [], "isError": true}});
        assert_eq!(
            reply(&failed),
            Ok(Reply {
                text: "action failed".to_owned(),
                error: true
            })
        );
        assert!(reply(&json!({"error": {"code": -32602, "message": "bad"}})).is_err());
        assert!(reply(&json!({"result": {}})).is_err());
        assert!(reply(&json!({"result": {"content": [], "isError": "yes"}})).is_err());
    }

    #[tokio::test]
    async fn missing_executable_is_a_safe_error() {
        let driver = Driver::new(
            std::env::temp_dir().join("croffle-no-such-cua-driver"),
            Duration::from_secs(5),
        );
        assert_eq!(
            driver.call("click", json!({})).await,
            Err("computer use backend could not start")
        );
    }

    /// Fake cua-driver executables: POSIX shell scripts speaking stdio MCP.
    /// They touch no screen and no network.
    #[cfg(unix)]
    pub(in crate::mcp) mod fake {
        use std::os::unix::fs::PermissionsExt;
        use std::path::{Path, PathBuf};

        use tempfile::TempDir;

        pub const INITIALIZED: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"fake","version":"0"}}}"#;

        /// A temporary directory holding one fake driver; removed on drop.
        pub struct Fake {
            dir: TempDir,
        }

        impl Fake {
            /// Writes `body` as the driver script. `$log` names a file the
            /// script may append received lines to.
            pub fn new(body: &str) -> Self {
                let dir = tempfile::tempdir().expect("temporary directory");
                let script = format!(
                    "#!/bin/sh\nlog=\"$(dirname \"$0\")/log\"\nprintf '%s\\n' \"$*\" > \"$(dirname \"$0\")/args\"\n{body}\n"
                );
                let program = dir.path().join("cua-driver");
                std::fs::write(&program, script).expect("fake driver script");
                std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700))
                    .expect("fake driver permissions");
                Self { dir }
            }

            /// A driver that answers the handshake, records every line, and
            /// replies to the tool call with `response`.
            pub fn answering(response: &str) -> Self {
                Self::new(&format!(
                    "IFS= read -r line; printf '%s\\n' \"$line\" >> \"$log\"\n\
                     printf '%s\\n' '{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/message\",\"params\":{{}}}}'\n\
                     printf '%s\\n' '{INITIALIZED}'\n\
                     IFS= read -r line; printf '%s\\n' \"$line\" >> \"$log\"\n\
                     IFS= read -r line; printf '%s\\n' \"$line\" >> \"$log\"\n\
                     printf '%s\\n' '{response}'\n\
                     IFS= read -r line || exit 0\n\
                     exit 3"
                ))
            }

            pub fn program(&self) -> PathBuf {
                self.dir.path().join("cua-driver")
            }

            pub fn args(&self) -> String {
                read(&self.dir.path().join("args"))
            }

            /// The JSON lines the driver received.
            pub fn received(&self) -> Vec<serde_json::Value> {
                read(&self.dir.path().join("log"))
                    .lines()
                    .filter_map(|line| serde_json::from_str(line).ok())
                    .collect()
            }
        }

        fn read(path: &Path) -> String {
            std::fs::read_to_string(path).unwrap_or_default()
        }
    }

    #[cfg(unix)]
    mod session {
        use super::fake::{Fake, INITIALIZED};
        use super::*;

        fn driver(fake: &Fake) -> Driver {
            Driver::new(fake.program(), Duration::from_secs(10))
        }

        #[tokio::test]
        async fn speaks_mcp_over_stdio_and_returns_text() {
            let fake = Fake::answering(
                r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"image","data":"AA==","mimeType":"image/png"},{"type":"text","text":"clicked"}]}}"#,
            );
            let arguments = json!({"scope": "desktop", "x": 3, "y": 4});
            assert_eq!(
                driver(&fake).call("click", arguments.clone()).await,
                Ok(Reply {
                    text: "clicked".to_owned(),
                    error: false
                })
            );
            assert_eq!(fake.args().trim(), "mcp --text-only");
            let received = fake.received();
            assert_eq!(received.len(), 3);
            assert_eq!(received[0]["method"], "initialize");
            assert_eq!(received[0]["id"], 1);
            assert_eq!(received[0]["params"]["protocolVersion"], PROTOCOL_VERSION);
            assert_eq!(
                received[1],
                json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
            );
            assert_eq!(
                received[2],
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {"name": "click", "arguments": arguments},
                })
            );
        }

        #[tokio::test]
        async fn tool_failures_are_reported_as_errors() {
            let fake = Fake::answering(
                r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"background_unavailable"}],"isError":true}}"#,
            );
            assert_eq!(
                driver(&fake).call("press_key", json!({})).await,
                Ok(Reply {
                    text: "background_unavailable".to_owned(),
                    error: true
                })
            );
        }

        #[tokio::test]
        async fn protocol_errors_are_sanitized() {
            let fake = Fake::answering(
                r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32602,"message":"secret detail"}}"#,
            );
            assert_eq!(
                driver(&fake).call("click", json!({})).await,
                Err("computer use backend rejected the action")
            );
        }

        #[tokio::test]
        async fn rejects_an_unsupported_protocol_version() {
            let fake = Fake::new(
                r#"IFS= read -r line
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05","capabilities":{}}}'
IFS= read -r line"#,
            );
            assert_eq!(
                driver(&fake).call("click", json!({})).await,
                Err("computer use backend speaks an unsupported protocol")
            );
        }

        #[tokio::test]
        async fn rejects_garbage_and_early_exit() {
            let garbage = Fake::new("IFS= read -r line\nprintf 'not json\\n'");
            assert_eq!(
                driver(&garbage).call("click", json!({})).await,
                Err("computer use backend sent an invalid response")
            );
            let quits = Fake::new(&format!(
                "IFS= read -r line\nprintf '%s\\n' '{INITIALIZED}'\nexit 1"
            ));
            assert_eq!(
                driver(&quits).call("click", json!({})).await,
                Err("computer use backend closed the session")
            );
        }

        #[tokio::test]
        async fn oversized_lines_are_refused() {
            let fake = Fake::new("IFS= read -r line\nhead -c 300000 /dev/zero | tr '\\0' 'a'");
            assert_eq!(
                driver(&fake).call("click", json!({})).await,
                Err("computer use backend sent an invalid response")
            );
        }

        #[tokio::test]
        async fn a_hung_driver_times_out_and_is_killed() {
            let fake = Fake::new("exec sleep 30");
            let driver = Driver::new(fake.program(), Duration::from_millis(300));
            let started = std::time::Instant::now();
            assert_eq!(
                driver.call("click", json!({})).await,
                Err("computer use backend timed out")
            );
            assert!(started.elapsed() < Duration::from_secs(5));
        }
    }
}
