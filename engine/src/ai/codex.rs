//! Codex adapter: one `codex app-server` process per turn, speaking its
//! JSON-RPC protocol over stdio.
//!
//! Each turn starts a process for the account's profile, sends `initialize`
//! (with the experimental API, which dynamic tools and environments need)
//! and `initialized`, checks `account/read` (whose ChatGPT e-mail becomes
//! the account label once validated), then resumes the stored thread
//! with `thread/resume` or starts one with `thread/start`, and sends
//! `turn/start`. A rejected resume (for example a thread Codex no longer has)
//! is [`Fault::Conflict`], so the caller retries once without it. Only
//! `item/agentMessage/delta` notifications of that thread become chat text,
//! until `turn/completed`; the thread id is returned for the next resume.
//!
//! The process runs without Codex's own execution tools: the flags in
//! [`ARGS`] switch off the shell, unified exec, file viewing, apps, plugins,
//! browsers, computer use, and hooks; threads use the read-only
//! sandbox, the `never` approval policy, no execution environments (so
//! nested tools such as `apply_patch` have nowhere to run), and no web
//! search, so it cannot run the `croffle` helper command either; their
//! configuration also turns off sub-agents. The model
//! reaches the node and the chat's linked rooms only through the `croffle`
//! dynamic tool, whose `item/tool/call` requests go to
//! [`Turn::tool`](super::Turn::tool) and so through the risk gate and
//! approvals. Approval requests are declined, MCP elicitations are declined,
//! and every other server request gets a JSON-RPC error. Error prose, tool
//! payloads, and raw frames are never logged or returned; failures become a
//! coarse [`Fault`].
//!
//! The code-mode host stays on: in the pinned version the model sees
//! dynamic tools only inside its code-mode `exec` tool (as
//! `tools.croffle({action})`), and a thread created without it can never
//! reach `croffle`, even when resumed with it on.

use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::io::BufReader;
use tokio::process::{ChildStdin, ChildStdout, Command};

use super::Turn;
use crate::Fault;

/// Name of the dynamic tool.
const TOOL: &str = "croffle";
/// How long a finished turn's process may take to exit after its stdin
/// closes, so Codex can finish writing the thread before it is killed.
const EXIT_GRACE: Duration = Duration::from_secs(5);
/// JSON-RPC error code for server requests this client does not serve.
const UNSUPPORTED: i64 = -32601;

/// Arguments of every turn. Each `--disable` names a feature of the pinned
/// Codex version that gives the model a tool of its own; an unknown feature
/// name makes the app server exit, so a version change needs this list
/// checked against `codex features list`. `code_mode_host` must stay
/// enabled; see the module documentation.
const ARGS: [&str; 35] = [
    "app-server",
    "--listen",
    "stdio://",
    "--disable",
    "shell_tool",
    "--disable",
    "unified_exec",
    "--disable",
    "apps",
    "--disable",
    "plugins",
    "--disable",
    "remote_plugin",
    "--disable",
    "browser_use",
    "--disable",
    "browser_use_external",
    "--disable",
    "computer_use",
    "--disable",
    "in_app_browser",
    "--disable",
    "image_generation",
    "--disable",
    "view_image",
    "--disable",
    "multi_agent",
    "--disable",
    "tool_suggest",
    "--disable",
    "skill_mcp_dependency_install",
    "--disable",
    "hooks",
    "--disable",
    "workspace_dependencies",
];

/// Runs one turn and returns the Codex thread id for the next resume.
pub(super) async fn run(mut command: Command, turn: &Turn<'_>) -> Result<String, Fault> {
    command.args(ARGS);
    let mut child = super::spawn(command)?;
    let stdin = child.stdin().take().ok_or(Fault::Unavailable)?;
    let reader = BufReader::new(child.stdout().take().ok_or(Fault::Unavailable)?);
    let mut rpc = Rpc {
        turn,
        stdin,
        reader,
        next: 0,
    };
    let thread = rpc.converse().await?;
    // Closing stdin ends the app server; a slow exit only costs the grace
    // period and dropping the child kills its process group either way.
    drop(rpc);
    let _exited = tokio::time::timeout(EXIT_GRACE, child.wait()).await;
    Ok(thread)
}

