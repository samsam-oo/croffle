//! Claude Code adapter: one `claude -p` stream-json process per turn.
//!
//! The engine speaks the CLI's stream-json control protocol directly, without
//! the Agent SDK. Each turn starts a process for the account's profile, sends
//! the `initialize` control request, then the user message, and reads JSON
//! lines until the turn's `result`. Later turns pass `--resume` with the
//! session id the CLI reported. Only top-level `text_delta` stream events
//! become chat text; whole assistant messages, thinking, tool input, and the
//! result prose are never forwarded, so nothing is duplicated.
//!
//! Built-in tools, filesystem settings, slash commands, and every MCP server
//! except one are switched off, so the CLI has no shell (and cannot run the
//! `croffle` helper command). It reaches nodes and the linked channel rooms
//! only through the `croffle` tool of an SDK-type MCP server that this module
//! answers over the same pipes (`mcp_message` control requests); each call
//! goes to [`Turn::tool`](super::Turn::tool), which routes it through the
//! risk gate and approvals. Any other permission prompt is refused. Every
//! chat turn appends the engine's memory skill to the system prompt (see
//! [`skill`]). A review ([`Ai::review`](super::Ai::review)) passes neither
//! the server, the skill, nor `--resume`, and `--no-session-persistence`
//! keeps it out of the profile's sessions. A group turn is a chat turn
//! like any other, with the group guidance after the skill, but it is
//! never resumed or persisted either. Error
//! prose, tool payloads, and raw frames are never logged or returned;
//! failures become a coarse [`Fault`].
//!
//! A chat turn may be steered ([`super::steer`]) once its first prompt
//! runs (the first `system`/`init` line): the input goes to the CLI as one
//! more `user` message with a fresh `uuid`, `priority` `now`, and
//! `origin` `{"kind": "human"}`. The CLI then reads it in the running
//! turn: a croffle call still waiting moves to the background (its answer
//! still goes back and reaches the model as a task notification), and a
//! streaming reply is cut short, its aborted `result` followed by a turn
//! for the message. The input counts as taken once the CLI reports the
//! message `started` (`command_lifecycle`), replays it
//! (`--replay-user-messages`), or answers it (`user_message_uuids`), and
//! as refused if it is `cancelled` first. A `result` ends the turn only
//! when no input is in flight and every backgrounded call has reached the
//! model; tool calls are answered while the output is still read, so
//! steering and the rest of the reply never wait for an approval.
//!
//! A call's answer is one MCP `text` block and, for a screen or browser
//! action that captured one, an `image` block (base64 `data` and
//! `mimeType`) after it, moved into the reply rather than copied. The CLI
//! echoes tool results in its `user` messages; with an image that line is longer than
//! [`MAX_LINE`](super::MAX_LINE) and is skipped unread
//! ([`Turn::line`](super::Turn::line)).

use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use serde_json::{Value, json};
use tokio::io::BufReader;
use tokio::process::Command;

use super::{Turn, object, steer};
use crate::Fault;

/// Name of the SDK-type MCP server and of its only tool.
const SERVER: &str = "croffle";
const INIT: &str = "croffle-init";
/// How long a finished turn's process may take to exit after its stdin
/// closes, so the CLI can finish writing the session before it is killed.
const EXIT_GRACE: Duration = Duration::from_secs(5);

/// Flags of every turn, in order. `--tools=` disables every built-in tool,
/// `--setting-sources=` ignores settings files (and their hooks), and
/// `dontAsk` refuses any tool that is not pre-allowed instead of prompting.
pub(super) const ARGS: [&str; 13] = [
    "-p",
    "--verbose",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--include-partial-messages",
    "--setting-sources=",
    "--disable-slash-commands",
    "--permission-mode=dontAsk",
    "--tools=",
    "--allowedTools=mcp__croffle__croffle",
    "--strict-mcp-config",
];
const MCP_CONFIG: &str =
    r#"--mcp-config={"mcpServers":{"croffle":{"type":"sdk","name":"croffle"}}}"#;
/// Echoes each user message as the CLI takes it, including the task
/// notification that hands a backgrounded call's answer to the model.
const REPLAY: &str = "--replay-user-messages";
/// Turns Fast mode on for this one process.
const FAST: &str = r#"--settings={"fastMode":true}"#;
/// The memory skill as system-level guidance of every chat turn, new or
/// resumed, with the group guidance on a group turn; a review gets none.
/// The CLI's default system prompt snapshot would replay the prompt a
/// session first recorded on every resume, so it is switched off: a
/// resumed session gets the skill of this engine build, not of the one
/// that started it.
fn skill(turn: &Turn<'_>) -> [&'static str; 3] {
    [
        "--append-system-prompt",
        super::context::memory_skill(turn),
        "--system-prompt-snapshot=off",
    ]
}

