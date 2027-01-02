//! ACP v1 over stdio. The worker and its authority live exactly as long as this node link.
mod protocol;
#[cfg(all(test, unix))]
mod tests;

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::wire::{FILES, SHELL};

const PACKAGE: &str = "@agentclientprotocol/claude-agent-acp";
const VERSION: &str = "0.120.1";
const CRASH: &str = "adapter_crashed";
const INVALID: &str = "invalid_acp";
const IDLE: Duration = Duration::from_secs(600);
const MAX_LINE: u64 = 4 * 1024 * 1024;
type Result<T, E = &'static str> = std::result::Result<T, E>;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Start { folder: String, task: String },
    Poll,
    Instruct { text: String },
    Answer { text: String },
    Decide { allow: bool },
    Stop,
}

#[derive(Default)]
pub(super) struct Workers(HashMap<String, Worker>);
struct Worker {
    input: mpsc::Sender<Action>,
    events: mpsc::Receiver<Value>,
    task: tokio::task::JoinHandle<()>,
    expires: tokio::time::Instant,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Workers {
    /// A warm or waiting adapter still owns a session and must not be
    /// interrupted by an update without the user's explicit force.
    pub fn busy(&self) -> bool {
        !self.0.is_empty()
    }

    pub async fn close(&mut self) {
        let workers = std::mem::take(&mut self.0);
        for worker in workers.values() {
            worker.task.abort();
        }
        for mut worker in workers.into_values() {
            let _ = (&mut worker.task).await;
        }
    }

    // Even a healthy socket can outlive the engine's database or dispatcher.
    // A warm worker is idle and can wait longer, but never accepts a new start.
    pub fn expire(&mut self) {
        let now = tokio::time::Instant::now();
        self.0.retain(|_, worker| worker.expires > now);
    }

    pub fn serve(&mut self, root: &Path, scopes: u32, id: u64, text: &str) -> Option<String> {
        if !text.contains("croffle/acp") {
            return None;
        }
        let (method, mut args) = crate::mcp::envelope(id, serde_json::from_str(text).ok()?).ok()?;
        if method != "croffle/acp" {
            return None;
        }
        let result = (|| {
            let Some(Value::String(key)) = args.remove("id") else {
                return Err(INVALID);
            };
            if key.len() != 32
                || !key
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            {
                return Err(INVALID);
            }
            let action = serde_json::from_value(Value::Object(args)).map_err(|_| INVALID)?;
            if matches!(action, Action::Stop) {
                self.0.remove(&key);
                return Ok(json!({}));
            }
            if scopes & (SHELL | FILES) != SHELL | FILES {
                return Err("access_revoked");
            }
            if let Action::Start { folder, task } = action {
                self.0
                    .retain(|_, w| !w.task.is_finished() || !w.events.is_empty());
                if self.0.len() >= 8 || self.0.contains_key(&key) {
                    return Err("worker_limit");
                }
                let program = std::env::var_os("CROFFLE_CLAUDE_AGENT_ACP")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .ok_or("adapter_missing")?;
                self.0
                    .insert(key, Worker::start(program, root.to_owned(), folder, task));
                return Ok(json!({}));
            }
            let worker = self.0.get_mut(&key).ok_or("session_lost")?;
            worker.expires = tokio::time::Instant::now() + Duration::from_secs(120);
            if matches!(action, Action::Poll) {
                let mut events = Vec::new();
                let mut bytes = 0;
                while bytes < 6000 && events.len() < 32 {
                    match worker.events.try_recv() {
                        Ok(event) => {
                            bytes += event.to_string().len();
                            if event["kind"] == "done" {
                                worker.expires = tokio::time::Instant::now() + IDLE;
                            }
                            let boundary = matches!(
                                event["kind"].as_str(),
                                Some("question" | "approval" | "done" | "failed")
                            );
                            events.push(event);
                            if boundary {
                                break;
                            }
                        }
                        Err(mpsc::error::TryRecvError::Disconnected) if events.is_empty() => {
                            return Err(CRASH);
                        }
                        Err(_) => break,
                    }
                }
                return Ok(json!({"events":events}));
            }
            worker.input.try_send(action).map_err(|_| "session_lost")?;
            Ok(json!({}))
        })()
        .unwrap_or_else(|error| json!({"error":error}));
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}).to_string())
    }
}

impl Worker {
    fn start(program: PathBuf, root: PathBuf, folder: String, task: String) -> Self {
        let (input, mut commands) = mpsc::channel(1);
        let (output, events) = mpsc::channel(64);
        let task = tokio::spawn(async move {
            let run = async {
                let cwd = folder_path(&root, &folder).await?;
                let mut agent = Agent::spawn(&program, &cwd, output.clone())?;
                timeout(Duration::from_secs(60), agent.open(&cwd))
                    .await
                    .map_err(|_| "startup_timeout")??;
                agent.run(task, &mut commands).await
            };
            if let Err(reason) = timeout(Duration::from_secs(86400), run)
                .await
                .unwrap_or(Err("time_limit"))
            {
                let _ = output.send(json!({"kind":"failed","text":reason})).await;
            }
        });
        Self {
            input,
            events,
            task,
            expires: tokio::time::Instant::now() + Duration::from_secs(120),
        }
    }
}

