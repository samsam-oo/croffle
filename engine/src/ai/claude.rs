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
//! risk gate and approvals. Any other permission prompt is refused. Error
//! prose, tool payloads, and raw frames are never logged or returned;
//! failures become a coarse [`Fault`].

use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::BufReader;
use tokio::process::Command;

use super::Turn;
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
const ARGS: [&str; 13] = [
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

/// Runs one turn and returns the CLI's session id for the next `--resume`.
pub(super) async fn run(mut command: Command, turn: &Turn<'_>) -> Result<String, Fault> {
    command.args(ARGS).arg(MCP_CONFIG);
    if !turn.model.is_empty() {
        command.arg(format!("--model={}", turn.model));
    }
    if let Some(session) = turn.resume {
        command.arg(format!("--resume={session}"));
    }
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
    loop {
        let message = turn.line(&mut reader).await?;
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
            Some("control_request") => {
                let reply = control(&message, turn).await;
                turn.send(&mut stdin, &reply).await?;
            }
            Some("system") if message["subtype"] == "init" => {
                session = uuid(&message["session_id"]).or(session);
            }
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
                if message["subtype"] != "success" || message["is_error"] != false {
                    // A `--resume` id the CLI no longer has fails before the
                    // handshake completes, with nothing run yet.
                    if turn.resume.is_some() && !started {
                        return Err(Fault::Conflict);
                    }
                    return Err(result_fault(&message));
                }
                session = uuid(&message["session_id"]).or(session);
                break;
            }
            _ => {}
        }
    }
    // Closing stdin ends the CLI's input; give it a moment to finish writing
    // the session before the drop kills what is left.
    drop(stdin);
    let _exited = tokio::time::timeout(EXIT_GRACE, process.wait()).await;
    session.ok_or(Fault::Unavailable)
}

/// Answers one control request from the CLI.
async fn control(message: &Value, turn: &Turn<'_>) -> Value {
    let id = &message["request_id"];
    let request = &message["request"];
    let response = match request["subtype"].as_str() {
        Some("mcp_message") => {
            let reply = if request["server_name"] == SERVER {
                mcp(&request["message"], turn).await
            } else {
                rpc_error(&request["message"]["id"], -32601, "Server not found")
            };
            json!({"mcp_response": reply})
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
    json!({
        "type": "control_response",
        "response": {"subtype": "success", "request_id": id, "response": response},
    })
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
            "description": super::TOOL_DESCRIPTION,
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
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// Runs one `croffle` tool call through the turn. A refused or failed action
/// is reported to the model as a tool error with the fault code only.
async fn call(params: &Value, turn: &Turn<'_>) -> Value {
    let action = match (params["name"].as_str(), params["arguments"].as_object()) {
        (Some(SERVER), Some(arguments)) if arguments.len() == 1 => arguments["action"].as_str(),
        _ => None,
    };
    let outcome = match action {
        Some(action) => turn.tool(action).await,
        None => Err(Fault::Invalid),
    };
    match outcome {
        Ok(output) => json!({"content": [{"type": "text", "text": output}]}),
        Err(fault) => json!({"content": [{"type": "text", "text": fault.code()}], "isError": true}),
    }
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
                        Ok("listing".to_owned())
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
}