/// Runs one turn and returns the CLI's session id for the next `--resume`.
/// A review runs without the `croffle` server and without storing its
/// session, so its id may be empty.
pub(super) async fn run(mut command: Command, turn: &Turn<'_>) -> Result<String, Fault> {
    configure(&mut command, turn);
    // Dropping the process (on return, failure, or cancellation) kills its
    // whole process group.
    let mut process = super::spawn(command)?;
    let mut stdin = process.stdin().take().ok_or(Fault::Unavailable)?;
    let mut reader = BufReader::new(process.stdout().take().ok_or(Fault::Unavailable)?);
    turn.send(
        &mut stdin,
        &json!({
            "type": "control_request",
            "request_id": INIT,
            "request": {"subtype": "initialize", "hooks": null},
        }),
    )
    .await?;
    let mut session = None;
    let mut started = false;
    // Whether the first prompt runs; steering before it could overtake it.
    let mut open = false;
    // Steering written to the CLI and its `uuid`, until taken or refused.
    let mut offered: Option<(steer::Input, String)> = None;
    // Whether steering was written since the last `result`: an aborted
    // turn then only makes way for it.
    let mut steered = false;
    // Run ids of backgrounded croffle calls the model has not been told
    // the answer of.
    let mut background: Vec<String> = Vec::new();
    // Control requests being answered, tool calls included.
    let mut answering = FuturesUnordered::new();
    loop {
        // The same read runs across replies and steering: it is not
        // cancel safe, and its idle limit must not restart.
        let message = {
            let line = turn.line(&mut reader);
            tokio::pin!(line);
            loop {
                tokio::select! {
                    biased;
                    Some(reply) = answering.next(), if !answering.is_empty() => {
                        turn.send(&mut stdin, &reply).await?;
                    }
                    message = &mut line => break message?,
                    mut input = turn.steering(), if open && offered.is_none() => {
                        let Some(id) = new_uuid() else {
                            input.reject();
                            continue;
                        };
                        let text = std::mem::take(&mut input.text);
                        turn.dispatched(&mut input);
                        turn.send(&mut stdin, &steering(text, &id)).await?;
                        offered = Some((input, id));
                        steered = true;
                    }
                }
            }
        };
        if let Some(taken) = offered.as_ref().and_then(|(_, id)| pickup(&message, id))
            && let Some((input, _)) = offered.take()
        {
            if taken {
                turn.steered(input).await?;
            } else {
                // Nothing makes way for refused steering.
                steered = false;
                input.reject();
            }
        }
        match message["type"].as_str() {
            Some("control_response") if message["response"]["request_id"] == INIT => {
                if message["response"]["subtype"] != "success" {
                    return Err(Fault::Unavailable);
                }
                started = true;
                turn.send(
                    &mut stdin,
                    &json!({
                        "type": "user",
                        "message": {"role": "user", "content": turn.prompt},
                        "parent_tool_use_id": null,
                        "session_id": "",
                    }),
                )
                .await?;
            }
            Some("control_request") => answering.push(answer(message, turn)),
            Some("system") if message["subtype"] == "init" => {
                session = uuid(&message["session_id"]).or(session);
                open = started;
            }
            Some("system")
                if message["subtype"] == "task_started" && message["task_type"] == "mcp_task" =>
            {
                if let Some(run) = message["run_id"].as_str() {
                    background.push(run.to_owned());
                }
            }
            Some("user") => notified(&mut background, &message["origin"]),
            Some("stream_event") if message["parent_tool_use_id"].is_null() => {
                let event = &message["event"];
                if event["type"] == "content_block_delta"
                    && event["delta"]["type"] == "text_delta"
                    && let Some(text) = event["delta"]["text"].as_str()
                {
                    turn.text(text).await?;
                }
            }
            Some("assistant") => {
                if let Some(error) = message["error"].as_str() {
                    return Err(assistant_fault(error));
                }
            }
            Some("result") => {
                notified(&mut background, &message["origin"]);
                // Steering cut the turn short; a turn for it follows.
                let interrupted = std::mem::take(&mut steered)
                    && matches!(
                        message["terminal_reason"].as_str(),
                        Some("aborted_streaming" | "aborted_tools")
                    );
                if interrupted {
                    continue;
                }
                if message["subtype"] != "success" || message["is_error"] != false {
                    // A `--resume` id the CLI no longer has fails before the
                    // handshake completes, with nothing run yet.
                    if turn.resume.is_some() && !started {
                        return Err(Fault::Conflict);
                    }
                    return Err(result_fault(&message));
                }
                session = uuid(&message["session_id"]).or(session);
                // Steering still on its way, or an answer still owed to
                // the model, starts another turn of this reply.
                if offered.is_none() && background.is_empty() {
                    break;
                }
            }
            _ => {}
        }
    }
    // Closing stdin ends the CLI's input; give it a moment to finish writing
    // the session before the drop kills what is left.
    drop(stdin);
    let _exited = tokio::time::timeout(EXIT_GRACE, process.wait()).await;
    if turn.unsaved() {
        return Ok(session.unwrap_or_default());
    }
    session.ok_or(Fault::Unavailable)
}