async fn folder_path(root: &Path, folder: &str) -> Result<PathBuf> {
    let mut path = tokio::fs::canonicalize(root)
        .await
        .map_err(|_| "invalid_folder")?;
    if folder.is_empty() {
        return Err("invalid_folder");
    }
    for part in Path::new(folder).components() {
        match part {
            Component::CurDir => continue,
            Component::Normal(name) => path.push(name),
            _ => return Err("invalid_folder"),
        }
        if !tokio::fs::symlink_metadata(&path)
            .await
            .is_ok_and(|m| m.is_dir())
        {
            return Err("invalid_folder");
        }
    }
    Ok(path)
}

struct Agent {
    child: Box<dyn ChildWrapper>,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    events: mpsc::Sender<Value>,
    session: String,
}
impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}
impl Agent {
    fn spawn(program: &Path, cwd: &Path, events: mpsc::Sender<Value>) -> Result<Self> {
        let mut command = Command::new(program);
        command
            .current_dir(cwd)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for name in [
            "HOME",
            "USERPROFILE",
            "PATH",
            "SystemRoot",
            "APPDATA",
            "LOCALAPPDATA",
            "TMPDIR",
            "TEMP",
            "LANG",
        ] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        let mut wrap = CommandWrap::from(command);
        #[cfg(unix)]
        wrap.wrap(process_wrap::tokio::ProcessGroup::leader());
        #[cfg(windows)]
        wrap.wrap(process_wrap::tokio::JobObject);
        wrap.wrap(KillOnDrop);
        let mut child = wrap.spawn().map_err(|_| "adapter_missing")?;
        let stdin = child.stdin().take().ok_or(CRASH)?;
        let stdout = BufReader::new(child.stdout().take().ok_or(CRASH)?);
        Ok(Self {
            child,
            stdin,
            stdout,
            events,
            session: String::new(),
        })
    }
    async fn send(&mut self, frame: Value) -> Result<()> {
        let mut bytes = serde_json::to_vec(&frame).map_err(|_| INVALID)?;
        bytes.push(b'\n');
        timeout(Duration::from_secs(10), self.stdin.write_all(&bytes))
            .await
            .map_err(|_| "adapter_timeout")?
            .map_err(|_| CRASH)
    }
    async fn receive(&mut self) -> Result<Value> {
        let mut line = Vec::new();
        (&mut self.stdout)
            .take(MAX_LINE)
            .read_until(b'\n', &mut line)
            .await
            .map_err(|_| CRASH)?;
        if line.is_empty() {
            return Err(CRASH);
        }
        if line.last() != Some(&b'\n') {
            return Err("frame_limit");
        }
        let frame: Value = serde_json::from_slice(&line).map_err(|_| INVALID)?;
        if frame["jsonrpc"] != "2.0" {
            return Err(INVALID);
        }
        Ok(frame)
    }
    async fn event(&self, kind: &str, text: &str) -> Result<()> {
        self.emit(json!({"kind":kind,"text":text})).await
    }
    async fn emit(&self, mut value: Value) -> Result<()> {
        if value.to_string().len() > 24576 {
            if matches!(value["kind"].as_str(), Some("question" | "approval")) {
                return Err("request_too_large");
            }
            value["cut"] = true.into();
            let text = value["text"].as_str().ok_or(INVALID)?;
            value["size"] = text
                .len()
                .max(value["size"].as_u64().unwrap_or(0) as usize)
                .into();
            // How a command ended tells more than how it began.
            let ending = value["kind"] == "output";
            // A partial PEM block may have no END marker yet. Inspect the
            // full output before dropping its only recognizable boundary.
            if ending
                && value["text"].as_str().ok_or(INVALID)?.lines().any(|line| {
                    line.find("-----BEGIN")
                        .is_some_and(|at| line[at..].contains("PRIVATE KEY"))
                })
            {
                value["text"] = "[withheld: credential-shaped text]".into();
            }
            while value.to_string().len() > 24576 {
                let Some(Value::String(text)) = value.get_mut("text") else {
                    return Err(INVALID);
                };
                if text.is_empty() {
                    return Err("frame_limit");
                }
                let half = text.len() / 2;
                if ending {
                    // Never turn the tail of a credential-bearing line into
                    // an apparently unrelated value. An over-long single
                    // line has no safe suffix and is omitted altogether.
                    let start = text.ceil_char_boundary(half.max(1));
                    let boundary = text[start..]
                        .find('\n')
                        .map_or(text.len(), |at| start + at + 1);
                    text.drain(..boundary);
                } else {
                    text.truncate(text.floor_char_boundary(half));
                }
            }
        }
        self.events.send(value).await.map_err(|_| CRASH)
    }
}