/// The client side of one app-server connection.
struct Rpc<'t, 'a> {
    turn: &'t Turn<'a>,
    stdin: ChildStdin,
    reader: BufReader<ChildStdout>,
    next: u64,
}

impl Rpc<'_, '_> {
    async fn converse(&mut self) -> Result<String, Fault> {
        accepted(
            self.call(
                "initialize",
                json!({
                    "clientInfo": {"name": "croffle", "version": env!("CARGO_PKG_VERSION")},
                    "capabilities": {"experimentalApi": true},
                }),
            )
            .await?,
        )?;
        self.turn
            .send(&mut self.stdin, &json!({"method": "initialized"}))
            .await?;
        let account = accepted(self.call("account/read", json!({})).await?)?;
        match account.get("account") {
            Some(Value::Object(account)) => {
                // A ChatGPT login reports its e-mail; it becomes the
                // account label if `data::checked` finds it safe.
                if let Some(email) = account.get("email").and_then(Value::as_str) {
                    self.turn.account_label(email);
                }
            }
            Some(Value::Null) => return Err(Fault::Unauthorized),
            _ => return Err(Fault::Unavailable),
        }
        let thread = self.thread().await?;
        self.stream(thread).await
    }

    /// Resumes the stored thread or starts a new one when there is none.
    async fn thread(&mut self) -> Result<String, Fault> {
        if let Some(id) = self.turn.resume {
            let mut params = self.thread_params();
            params.insert("threadId".into(), id.into());
            // The reply would otherwise carry the whole history.
            params.insert("excludeTurns".into(), true.into());
            let reply = self
                .call("thread/resume", params.into())
                .await?
                .map_err(|_| Fault::Conflict)?;
            return match uuid(&reply["thread"]["id"]) {
                Some(thread) if thread == id => Ok(thread),
                _ => Err(Fault::Unavailable),
            };
        }
        let mut params = self.thread_params();
        params.insert("environments".into(), json!([]));
        params.insert(
            "dynamicTools".into(),
            json!([{
                "type": "function",
                "name": TOOL,
                "description": super::TOOL_DESCRIPTION,
                "inputSchema": {
                    "type": "object",
                    "properties": {"action": {"type": "string"}},
                    "required": ["action"],
                    "additionalProperties": false,
                },
            }]),
        );
        let reply = accepted(self.call("thread/start", params.into()).await?)?;
        uuid(&reply["thread"]["id"]).ok_or(Fault::Unavailable)
    }

    /// Settings shared by `thread/start` and `thread/resume`.
    fn thread_params(&self) -> Map<String, Value> {
        let mut params = Map::new();
        params.insert("sandbox".into(), "read-only".into());
        params.insert("approvalPolicy".into(), "never".into());
        // `agents.enabled` removes the sub-agent (collaboration) tools,
        // which `--disable multi_agent` leaves in place.
        params.insert(
            "config".into(),
            json!({"web_search": "disabled", "agents": {"enabled": false}}),
        );
        if !self.turn.model.is_empty() {
            params.insert("model".into(), self.turn.model.into());
        }
        params
    }