/// Answers one control request from the CLI, owning it while it waits.
async fn answer(message: Value, turn: &Turn<'_>) -> Value {
    control(&message, turn).await
}

/// One steering input as a user message the CLI reads in the running
/// turn, without stopping a croffle call that is still waiting.
fn steering(text: String, id: &str) -> Value {
    object([
        ("type", "user".into()),
        (
            "message",
            object([("role", "user".into()), ("content", text.into())]),
        ),
        ("parent_tool_use_id", Value::Null),
        ("session_id", "".into()),
        ("uuid", id.into()),
        ("priority", "now".into()),
        ("origin", json!({"kind": "human"})),
    ])
}

/// Whether `message` reports the steering message `id` as taken into the
/// turn (`true`) or dropped before that (`false`).
fn pickup(message: &Value, id: &str) -> Option<bool> {
    match message["type"].as_str() {
        Some("command_lifecycle") if message["command_uuid"] == id => {
            match message["state"].as_str() {
                Some("started") => Some(true),
                Some("cancelled") => Some(false),
                _ => None,
            }
        }
        Some("user") if message["uuid"] == id => Some(true),
        _ => {
            let answered = message["user_message_uuid"] == id
                || message["user_message_uuids"]
                    .as_array()
                    .is_some_and(|ids| ids.iter().any(|answered| answered == id));
            answered.then_some(true)
        }
    }
}

/// Forgets the backgrounded call whose task notification `origin` names:
/// the model has its answer.
fn notified(background: &mut Vec<String>, origin: &Value) {
    if origin["kind"] == "task-notification"
        && let Some(run) = origin["runId"].as_str()
    {
        background.retain(|pending| pending != run);
    }
}

/// A random version 4 UUID in the CLI's canonical form.
fn new_uuid() -> Option<String> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let mut text = String::with_capacity(36);
    for (index, byte) in bytes.into_iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            text.push('-');
        }
        text.push(char::from(HEX[usize::from(byte >> 4)]));
        text.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    Some(text)
}

/// Answers one control request from the CLI.
async fn control(message: &Value, turn: &Turn<'_>) -> Value {
    let id = &message["request_id"];
    let request = &message["request"];
    let response = match request["subtype"].as_str() {
        Some("mcp_message") => {
            let reply = if request["server_name"] == SERVER && !turn.isolated {
                mcp(&request["message"], turn).await
            } else {
                rpc_error(&request["message"]["id"], -32601, "Server not found")
            };
            object([("mcp_response", reply)])
        }
        // Only reached if a tool outside the allow list asks anyway.
        Some("can_use_tool") => json!({"behavior": "deny", "message": "Not allowed"}),
        _ => {
            return json!({
                "type": "control_response",
                "response": {"subtype": "error", "request_id": id, "error": "Unsupported"},
            });
        }
    };
    object([
        ("type", "control_response".into()),
        (
            "response",
            object([
                ("subtype", "success".into()),
                ("request_id", id.clone()),
                ("response", response),
            ]),
        ),
    ])
}

/// Answers one JSON-RPC message for the `croffle` MCP server.
async fn mcp(message: &Value, turn: &Turn<'_>) -> Value {
    let id = &message["id"];
    let result = match message["method"].as_str() {
        Some("initialize") => json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {"tools": {}},
            "serverInfo": {"name": SERVER, "version": "1.0.0"},
        }),
        Some("tools/list") => json!({"tools": [{
            "name": SERVER,
            "description": super::tool_description(),
            "inputSchema": {
                "type": "object",
                "properties": {"action": {"type": "string"}},
                "required": ["action"],
                "additionalProperties": false,
            },
        }]}),
        Some("tools/call") => call(&message["params"], turn).await,
        Some("ping") => json!({}),
        // Notifications and responses carry no id and get a bare
        // acknowledgement, as the control request still expects one.
        _ if id.is_null() => return json!({"jsonrpc": "2.0", "result": {}}),
        _ => return rpc_error(id, -32601, "Method not found"),
    };
    object([
        ("jsonrpc", "2.0".into()),
        ("id", id.clone()),
        ("result", result),
    ])
}

