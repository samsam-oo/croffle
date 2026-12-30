//! Background commands on a node: its tools `shell_start`, `shell_poll`, and
//! `shell_stop`, which [`crate::chat::job`] and the agent's `/job` use.
//!
//! The engine names each command with [`new_key`] before it asks for it, so
//! that a command whose answer got lost can still be found and stopped. A
//! node that does not know a key never started it, forgot it a day after its
//! end (an older one an hour), or was restarted since, which ends every
//! command.
//!
//! Starting one passes the same checks as a `/run`. Reading one needs a link
//! with [`SHELL`]; the caller checks the bot's grant. [`Hub::stop_command`]
//! needs neither, so access that was withdrawn cannot keep one alive.
//!
//! A node from before these tools answers that it knows no such tool, which
//! is told apart as [`NotStarted::Unsupported`]. One that has them but knows
//! no time limit from the engine refuses a start with one; it is then asked
//! without, and kills the command after [`OLD_HOURS`].

use std::time::Duration;

use crate::db::PgPool;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Expected, Hub, MAX_RESULT_TEXT, SECRET_TIMEOUT, TASK_TIMEOUT, shown, tool_text};
use crate::Fault;
use crate::node_wire::SHELL;
use crate::node_wire::{Frame, MAX_TEXT};
use tokio::sync::oneshot;
use tokio::time::{self, Instant};
use zeroize::{Zeroize, Zeroizing};

/// Time a node has to answer about a command it runs. Short, since it
/// answers from memory and a pass goes on to the next command.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);
/// Hours a node that takes no time limit lets a command run.
pub(crate) const OLD_HOURS: u32 = 1;
/// The node's fixed error for a key it does not know.
const UNKNOWN: &str = "no such command";
/// Its fixed error for one command too many.
const LIMITED: &str = "too many background commands are running on this node";
/// Most bytes of output one [`Hub::command`] can ask for.
pub(crate) const MAX_TAIL: usize = 12 * 1024;

/// How far a command got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Running,
    Exited(i32),
    /// Ended by a signal, where known.
    Signaled(Option<i32>),
    /// Killed because the engine asked for it, or the node lost the scope.
    Stopped,
    /// Killed at its time limit.
    TimedOut,
}

/// What a node said of a command. `Debug` is not derived: the output is
/// private.
pub(crate) struct Report {
    pub(crate) state: State,
    /// `None` when it was not asked for.
    pub(crate) output: Option<String>,
    /// Whether older output is left out.
    pub(crate) cut: bool,
}

/// A command to start.
pub(crate) struct Start<'a> {
    /// Its name, from [`new_key`].
    pub(crate) key: &'a str,
    pub(crate) command: &'a str,
    /// Hours after which the node kills it.
    pub(crate) hours: u32,
}

/// Why a command did not start.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NotStarted {
    /// It never reached the node.
    Unsent(Fault),
    /// The node is too old for background commands.
    Unsupported,
    /// The node refused it with this fixed text.
    Refused(String),
    /// The node runs too many already.
    Limited,
    /// The node did not answer: it may run after all.
    Unanswered,
}

#[derive(Deserialize)]
struct Answer {
    state: String,
    code: Option<i32>,
    signal: Option<i32>,
    #[serde(default)]
    output: String,
    #[serde(default)]
    cut: bool,
}

impl Answer {
    fn report(self) -> Option<Report> {
        let state = match self.state.as_str() {
            "running" => State::Running,
            "exited" => State::Exited(self.code?),
            "signaled" => State::Signaled(self.signal),
            "stopped" => State::Stopped,
            "timed_out" => State::TimedOut,
            _ => return None,
        };
        // No text column can hold a NUL.
        let output = if self.output.contains('\0') {
            self.output.replace('\0', "\u{fffd}")
        } else {
            self.output
        };
        Some(Report {
            state,
            output: Some(output),
            cut: self.cut,
        })
    }
}

/// A fresh name for a command: 128 random bits in lowercase hex.
pub(crate) fn new_key() -> Result<String, Fault> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| Fault::Unavailable)?;
    Ok(hex::encode(bytes))
}