    /// Starts the turn and forwards its text until `turn/completed`.
    async fn stream(&mut self, thread: String) -> Result<String, Fault> {
        let id = self
            .request(
                "turn/start",
                json!({
                    "threadId": thread,
                    "input": [{"type": "text", "text": self.turn.prompt, "text_elements": []}],
                    "environments": [],
                    "approvalPolicy": "never",
                }),
            )
            .await?;
        let mut item: Option<String> = None;
        let mut failure = None;
        loop {
            let message = self.turn.line(&mut self.reader).await?;
            let Some(method) = message["method"].as_str() else {
                if message["id"] == id && message.get("result").is_none() {
                    return Err(Fault::Unavailable);
                }
                continue;
            };
            if message.get("id").is_some() {
                self.serve(&message, Some(&thread)).await?;
                continue;
            }
            let params = &message["params"];
            if params["threadId"] != thread.as_str() {
                continue;
            }
            match method {
                "item/agentMessage/delta" => {
                    let (Some(item_id), Some(delta)) =
                        (params["itemId"].as_str(), params["delta"].as_str())
                    else {
                        return Err(Fault::Unavailable);
                    };
                    if delta.is_empty() {
                        continue;
                    }
                    // Separate the turn's messages, for example progress
                    // notes before a tool call and the final answer.
                    if item.as_deref() != Some(item_id) {
                        if item.is_some() {
                            self.turn.text("\n\n").await?;
                        }
                        item = Some(item_id.to_owned());
                    }
                    self.turn.text(delta).await?;
                }
                "error" => {
                    let error = fault(&params["error"]);
                    if params["willRetry"] == false {
                        failure = Some(error);
                    } else if !self.turn.acted()
                        && matches!(error, Fault::Unauthorized | Fault::Limited)
                    {
                        // Codex retries these without end (a signed-out
                        // account reconnects forever); before any output the
                        // next account is the better retry.
                        return Err(error);
                    }
                }
                "turn/completed" => {
                    let done = &params["turn"];
                    return match done["status"].as_str() {
                        Some("completed") => Ok(thread),
                        Some("failed") if done["error"].is_object() => Err(fault(&done["error"])),
                        Some("failed") => Err(failure.unwrap_or(Fault::Unavailable)),
                        _ => Err(Fault::Unavailable),
                    };
                }
                _ => {}
            }
        }
    }

    /// Sends a request and returns its id.
    async fn request(&mut self, method: &str, params: Value) -> Result<u64, Fault> {
        self.next += 1;
        let id = self.next;
        self.turn
            .send(
                &mut self.stdin,
                &json!({"id": id, "method": method, "params": params}),
            )
            .await?;
        Ok(id)
    }

    /// Sends a request and waits for its reply: `Ok(result)` or `Err(error)`
    /// for a JSON-RPC error. Server requests that arrive meanwhile are
    /// answered; notifications are skipped.
    async fn call(&mut self, method: &str, params: Value) -> Result<Result<Value, Value>, Fault> {
        let id = self.request(method, params).await?;
        loop {
            let mut message = self.turn.line(&mut self.reader).await?;
            if message.get("method").is_some() {
                self.serve(&message, None).await?;
            } else if message["id"] == id {
                return Ok(match message.get_mut("result") {
                    Some(result) => Ok(result.take()),
                    None => Err(message["error"].take()),
                });
            }
        }
    }

    async fn serve(&mut self, message: &Value, thread: Option<&str>) -> Result<(), Fault> {
        match answer(message, thread, self.turn).await {
            Some(reply) => self.turn.send(&mut self.stdin, &reply).await,
            None => Ok(()),
        }
    }
}

fn accepted(reply: Result<Value, Value>) -> Result<Value, Fault> {
    reply.map_err(|_| Fault::Unavailable)
}

/// The reply to a server request, or `None` for a notification. Only a
/// `croffle` call on the running turn's thread reaches the turn.
async fn answer(message: &Value, thread: Option<&str>, turn: &Turn<'_>) -> Option<Value> {
    let id = message.get("id")?;
    let params = &message["params"];
    let result = match message["method"].as_str() {
        Some("item/tool/call") => {
            let running = thread.is_some_and(|thread| params["threadId"] == thread);
            Some(call(params, running, turn).await)
        }
        Some("item/commandExecution/requestApproval" | "item/fileChange/requestApproval") => {
            Some(json!({"decision": "decline"}))
        }
        Some("execCommandApproval" | "applyPatchApproval") => Some(json!({"decision": "denied"})),
        Some("mcpServer/elicitation/request") => Some(json!({"action": "decline"})),
        _ => None,
    };
    Some(match result {
        Some(result) => json!({"id": id, "result": result}),
        None => json!({"id": id, "error": {"code": UNSUPPORTED, "message": "unsupported"}}),
    })
}

/// Runs one `croffle` call through the turn. A refused or failed action is
/// reported to the model as a failed call with the fault code only.
async fn call(params: &Value, running: bool, turn: &Turn<'_>) -> Value {
    let action = match (params["tool"].as_str(), params["arguments"].as_object()) {
        (Some(TOOL), Some(arguments))
            if running && params["namespace"].is_null() && arguments.len() == 1 =>
        {
            arguments["action"].as_str()
        }
        _ => None,
    };
    let outcome = match action {
        Some(action) => turn.tool(action).await,
        None => Err(Fault::Invalid),
    };
    let (text, success) = match &outcome {
        Ok(output) => (output.as_str(), true),
        Err(fault) => (fault.code(), false),
    };
    json!({"contentItems": [{"type": "inputText", "text": text}], "success": success})
}