/// Runs one `croffle` tool call through the turn. A refused or failed action
/// is reported to the model as a tool error with the fault code only. An
/// answer's image follows its text as an MCP `image` block.
async fn call(params: &Value, turn: &Turn<'_>) -> Value {
    let action = match (params["name"].as_str(), params["arguments"].as_object()) {
        (Some(SERVER), Some(arguments)) if arguments.len() == 1 => arguments["action"].as_str(),
        _ => None,
    };
    let outcome = match action {
        Some(action) => turn.tool(action).await,
        None => Err(Fault::Invalid),
    };
    let output = match outcome {
        Ok(output) => output,
        Err(fault) => {
            return json!({"content": [{"type": "text", "text": fault.code()}], "isError": true});
        }
    };
    let mut content = vec![object([
        ("type", "text".into()),
        ("text", output.text.into()),
    ])];
    if let Some(image) = output.image {
        content.push(object([
            ("type", "image".into()),
            ("data", image.data.into()),
            ("mimeType", image.mime.into()),
        ]));
    }
    object([("content", content.into())])
}

fn rpc_error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// Maps the `error` field of an assistant message.
fn assistant_fault(error: &str) -> Fault {
    match error {
        "authentication_failed" => Fault::Unauthorized,
        "rate_limit" | "billing_error" => Fault::Limited,
        _ => Fault::Unavailable,
    }
}

/// Maps a failed `result` by its HTTP status, if the CLI reported one.
fn result_fault(message: &Value) -> Fault {
    match message["api_error_status"].as_u64() {
        Some(401 | 403) => Fault::Unauthorized,
        Some(402 | 429) => Fault::Limited,
        _ => Fault::Unavailable,
    }
}

/// Accepts only a canonical lowercase hyphenated UUID, as the CLI writes it.
fn uuid(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let canonical = text.len() == 36
        && text.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => matches!(byte, b'0'..=b'9' | b'a'..=b'f'),
        });
    canonical.then(|| text.to_owned())
}