impl Hub {
    /// A private command already authorized by its caller. Its transaction
    /// must remain locked until `written` fires. The request is withdrawn if
    /// the link cannot start writing promptly; the answer is never logged.
    pub(crate) fn private_command(
        &self,
        node: i64,
        tool: &'static str,
        mut arguments: Value,
        written: oneshot::Sender<()>,
    ) -> impl Future<Output = Result<String, Fault>> + use<> {
        let hub = self.clone();
        let settled = tokio::spawn(async move {
            let mut masks = Zeroizing::new(
                arguments["masks"]
                    .as_array()
                    .ok_or(Fault::Invalid)?
                    .iter()
                    .map(|value| value.as_str().map(str::to_owned).ok_or(Fault::Invalid))
                    .collect::<Result<Vec<String>, _>>()?,
            );
            masks.retain(|mask| !mask.is_empty());
            masks.sort_unstable_by_key(|mask| std::cmp::Reverse(mask.len()));
            let id = hub.next_id();
            let text = json!({
                "jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": {"name": tool, "arguments": arguments},
            })
            .to_string();
            for name in ["argv", "masks"] {
                if let Some(values) = arguments[name].as_array_mut() {
                    for value in values {
                        if let Value::String(value) = value {
                            value.zeroize();
                        }
                    }
                }
            }
            if text.len() > MAX_TEXT {
                return Err(Fault::Invalid);
            }
            let frame = Frame {
                kind: "task".to_owned(),
                id,
                text,
                ..Frame::default()
            };
            let deadline = Instant::now() + SECRET_TIMEOUT;
            let queued = hub.queue(node, None, SHELL, Expected::Tool, frame);
            let (sent, carried) = time::timeout_at(deadline, queued)
                .await
                .map_err(|_| Fault::Unavailable)??;
            hub.carried(id, carried, deadline).await?;
            let _ = written.send(());
            let (id, text) = sent.answer(TASK_TIMEOUT).await?.plain()?;
            // Even upgraded nodes are not trusted to omit foreground echoes.
            // Mask before the result is handed to any projection or guard.
            let (mut output, failed) = tool_text(id, &text)?;
            for mask in masks.iter() {
                if output.contains(mask.as_str()) {
                    output = output.replace(mask.as_str(), "[redacted]");
                }
            }
            masks.zeroize();
            Ok(shown(output, failed, MAX_RESULT_TEXT))
        });
        async move { settled.await.map_err(|_| Fault::Unavailable)? }
    }

    /// Whether `node` is linked to this engine process now.
    pub(crate) fn linked(&self, node: i64) -> bool {
        self.table().links.contains_key(&node)
    }

    /// Starts a command on `node` for `bot` and the active `device`, with the
    /// checks of [`Hub::execute`]. Answers the hours it really has, which are
    /// [`OLD_HOURS`] on an older node.
    pub(crate) async fn start_command(
        &self,
        pool: &PgPool,
        device: i64,
        bot: i64,
        node: i64,
        start: Start<'_>,
    ) -> Result<u32, NotStarted> {
        let Start {
            key,
            command,
            mut hours,
        } = start;
        let mut arguments = json!({
            "id": key, "command": command, "seconds": u64::from(hours) * 60 * 60,
        });
        loop {
            let params = json!({"name": "shell_start", "arguments": arguments});
            let (sent, _) = self
                .call(pool, device, bot, Some(node), SHELL, params)
                .await
                .map_err(NotStarted::Unsent)?;
            let answer = async {
                let (id, text) = sent.answer(TASK_TIMEOUT).await?.plain()?;
                tool_text(id, &text)
            };
            return match answer.await {
                Ok((_, false)) => Ok(hours),
                Ok((text, true)) if text == LIMITED => Err(NotStarted::Limited),
                Ok((text, true)) => Err(NotStarted::Refused(text)),
                // The request itself is well-formed: the node does not know
                // its `seconds`, or else the tool. It started nothing.
                Err(Fault::Invalid) if arguments.get("seconds").is_some() => {
                    arguments = json!({"id": key, "command": command});
                    hours = OLD_HOURS;
                    continue;
                }
                Err(Fault::Invalid) => Err(NotStarted::Unsupported),
                Err(_) => Err(NotStarted::Unanswered),
            };
        }
    }

    /// What `node` says of the command `key`, with at most `tail` bytes of
    /// its latest output; `None` when it does not know it. `Unavailable`
    /// while it is offline or does not answer properly, `Forbidden` when its
    /// link may not use the shell.
    pub(crate) async fn command(
        &self,
        node: i64,
        key: &str,
        tail: usize,
    ) -> Result<Option<Report>, Fault> {
        let arguments = json!({"id": key, "tail": tail.min(MAX_TAIL)});
        self.about(node, SHELL, "shell_poll", arguments).await
    }

    /// Kills the command `key` on `node`, if it still runs, and answers how
    /// it ended, without output; otherwise as [`Hub::command`]. Needs no
    /// grant.
    pub(crate) async fn stop_command(&self, node: i64, key: &str) -> Result<Option<Report>, Fault> {
        let report = self
            .about(node, 0, "shell_stop", json!({"id": key}))
            .await?;
        Ok(report.map(|report| Report {
            output: None,
            cut: false,
            ..report
        }))
    }

    async fn about(
        &self,
        node: i64,
        scope: u32,
        tool: &str,
        arguments: Value,
    ) -> Result<Option<Report>, Fault> {
        let params = json!({"name": tool, "arguments": arguments});
        let (sent, _) = self.send(node, scope, "tools/call", Some(params)).await?;
        let (id, text) = sent.answer(ANSWER_TIMEOUT).await?.plain()?;
        match tool_text(id, &text) {
            Ok((text, false)) => serde_json::from_str::<Answer>(&text)
                .ok()
                .and_then(Answer::report)
                .map(Some)
                .ok_or(Fault::Unavailable),
            Ok((text, true)) if text == UNKNOWN => Ok(None),
            // A node that was replaced by an older one knows none either.
            Err(Fault::Invalid) => Ok(None),
            Ok((_, true)) | Err(_) => Err(Fault::Unavailable),
        }
    }
}