/// Maps a `TurnError` by its `codexErrorInfo`: authentication failures and
/// usage, rate, or spend limits move on to the next account.
fn fault(error: &Value) -> Fault {
    let info = &error["codexErrorInfo"];
    match info.as_str() {
        Some("unauthorized") => Fault::Unauthorized,
        Some(
            "usageLimitExceeded"
            | "rateLimitExceeded"
            | "apiKeySpendLimitExceeded"
            | "projectSpendLimitExceeded"
            | "organizationSpendLimitExceeded"
            | "gatewaySpendLimitExceeded",
        ) => Fault::Limited,
        Some(_) => Fault::Unavailable,
        // The connection variants each wrap an optional HTTP status.
        None => match info
            .as_object()
            .filter(|variant| variant.len() == 1)
            .and_then(|variant| variant.values().next())
            .and_then(|detail| detail["httpStatusCode"].as_u64())
        {
            Some(401 | 403) => Fault::Unauthorized,
            Some(402 | 429) => Fault::Limited,
            _ => Fault::Unavailable,
        },
    }
}

/// Accepts only a canonical lowercase hyphenated UUID, as Codex writes
/// thread ids.
fn uuid(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let canonical = text.len() == 36
        && text.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => matches!(byte, b'0'..=b'9' | b'a'..=b'f'),
        });
    canonical.then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;

    use super::*;
    use crate::ai::{IDLE, Piece};
    use tokio::sync::mpsc;

    const THREAD: &str = "01a28f30-ce1f-78d3-acd1-04c36eeec3c9";

    /// Answers tool calls (`/run ls` succeeds, anything else is forbidden)
    /// and collects every piece as text, `tool:<action>`, or `fallback:`.
    fn gate(mut rx: mpsc::Receiver<Piece>) -> tokio::task::JoinHandle<Vec<String>> {
        tokio::spawn(async move {
            let mut seen = Vec::new();
            while let Some(piece) = rx.recv().await {
                match piece {
                    Piece::Text(text) => seen.push(text),
                    Piece::Tool { action, reply } => {
                        let outcome = if action == "/run ls" {
                            Ok("listing".to_owned())
                        } else {
                            Err(Fault::Forbidden)
                        };
                        seen.push(format!("tool:{action}"));
                        let _sent = reply.send(outcome);
                    }
                    Piece::Fallback(next) => seen.push(format!("fallback:{next}")),
                }
            }
            seen
        })
    }

    fn test_turn(tx: &mpsc::Sender<Piece>) -> Turn<'_> {
        Turn::new("hi", "", None, tx, IDLE)
    }

    /// A fake app server: `sh -c SCRIPT app-server --listen ...`, so the
    /// script sees the adapter's arguments as `$0 $@`.
    fn fake(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        command
    }

    /// Handshake of every fake: checks the flags, answers `initialize`,
    /// skips `initialized`, and reports a signed-in account.
    const HANDSHAKE: &str = r#"