/// Adds the flags of `turn`: the fixed ones (for a chat turn with the
/// `croffle` server and the memory skill), then its model, effort, Fast
/// mode, and session, each only when set. Fast mode comes as flag settings,
/// which `--setting-sources=` leaves in place.
fn configure(command: &mut Command, turn: &Turn<'_>) {
    if turn.isolated {
        command
            .args(
                ARGS.iter()
                    .filter(|arg| !arg.starts_with("--allowedTools=")),
            )
            .arg("--no-session-persistence");
    } else {
        command
            .args(ARGS)
            .arg(MCP_CONFIG)
            .arg(REPLAY)
            .args(skill(turn));
        if turn.unsaved() {
            command.arg("--no-session-persistence");
        }
    }
    if !turn.model.is_empty() {
        command.arg(format!("--model={}", turn.model));
    }
    if let Some(effort) = turn.effort {
        command.arg(format!("--effort={effort}"));
    }
    if turn.fast {
        command.arg(FAST);
    }
    if let Some(session) = turn.resume {
        command.arg(format!("--resume={session}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::Piece;
    use tokio::sync::mpsc;

    const SESSION: &str = "0b6f2c1e-3d4a-4f5b-8c6d-7e8f9a0b1c2d";

    #[test]
    fn accepts_only_canonical_session_ids() {
        assert_eq!(uuid(&json!(SESSION)).as_deref(), Some(SESSION));
        for bad in [
            json!("0b6f2c1e3d4a4f5b8c6d7e8f9a0b1c2d"),
            json!("--resume=0b6f2c1e-3d4a-4f5b-8c6d-7e8f9"),
            json!("0b6f2c1e-3d4a-4f5b-8c6d-7e8f9a0b1c2g"),
            json!("0B6F2C1E-3D4A-4F5B-8C6D-7E8F9A0B1C2D"),
            json!(42),
            Value::Null,
        ] {
            assert_eq!(uuid(&bad), None, "{bad}");
        }
    }

    #[test]
    fn maps_auth_and_limit_failures() {
        assert_eq!(
            assistant_fault("authentication_failed"),
            Fault::Unauthorized
        );
        assert_eq!(assistant_fault("rate_limit"), Fault::Limited);
        assert_eq!(assistant_fault("billing_error"), Fault::Limited);
        assert_eq!(assistant_fault("server_error"), Fault::Unavailable);
        assert_eq!(
            result_fault(&json!({"api_error_status": 401})),
            Fault::Unauthorized
        );
        assert_eq!(
            result_fault(&json!({"api_error_status": 429})),
            Fault::Limited
        );
        assert_eq!(
            result_fault(&json!({"api_error_status": 500})),
            Fault::Unavailable
        );
        assert_eq!(
            result_fault(&json!({"subtype": "error_max_turns"})),
            Fault::Unavailable
        );
    }

    fn flags(turn: &Turn<'_>) -> Vec<String> {
        let mut command = Command::new("claude");
        configure(&mut command, turn);
        command
            .as_std()
            .get_args()
            .skip(ARGS.len() + 2 + skill(turn).len())
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn passes_model_effort_and_fast_mode_only_when_set() {
        let (tx, _rx) = mpsc::channel(1);
        let mut turn = Turn::new("hi", "", None, &tx, crate::ai::IDLE);
        assert_eq!(flags(&turn), Vec::<String>::new());

        let mut turn_with = Turn::new("hi", "claude-opus-5-5", Some(SESSION), &tx, crate::ai::IDLE);
        turn_with.effort = Some("max");
        turn_with.fast = true;
        assert_eq!(
            flags(&turn_with),
            [
                "--model=claude-opus-5-5",
                "--effort=max",
                r#"--settings={"fastMode":true}"#,
                &*format!("--resume={SESSION}"),
            ]
        );

        // A review keeps its own fixed flags and still gets its effort.
        turn.isolated = true;
        turn.effort = Some("low");
        let mut command = Command::new("claude");
        configure(&mut command, &turn);
        let args: Vec<_> = command.as_std().get_args().collect();
        assert_eq!(
            args.last().map(|arg| arg.to_str()),
            Some(Some("--effort=low"))
        );
        assert!(args.iter().any(|arg| *arg == "--no-session-persistence"));
        assert!(
            !args
                .iter()
                .any(|arg| arg.to_string_lossy().starts_with("--settings"))
        );
    }

    /// Every chat turn, new or resumed, carries this build's skill with the
    /// snapshot off, whatever the turn's prompt or session: a session from
    /// an older build (or with empty documents) gets the current guidance.
    /// A review gets none.
    #[test]
    fn passes_the_memory_skill_to_every_chat_turn_only() {
        use crate::ai::context::MEMORY_SKILL;

        let (tx, _rx) = mpsc::channel(1);
        let args = |turn: &Turn<'_>| -> Vec<String> {
            let mut command = Command::new("claude");
            configure(&mut command, turn);
            command
                .as_std()
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect()
        };
        let skill = |args: &[String], text: &str| {
            let expected = [
                "--append-system-prompt",
                text,
                "--system-prompt-snapshot=off",
            ];
            args.windows(expected.len())
                .filter(|window| *window == expected)
                .count()
        };
        // The prompt (which may carry SOUL and MEMORY) goes over stdin,
        // never into the arguments.
        let fresh = Turn::new("SOUL-7f3a9c MEMORY-1e2d4b", "", None, &tx, crate::ai::IDLE);
        let resumed = Turn::new("next-5b8e0f", "", Some(SESSION), &tx, crate::ai::IDLE);
        let mut grouped = Turn::new("room-8d1f3b", "", None, &tx, crate::ai::IDLE);
        grouped.group = true;
        let mut detached = Turn::new("brief-2f6c9a", "", None, &tx, crate::ai::IDLE);
        detached.detached = true;
        for turn in [&fresh, &resumed, &grouped, &detached] {
            let args = args(turn);
            let text = crate::ai::context::memory_skill(turn);
            assert!(text.starts_with(MEMORY_SKILL.trim_end()));
            assert_eq!(text.contains(crate::ai::group::GUIDE), turn.group);
            assert_eq!(skill(&args, text), 1);
            assert!(args.iter().any(|arg| arg == MCP_CONFIG));
            assert!(args.iter().any(|arg| arg == REPLAY));
            let unsaved = args.iter().any(|arg| arg == "--no-session-persistence");
            assert_eq!(unsaved, turn.group || turn.detached);
            let prompts = args.iter().filter(|arg| arg.contains("system-prompt"));
            assert_eq!(prompts.count(), 2);
            assert!(!args.iter().any(|arg| arg.contains(turn.prompt)));
        }
        assert!(!MEMORY_SKILL.trim().is_empty());

        let mut review = Turn::new("hi", "", None, &tx, crate::ai::IDLE);
        review.isolated = true;
        let reviewed = args(&review);
        assert!(!reviewed.iter().any(|arg| arg.contains("system-prompt")));
        assert!(!reviewed.iter().any(|arg| arg == MEMORY_SKILL));
        assert!(!reviewed.iter().any(|arg| arg == REPLAY));
    }

    #[tokio::test]
    async fn serves_only_the_croffle_mcp_server() {
        let (tx, _rx) = mpsc::channel(1);
        let turn = Turn::new("hi", "", None, &tx, crate::ai::IDLE);
        let list = control(
            &json!({"type": "control_request", "request_id": "r1", "request": {
                "subtype": "mcp_message", "server_name": "croffle",
                "message": {"jsonrpc": "2.0", "id": 1, "method": "tools/list"},
            }}),
            &turn,
        )
        .await;
        assert_eq!(list["response"]["subtype"], "success");
        assert_eq!(list["response"]["request_id"], "r1");
        let tools = &list["response"]["response"]["mcp_response"]["result"]["tools"];
        assert_eq!(tools.as_array().map(Vec::len), Some(1));
        assert_eq!(tools[0]["name"], "croffle");

        let other = control(
            &json!({"type": "control_request", "request_id": "r2", "request": {
                "subtype": "mcp_message", "server_name": "files",
                "message": {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
            }}),
            &turn,
        )
        .await;
        assert_eq!(
            other["response"]["response"]["mcp_response"]["error"]["code"],
            -32601
        );

        let ask = control(
            &json!({"type": "control_request", "request_id": "r3", "request": {
                "subtype": "can_use_tool", "tool_name": "Bash", "input": {},
            }}),
            &turn,
        )
        .await;
        assert_eq!(ask["response"]["response"]["behavior"], "deny");

        let unknown = control(
            &json!({"type": "control_request", "request_id": "r4", "request": {"subtype": "hook_callback"}}),
            &turn,
        )
        .await;
        assert_eq!(unknown["response"]["subtype"], "error");
    }

    #[tokio::test]
    async fn routes_tool_calls_through_the_turn() {
        let (tx, mut rx) = mpsc::channel(1);
        let gate = tokio::spawn(async move {
            let mut actions = Vec::new();
            while let Some(piece) = rx.recv().await {
                if let Piece::Tool { action, reply } = piece {
                    let outcome = if action == "/run ls" {
                        Ok("listing".to_owned().into())
                    } else {
                        Err(Fault::Forbidden)
                    };
                    actions.push(action);
                    let _sent = reply.send(outcome);
                }
            }
            actions
        });
        let turn = Turn::new("hi", "", None, &tx, crate::ai::IDLE);
        let call = |id: i64, arguments: Value| {
            json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": {"name": "croffle", "arguments": arguments}})
        };
        let ok = mcp(&call(1, json!({"action": "/run ls"})), &turn).await;
        assert_eq!(ok["id"], 1);
        assert_eq!(ok["result"]["content"][0]["text"], "listing");
        assert!(ok["result"]["isError"].is_null());

        let denied = mcp(&call(2, json!({"action": "/run rm -rf /"})), &turn).await;
        assert_eq!(denied["result"]["isError"], true);
        assert_eq!(denied["result"]["content"][0]["text"], "forbidden");

        for arguments in [
            json!({}),
            json!({"action": 1}),
            json!({"action": "/run ls", "x": 1}),
        ] {
            let invalid = mcp(&call(3, arguments), &turn).await;
            assert_eq!(invalid["result"]["content"][0]["text"], "invalid");
        }
        drop(turn);
        drop(tx);
        let actions = gate.await.ok();
        assert_eq!(
            actions,
            Some(vec!["/run ls".to_owned(), "/run rm -rf /".to_owned()])
        );
    }

    /// A screen observation's image reaches the CLI as an MCP `image` block
    /// after its text, and the CLI's `user` echo of that result, the image
    /// twice and longer than [`MAX_LINE`](crate::ai::MAX_LINE), still reads.
    #[tokio::test]
    async fn delivers_an_observation_image_and_reads_its_echo() {
        use std::process::Stdio;

        use crate::nodes::{Image, ToolOutput};

        let dir = tempfile::tempdir().expect("temporary directory");
        let record = dir.path().join("reply");
        let script = format!(
            r#"
fill() {{ head -c {echo} /dev/zero | tr '\0' A; }}
read -r l; case $l in *'"subtype":"initialize"'*) ;; *) exit 1 ;; esac
printf '%s\n' '{{"type":"control_response","response":{{"subtype":"success","request_id":"{INIT}","response":{{}}}}}}'
read -r l; case $l in *'"type":"user"'*) ;; *) exit 1 ;; esac
printf '%s\n' '{{"type":"system","subtype":"init","session_id":"{SESSION}"}}'
printf '%s\n' '{{"type":"control_request","request_id":"m1","request":{{"subtype":"mcp_message","server_name":"croffle","message":{{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{{"name":"croffle","arguments":{{"action":"/computer {{\"type\":\"screenshot\"}}"}}}}}}}}}}'
read -r l; printf '%s\n' "$l" > '{record}'
printf '%s' '{{"type":"user","message":{{"role":"user","content":[{{"tool_use_id":"toolu_01","type":"tool_result","content":[{{"type":"text","text":"desktop"}},{{"type":"image","source":{{"type":"base64","media_type":"image/jpeg","data":"'
fill
printf '%s' '"}}}}]}}]}},"parent_tool_use_id":null,"session_id":"{SESSION}","tool_use_result":[{{"type":"text","text":"desktop"}},{{"type":"image","data":"'
fill
printf '%s\n' '","mimeType":"image/jpeg"}}]}}'
printf '%s\n' '{{"type":"stream_event","parent_tool_use_id":null,"event":{{"type":"content_block_delta","index":0,"delta":{{"type":"text_delta","text":"Seen"}}}}}}'
printf '%s\n' '{{"type":"result","subtype":"success","is_error":false,"session_id":"{SESSION}"}}'
"#,
            record = record.display(),
            echo = 2 * crate::ai::MAX_LINE,
        );
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let (tx, mut rx) = mpsc::channel(8);
        let gate = tokio::spawn(async move {
            let mut seen = Vec::new();
            while let Some(piece) = rx.recv().await {
                match piece {
                    Piece::Tool { action, reply } => {
                        seen.push(action);
                        let _sent = reply.send(Ok(ToolOutput {
                            text: "desktop".to_owned(),
                            image: Some(Image {
                                mime: "image/jpeg",
                                data: "/9j/2Q==".to_owned(),
                            }),
                            observation: true,
                        }));
                    }
                    Piece::Text(text) => seen.push(text),
                    Piece::Fallback(next) => seen.push(next),
                    Piece::Steered(steered) => {
                        seen.push(format!("^{}", steered.user()));
                        steered.accept();
                    }
                }
            }
            seen
        });
        let turn = Turn::new("hi", "", None, &tx, crate::ai::IDLE);
        let session = run(command, &turn).await;
        drop(turn);
        drop(tx);
        assert_eq!(session, Ok(SESSION.to_owned()));
        assert_eq!(
            gate.await.ok(),
            Some(vec![
                r#"/computer {"type":"screenshot"}"#.to_owned(),
                "Seen".to_owned()
            ])
        );
        let reply: Value =
            serde_json::from_str(&std::fs::read_to_string(&record).expect("reply")).expect("json");
        assert_eq!(
            reply,
            json!({"type": "control_response", "response": {
                "subtype": "success",
                "request_id": "m1",
                "response": {"mcp_response": {"jsonrpc": "2.0", "id": 5, "result": {"content": [
                    {"type": "text", "text": "desktop"},
                    {"type": "image", "data": "/9j/2Q==", "mimeType": "image/jpeg"},
                ]}}},
            }})
        );
    }

    /// The CLI side of a steered turn up to its first prompt, then `d`
    /// for one reply text delta and `steer` to read the steering message
    /// into `$l` and its uuid into `$id`, recording the line at `@RECORD@`.
    const PRELUDE: &str = r#"
d() { printf '{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"%s"}}}\n' "$1"; }
state() { printf '{"type":"command_lifecycle","command_uuid":"%s","state":"%s"}\n' "$id" "$1"; }
done_() { printf '{"type":"result","subtype":"success","is_error":false,"terminal_reason":"completed","session_id":"@SESSION@"}\n'; }
steer() {
  read -r l
  case $l in *'"priority":"now"'*) ;; *) exit 1 ;; esac
  case $l in *'"origin":{"kind":"human"}'*) ;; *) exit 1 ;; esac
  printf '%s\n' "$l" > '@RECORD@'
  id=$(printf '%s' "$l" | sed 's/.*"uuid":"\([0-9a-f-]*\)".*/\1/')
}
read -r l; case $l in *'"subtype":"initialize"'*) ;; *) exit 1 ;; esac
printf '%s\n' '{"type":"control_response","response":{"subtype":"success","request_id":"croffle-init","response":{}}}'
read -r l; case $l in *'"type":"user"'*) ;; *) exit 1 ;; esac
printf '%s\n' '{"type":"system","subtype":"init","session_id":"@SESSION@"}'
"#;

    /// What a steered turn left: its outcome, its pieces (`^<cursor>` for
    /// steering taken in), the steering's answer, and the steering line.
    struct Steered {
        session: Result<String, Fault>,
        seen: Vec<String>,
        outcome: Option<Result<bool, Fault>>,
        line: Option<Value>,
    }

    /// Runs `script` after [`PRELUDE`] as the CLI of a turn that is
    /// offered one steering input at its first piece. A tool call is
    /// answered only once the steering is taken in.
    async fn steer_with(script: &str) -> Steered {
        use std::process::Stdio;

        let dir = tempfile::tempdir().expect("temporary directory");
        let record = dir.path().join("steering");
        let script = format!("{PRELUDE}{script}")
            .replace("@SESSION@", SESSION)
            .replace("@RECORD@", &record.display().to_string());
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let (tx, mut rx) = mpsc::channel(8);
        let (sender, inbox) = steer::channel();
        let (input, outcome) = steer::Input::new(7, "use pwd instead");
        let gate = tokio::spawn(async move {
            let mut input = Some(input);
            let mut held = None;
            let mut seen = Vec::new();
            while let Some(piece) = rx.recv().await {
                match piece {
                    Piece::Text(text) => seen.push(text),
                    Piece::Tool { action, reply } => {
                        seen.push(action);
                        held = Some(reply);
                    }
                    Piece::Steered(steered) => {
                        seen.push(format!("^{}", steered.user()));
                        steered.accept();
                        if let Some(reply) = held.take() {
                            let _sent = reply.send(Ok("listing".to_owned().into()));
                        }
                    }
                    Piece::Fallback(next) => seen.push(next),
                }
                if let Some(input) = input.take() {
                    let _offered = sender.send(input).await;
                }
            }
            seen
        });
        let mut turn = Turn::new("hi", "", None, &tx, crate::ai::IDLE);
        turn.inbox = Some(&inbox);
        let session = run(command, &turn).await;
        drop(turn);
        drop(tx);
        let seen = gate.await.expect("gate");
        let line = std::fs::read_to_string(&record)
            .ok()
            .map(|line| serde_json::from_str(&line).expect("json"));
        Steered {
            session,
            seen,
            outcome: outcome.await.ok(),
            line,
        }
    }

    /// Steering cuts a streaming reply short: the CLI's aborted result
    /// only makes way for the turn of the steering, which goes on in the
    /// same reply after the steering's cursor.
    #[tokio::test]
    async fn steers_a_streaming_reply_into_the_same_turn() {
        let steered = steer_with(
            r#"
d 'held '
steer
printf '{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_streaming","queued_turn_count":1,"session_id":"@SESSION@"}\n'
state queued
state started
d 'steered'
done_
"#,
        )
        .await;
        assert_eq!(steered.session, Ok(SESSION.to_owned()));
        assert_eq!(steered.seen, ["held ", "^7", "steered"]);
        assert_eq!(steered.outcome, Some(Ok(true)));
        let mut line = steered.line.expect("steering line");
        let id = line["uuid"].take();
        let id = uuid(&id).expect("canonical uuid");
        assert_eq!(&id[14..15], "4");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
        assert_eq!(
            line,
            json!({
                "type": "user",
                "message": {"role": "user", "content": "use pwd instead"},
                "parent_tool_use_id": null,
                "session_id": "",
                "uuid": null,
                "priority": "now",
                "origin": {"kind": "human"},
            })
        );
    }

    /// Steering reaches the CLI while a croffle call still waits for its
    /// answer. The CLI moves the call to the background; the turn stays
    /// open past its result until the answer reached the model.
    #[tokio::test]
    async fn steers_while_a_tool_call_waits() {
        let steered = steer_with(
            r#"
printf '%s\n' '{"type":"control_request","request_id":"m1","request":{"subtype":"mcp_message","server_name":"croffle","message":{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"croffle","arguments":{"action":"/run ls"}}}}}'
steer
printf '%s\n' '{"type":"system","subtype":"task_started","task_id":"k1","run_id":"run-1","tool_use_id":"toolu_01","task_type":"mcp_task"}'
state started
d 'redirected'
done_
read -r l
case $l in *'"request_id":"m1"'*'"text":"listing"'*) ;; *) exit 1 ;; esac
printf '{"type":"user","message":{"role":"user","content":"notified"},"parent_tool_use_id":null,"isReplay":true,"origin":{"kind":"task-notification","runId":"run-1"}}\n'
d ' done'
done_
"#,
        )
        .await;
        assert_eq!(steered.session, Ok(SESSION.to_owned()));
        assert_eq!(steered.seen, ["/run ls", "^7", "redirected", " done"]);
        assert_eq!(steered.outcome, Some(Ok(true)));
    }

    /// Steering written as the turn ends gets a turn of its own in the
    /// same reply; refused steering is the chat's again; steering the CLI
    /// never answered for is uncertain, and the turn fails.
    #[tokio::test]
    async fn settles_every_steering_input() {
        let raced = steer_with(
            r#"
d 'one'
steer
done_
state started
d 'two'
done_
"#,
        )
        .await;
        assert_eq!(raced.session, Ok(SESSION.to_owned()));
        assert_eq!(raced.seen, ["one", "^7", "two"]);
        assert_eq!(raced.outcome, Some(Ok(true)));

        let refused = steer_with(
            r#"
d 'one'
steer
state cancelled
d 'two'
done_
"#,
        )
        .await;
        assert_eq!(refused.session, Ok(SESSION.to_owned()));
        assert_eq!(refused.seen, ["one", "two"]);
        assert_eq!(refused.outcome, Some(Ok(false)));

        let lost = steer_with(
            r#"
d 'one'
steer
done_
"#,
        )
        .await;
        assert_eq!(lost.session, Err(Fault::Unavailable));
        assert_eq!(lost.seen, ["one"]);
        assert_eq!(lost.outcome, Some(Err(Fault::Unavailable)));
    }
}