[ "$0" = app-server ] && [ "$1 $2" = "--listen stdio://" ] || exit 1
case " $* " in *" --disable shell_tool "*) ;; *) exit 1 ;; esac
case " $* " in *" --disable unified_exec "*) ;; *) exit 1 ;; esac
case " $* " in *" --disable code_mode_host "*) exit 1 ;; esac
read -r l; case $l in *'"method":"initialize"'*'"experimentalApi":true'*) ;; *) exit 1 ;; esac
printf '%s\n' '{"id":1,"result":{"userAgent":"x"}}'
read -r l; case $l in *'"method":"initialized"'*) ;; *) exit 1 ;; esac
read -r l; case $l in *'"method":"account/read"'*) ;; *) exit 1 ;; esac
printf '%s\n' '{"method":"remoteControl/status/changed","params":{"status":"disabled"}}'
printf '%s\n' '{"id":2,"result":{"account":{"type":"chatgpt","email":"someone@example.com","planType":"plus"},"requiresOpenaiAuth":true}}'
"#;

    #[tokio::test]
    async fn streams_a_new_thread_and_gates_tool_calls() {
        let script = format!(
            r#"{HANDSHAKE}
read -r l; case $l in *'"id":3'*'"method":"thread/start"'*) ;; *) exit 1 ;; esac
case $l in *'"agents":{{"enabled":false}}'*) ;; *) exit 1 ;; esac
case $l in *'"web_search":"disabled"'*) ;; *) exit 1 ;; esac
case $l in *'"approvalPolicy":"never"'*) ;; *) exit 1 ;; esac
case $l in *'"sandbox":"read-only"'*) ;; *) exit 1 ;; esac
case $l in *'"environments":[]'*) ;; *) exit 1 ;; esac
case $l in *'"dynamicTools":[{{'*'"name":"croffle"'*) ;; *) exit 1 ;; esac
case $l in *'"model"'*) exit 1 ;; esac
printf '%s\n' '{{"id":3,"result":{{"thread":{{"id":"{THREAD}"}}}}}}'
read -r l; case $l in *'"id":4'*'"method":"turn/start"'*'"text":"hi"'*) ;; *) exit 1 ;; esac
printf '%s\n' '{{"method":"turn/started","params":{{"threadId":"{THREAD}","turn":{{"id":"t1"}}}}}}'
printf '%s\n' '{{"id":4,"result":{{"turn":{{"id":"t1","items":[],"status":"inProgress"}}}}}}'
printf '%s\n' '{{"method":"item/agentMessage/delta","params":{{"threadId":"{THREAD}","turnId":"t1","itemId":"m1","delta":"Hel"}}}}'
printf '%s\n' '{{"method":"item/agentMessage/delta","params":{{"threadId":"other","turnId":"t9","itemId":"m9","delta":"x"}}}}'
printf '%s\n' '{{"method":"item/agentMessage/delta","params":{{"threadId":"{THREAD}","turnId":"t1","itemId":"m1","delta":"lo"}}}}'
printf '%s\n' '{{"id":"r1","method":"item/tool/call","params":{{"threadId":"{THREAD}","turnId":"t1","callId":"c1","tool":"croffle","arguments":{{"action":"/run ls"}}}}}}'
read -r l; case $l in *'"id":"r1"'*'"success":true'*'"listing"'*|*'"id":"r1"'*'"listing"'*'"success":true'*) ;; *) exit 1 ;; esac
printf '%s\n' '{{"id":"r2","method":"item/commandExecution/requestApproval","params":{{"threadId":"{THREAD}"}}}}'
read -r l; case $l in *'"id":"r2"'*'"decision":"decline"'*) ;; *) exit 1 ;; esac
printf '%s\n' '{{"method":"item/agentMessage/delta","params":{{"threadId":"{THREAD}","turnId":"t1","itemId":"m2","delta":"Done"}}}}'
printf '%s\n' '{{"method":"turn/completed","params":{{"threadId":"{THREAD}","turn":{{"id":"t1","items":[],"status":"completed"}}}}}}'
read -r l
"#
        );
        let (tx, rx) = mpsc::channel(8);
        let seen = gate(rx);
        let turn = test_turn(&tx);
        let thread = run(fake(&script), &turn).await;
        assert_eq!(
            turn.label.get().map(String::as_str),
            Some("someone@example.com")
        );
        drop(turn);
        drop(tx);
        assert_eq!(thread, Ok(THREAD.to_owned()));
        assert_eq!(
            seen.await.ok(),
            Some(
                ["Hel", "lo", "tool:/run ls", "\n\n", "Done"]
                    .map(str::to_owned)
                    .to_vec()
            )
        );
    }

    #[tokio::test]
    async fn resumes_the_stored_thread_or_reports_it_gone() {
        let script = format!(
            r#"{HANDSHAKE}
read -r l; case $l in *'"method":"thread/resume"'*'"threadId":"{THREAD}"'*) ;; *) exit 1 ;; esac
case $l in *'"agents":{{"enabled":false}}'*) ;; *) exit 1 ;; esac
case $l in *'"approvalPolicy":"never"'*'"sandbox":"read-only"'*) ;; *) exit 1 ;; esac
case $l in *'"model":"gpt-x"'*) ;; *) exit 1 ;; esac
case $l in *'"excludeTurns":true'*) ;; *) exit 1 ;; esac
printf '%s\n' '{{"id":3,"result":{{"thread":{{"id":"{THREAD}"}}}}}}'
read -r l; case $l in *'"id":4'*'"method":"turn/start"'*) ;; *) exit 1 ;; esac
printf '%s\n' '{{"id":4,"result":{{"turn":{{"id":"t2"}}}}}}'
printf '%s\n' '{{"method":"turn/completed","params":{{"threadId":"{THREAD}","turn":{{"id":"t2","status":"completed"}}}}}}'
"#
        );
        let (tx, mut rx) = mpsc::channel(8);
        let turn = Turn::new("hi", "gpt-x", Some(THREAD), &tx, IDLE);
        assert_eq!(run(fake(&script), &turn).await, Ok(THREAD.to_owned()));

        let gone = format!(
            r#"{HANDSHAKE}
read -r l; case $l in *'"method":"thread/resume"'*) ;; *) exit 1 ;; esac
printf '%s\n' '{{"error":{{"code":-32600,"message":"no rollout found"}},"id":3}}'
read -r l; exit 1
"#
        );
        assert_eq!(run(fake(&gone), &turn).await, Err(Fault::Conflict));
        assert!(!turn.acted());
        drop(turn);
        drop(tx);
        assert!(rx.recv().await.is_none());
    }

    #[tokio::test]
    async fn reports_signed_out_and_limited_accounts() {
        let signed_out = r#"
read -r l; printf '%s\n' '{"id":1,"result":{}}'
read -r l
read -r l; printf '%s\n' '{"id":2,"result":{"account":null,"requiresOpenaiAuth":true}}'
read -r l; exit 1
"#;
        let (tx, _rx) = mpsc::channel(8);
        let turn = test_turn(&tx);
        assert_eq!(run(fake(signed_out), &turn).await, Err(Fault::Unauthorized));
        assert_eq!(turn.label.get(), None);

        let limited = format!(
            r#"{HANDSHAKE}
read -r l; printf '%s\n' '{{"id":3,"result":{{"thread":{{"id":"{THREAD}"}}}}}}'
read -r l; printf '%s\n' '{{"id":4,"result":{{"turn":{{"id":"t1"}}}}}}'
printf '%s\n' '{{"method":"error","params":{{"threadId":"{THREAD}","turnId":"t1","willRetry":true,"error":{{"message":"m","codexErrorInfo":"serverOverloaded"}}}}}}'
printf '%s\n' '{{"method":"error","params":{{"threadId":"{THREAD}","turnId":"t1","willRetry":false,"error":{{"message":"m","codexErrorInfo":"usageLimitExceeded"}}}}}}'
printf '%s\n' '{{"method":"turn/completed","params":{{"threadId":"{THREAD}","turn":{{"id":"t1","status":"failed","error":null}}}}}}'
"#
        );
        assert_eq!(run(fake(&limited), &turn).await, Err(Fault::Limited));

        // A signed-out or limited account makes Codex retry forever; before
        // any output that ends the attempt.
        let retrying = format!(
            r#"{HANDSHAKE}
read -r l; printf '%s\n' '{{"id":3,"result":{{"thread":{{"id":"{THREAD}"}}}}}}'
read -r l; printf '%s\n' '{{"id":4,"result":{{"turn":{{"id":"t1"}}}}}}'
printf '%s\n' '{{"method":"error","params":{{"threadId":"{THREAD}","turnId":"t1","willRetry":true,"error":{{"message":"m","codexErrorInfo":{{"responseStreamDisconnected":{{"httpStatusCode":401}}}}}}}}}}'
read -r l; exit 1
"#
        );
        assert_eq!(run(fake(&retrying), &turn).await, Err(Fault::Unauthorized));

        let dies = format!("{HANDSHAKE}\nread -r l; exit 0\n");
        assert_eq!(run(fake(&dies), &turn).await, Err(Fault::Unavailable));
    }

    #[test]
    fn maps_auth_and_limit_failures() {
        let info = |info: Value| json!({"message": "m", "codexErrorInfo": info});
        assert_eq!(fault(&info(json!("unauthorized"))), Fault::Unauthorized);
        for limit in [
            "usageLimitExceeded",
            "rateLimitExceeded",
            "apiKeySpendLimitExceeded",
            "projectSpendLimitExceeded",
            "organizationSpendLimitExceeded",
            "gatewaySpendLimitExceeded",
        ] {
            assert_eq!(fault(&info(json!(limit))), Fault::Limited, "{limit}");
        }
        for other in [
            "serverOverloaded",
            "contextWindowExceeded",
            "sessionBudgetExceeded",
            "other",
        ] {
            assert_eq!(fault(&info(json!(other))), Fault::Unavailable, "{other}");
        }
        let status = |status: Value| {
            info(json!({"responseStreamConnectionFailed": {"httpStatusCode": status}}))
        };
        assert_eq!(fault(&status(json!(401))), Fault::Unauthorized);
        assert_eq!(fault(&status(json!(429))), Fault::Limited);
        assert_eq!(fault(&status(json!(500))), Fault::Unavailable);
        assert_eq!(fault(&status(Value::Null)), Fault::Unavailable);
        assert_eq!(fault(&json!({"message": "m"})), Fault::Unavailable);
    }

    #[tokio::test]
    async fn refuses_everything_but_croffle_calls_on_the_running_thread() {
        let (tx, rx) = mpsc::channel(8);
        let seen = gate(rx);
        let turn = test_turn(&tx);
        let request =
            |method: &str, params: Value| json!({"id": 7, "method": method, "params": params});
        let tool = |thread: &str, name: &str, arguments: Value| {
            request(
                "item/tool/call",
                json!({"threadId": thread, "turnId": "t1", "callId": "c1", "tool": name, "arguments": arguments}),
            )
        };
        let result = |reply: Option<Value>| reply.map(|reply| reply["result"].clone());

        let denied = answer(
            &tool(THREAD, TOOL, json!({"action": "/run rm -rf /"})),
            Some(THREAD),
            &turn,
        )
        .await;
        assert_eq!(
            result(denied),
            Some(
                json!({"contentItems": [{"type": "inputText", "text": "forbidden"}], "success": false})
            )
        );
        for invalid in [
            tool(THREAD, "shell", json!({"action": "/run ls"})),
            tool(THREAD, TOOL, json!({"action": 1})),
            tool(THREAD, TOOL, json!({"action": "/run ls", "x": 1})),
            tool("other", TOOL, json!({"action": "/run ls"})),
        ] {
            let reply = result(answer(&invalid, Some(THREAD), &turn).await);
            assert_eq!(
                reply
                    .as_ref()
                    .map(|reply| &reply["contentItems"][0]["text"]),
                Some(&json!("invalid"))
            );
        }
        let idle = answer(
            &tool(THREAD, TOOL, json!({"action": "/run ls"})),
            None,
            &turn,
        )
        .await;
        assert_eq!(
            result(idle).map(|reply| reply["success"].clone()),
            Some(json!(false))
        );

        let declines = [
            (
                "item/fileChange/requestApproval",
                json!({"decision": "decline"}),
            ),
            ("execCommandApproval", json!({"decision": "denied"})),
            ("applyPatchApproval", json!({"decision": "denied"})),
            (
                "mcpServer/elicitation/request",
                json!({"action": "decline"}),
            ),
        ];
        for (method, decline) in declines {
            assert_eq!(
                result(answer(&request(method, json!({})), Some(THREAD), &turn).await),
                Some(decline)
            );
        }
        for method in [
            "item/permissions/requestApproval",
            "item/tool/requestUserInput",
            "account/chatgptAuthTokens/refresh",
        ] {
            let reply = answer(&request(method, json!({})), Some(THREAD), &turn).await;
            assert_eq!(
                reply.map(|reply| reply["error"]["code"].clone()),
                Some(json!(UNSUPPORTED))
            );
        }
        let note = json!({"method": "item/started", "params": {}});
        assert_eq!(answer(&note, Some(THREAD), &turn).await, None);

        drop(turn);
        drop(tx);
        assert_eq!(seen.await.ok(), Some(vec!["tool:/run rm -rf /".to_owned()]));
    }
}
