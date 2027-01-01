//! Claude Code adapter: one `claude -p` stream-json process per turn.
//!
//! The engine speaks the CLI's stream-json control protocol directly, without
//! the Agent SDK. Each turn starts a process for the account's profile, sends
//! the `initialize` control request, then the user message, and reads JSON
//! lines until the turn's `result`. Later turns pass `--resume` with the
//! session id the CLI reported. Only top-level `text_delta` stream events
//! become chat text; the text of whole assistant messages, thinking, tool
//! input, and the result prose are never forwarded, so nothing is
//! duplicated.
//!
//! The pictures of a user message, steering included, are base64 `image`
//! blocks before its text. `image` blocks of a top-level `assistant`
//! message are the model's own and become one gallery
//! ([`Turn::pictures`](super::Turn::pictures)); those in `user` messages
//! only echo the user's pictures or tool results and are never forwarded.
//!
//! Only a web-enabled chat gets built-ins: WebSearch and WebFetch. Their
//! calls and results are paired by [`web`] and reported as tool steps, not
//! chat text. The provider caches a request by its start, the tools and the
//! system prompt, so every run on one saved session starts alike
//! ([`opening`]): a [`compact`] run lists these tools too, and refuses them
//! ([`REFUSE_WEB`]).
//! Filesystem settings, slash commands, and every MCP server
//! except one are switched off, so the CLI has no shell (and cannot run the
//! `croffle` helper command). It reaches nodes and the linked channel rooms
//! only through the `croffle` tool of an SDK-type MCP server that this module
//! answers over the same pipes (`mcp_message` control requests); each call
//! goes to [`Turn::tool`](super::Turn::tool), which routes it through the
//! risk gate and approvals. Any other permission prompt is refused. Every
//! app chat turn appends the engine's memory skill to the system prompt (see
//! [`skill`]). Channel instructions append through a private prompt file,
//! never through process arguments, without replacing the CLI's defaults.
//! A review ([`Ai::review`](super::Ai::review)) passes neither
//! the server, the skill, nor `--resume`, and `--no-session-persistence`
//! keeps it out of the profile's sessions; one that may only read its
//! conversation (module [`lookup`](super::lookup)) gets the server with
//! those reads, and nothing else. A group turn is a chat turn
//! like any other, with the group guidance after the skill, but it is
//! never resumed or persisted either. Error
//! prose, tool payloads, and raw frames are never logged or returned;
//! failures become a coarse [`Fault`].
//!
//! The size at which the CLI compacts a session during a turn comes with
//! the environment of every run ([`AutoCompact`]).
//!
//! A prepared process receives nothing until [`run_child`]. Only the
//! separate [`compact`] process, which lists the tools of the chat but may
//! use none, may run a slash command: one literal `/compact`, on a fork,
//! never on the stored session itself.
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
//! The CLI runs the tool calls of one message at the same time only where
//! each tool is annotated with `readOnlyHint`, so the `croffle` tool of an
//! app chat turn carries it. It is a hint for the CLI's scheduling and says
//! nothing about what an action does: the engine alone orders the calls
//! that could affect each other and gates every one of them. Its only other
//! documented effects concern permission modes and transports no turn uses
//! (see ADR 0302).
//!
//! A call's answer is one MCP `text` block followed by its ordered `image`
//! blocks (base64 `data` and `mimeType`), moved into the reply rather than
//! copied. These include private answer photos, not only captures. The CLI
//! echoes tool results in its `user` messages; with an image that line is longer than
//! [`MAX_LINE`](super::MAX_LINE) and is skipped unread
//! ([`Turn::line`](super::Turn::line)).

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use serde_json::{Value, json};
use tokio::io::BufReader;
use tokio::process::Command;

use super::compact::Meter;
use super::{Turn, object, steer, told};
use crate::Fault;
use crate::images::Picture;

mod fork;
mod spend;
mod usage;
mod web;
mod window;

pub use fork::compact;
pub use spend::{Baseline, Models, settle};
pub use window::{AutoCompact, SETTING as AUTOCOMPACT, VAR as AUTOCOMPACT_VAR};

/// Name of the SDK-type MCP server and of its only tool.
const SERVER: &str = "croffle";
const INIT: &str = "croffle-init";
/// How long a finished turn's process may take to exit after its stdin
/// closes, so the CLI can finish writing the session before it is killed.
const EXIT_GRACE: Duration = Duration::from_secs(5);

/// Also used for model discovery: no built-ins.
pub(super) const ARGS: [&str; 13] = args(false);
const NO_COMMANDS: &str = "--disable-slash-commands";

/// `--tools` selects built-ins; `--allowedTools` alone would only grant
/// permission. Never enable the default set. Ignore filesystem settings
/// and hooks, and refuse any other permission request without prompting.
const fn args(web: bool) -> [&'static str; 13] {
    [
        "-p",
        "--verbose",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--include-partial-messages",
        "--setting-sources=",
        NO_COMMANDS,
        "--permission-mode=dontAsk",
        if web {
            "--tools=WebSearch,WebFetch"
        } else {
            "--tools="
        },
        if web {
            "--allowedTools=mcp__croffle__croffle,WebSearch,WebFetch"
        } else {
            "--allowedTools=mcp__croffle__croffle"
        },
        "--strict-mcp-config",
    ]
}

/// Refuses listed web tools. Without permission the CLI refuses WebSearch,
/// but still lets WebFetch read the sites on a list of its own. A rule for
/// all of a tool would take it off the list, one for every domain does not.
const REFUSE_WEB: &str = "--disallowedTools=WebFetch(domain:*)";
const MCP_CONFIG: &str =
    r#"--mcp-config={"mcpServers":{"croffle":{"type":"sdk","name":"croffle"}}}"#;
/// Echoes each user message as the CLI takes it, including the task
/// notification that hands a backgrounded call's answer to the model.
const REPLAY: &str = "--replay-user-messages";
/// Turns Fast mode on for this one process.
const FAST: &str = r#"--settings={"fastMode":true}"#;
/// The memory skill as system-level guidance of every app chat turn, new or
/// resumed, with the group guidance on a group turn; a channel turn and a
/// review get none.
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
/// A review runs without storing its session, so its id may be empty.
pub async fn run(command: Command, turn: &Turn<'_>) -> Result<String, Fault> {
    run_child(launch(command, turn, false)?, turn).await
}

/// Spawn only. Dropping the process kills its whole process group.
pub fn launch(mut command: Command, turn: &Turn<'_>, warm: bool) -> Result<super::Process, Fault> {
    configure(&mut command, turn, warm);
    let file = if turn.channel_system.is_empty() {
        None
    } else {
        // NamedTempFile creates a new 0600 file. Production commands put it
        // in the account's private tmp, never in its shared working directory.
        let directory = command
            .as_std()
            .get_envs()
            .find_map(|(key, value)| (key == "TMPDIR").then_some(value).flatten());
        let mut file = match directory {
            Some(directory) => tempfile::NamedTempFile::new_in(directory),
            None => tempfile::NamedTempFile::new(),
        }
        .map_err(|_| Fault::Unavailable)?;
        std::io::Write::write_all(file.as_file_mut(), turn.channel_system.as_bytes())
            .map_err(|_| Fault::Unavailable)?;
        command.arg("--append-system-prompt-file").arg(file.path());
        Some(file)
    };
    let mut process = super::spawn(command)?;
    process.1 = file;
    Ok(process)
}

fn initialize() -> Value {
    json!({
        "type": "control_request",
        "request_id": INIT,
        "request": {"subtype": "initialize", "hooks": null},
    })
}

fn prompt(turn: &Turn<'_>) -> Value {
    object([
        ("type", "user".into()),
        ("message", user(turn.prompt.to_owned(), turn.images)),
        ("parent_tool_use_id", Value::Null),
        ("session_id", "".into()),
    ])
}

/// Initialize and consume one process, prepared or cold.
pub(super) async fn run_child(
    mut process: super::Process,
    turn: &Turn<'_>,
) -> Result<String, Fault> {
    let mut stdin = process.stdin().take().ok_or(Fault::Unavailable)?;
    let mut reader = BufReader::new(process.stdout().take().ok_or(Fault::Unavailable)?);
    turn.send(&mut stdin, &initialize()).await?;
    let mut usage = usage::Usage::default();
    let mut web = web::Web::default();
    let mut session = None;
    let mut started = false;
    let mut awaiting_failure = false;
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
                        turn.send(&mut stdin, &steering(text, &input.images, &id)).await?;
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
        model(&message, &turn.meter);
        usage.observe(&message, &turn.meter)?;
        if awaiting_failure {
            // The synthetic assistant error can be generic; the result
            // carries the reason. Do not dispatch tools or forward further
            // model output while waiting for this failed turn to end.
            match message["type"].as_str() {
                Some("system" | "rate_limit_event" | "command_lifecycle") => continue,
                Some("result") => return Err(result_fault(&message)),
                _ => return Err(Fault::Unavailable),
            }
        }
        if turn.web && started {
            web.observe(&message, turn).await?;
        }
        match message["type"].as_str() {
            Some("control_response") if message["response"]["request_id"] == INIT => {
                if started || message["response"]["subtype"] != "success" {
                    return Err(Fault::Unavailable);
                }
                started = true;
                turn.send(&mut stdin, &prompt(turn)).await?;
                turn.meter.bill.sent();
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
                if event["type"] == "message_start" && turn.live {
                    turn.another().await?;
                } else if event["type"] == "content_block_delta"
                    && event["delta"]["type"] == "text_delta"
                    && let Some(text) = event["delta"]["text"].as_str()
                {
                    if !turn.held() {
                        turn.text(text).await?;
                    }
                } else if event["type"] == "content_block_start"
                    && event["content_block"]["type"] == "image"
                {
                    // The whole message with the image follows in one line.
                    turn.expect_image();
                }
            }
            Some("assistant") => {
                if let Some(error) = message["error"].as_str() {
                    if message["parent_tool_use_id"].is_null()
                        && matches!(error, "invalid_request" | "unknown")
                    {
                        awaiting_failure = true;
                        open = false;
                        continue;
                    }
                    return Err(assistant_fault(error));
                }
                if message["parent_tool_use_id"].is_null()
                    && let Some(blocks) = message["message"]["content"].as_array()
                {
                    let images: Vec<&str> = blocks.iter().filter_map(image).collect();
                    turn.pictures(&images).await?;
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
                if turn.held()
                    && let Some(text) = message["result"].as_str()
                {
                    turn.text(text).await?;
                }
                session = uuid(&message["session_id"]).or(session);
                // Steering still on its way, or an answer still owed to
                // the model, starts another turn of this reply.
                if offered.is_none() && background.is_empty() {
                    break;
                }
                // Steering marks where the next message begins itself.
                if offered.is_none() {
                    turn.ended().await?;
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

/// Notes the model the CLI says it runs, for the usage record.
fn model(message: &Value, meter: &Meter) {
    if message["type"] == "system"
        && message["subtype"] == "init"
        && let Some(name) = message["model"].as_str()
    {
        meter.bill.model(name);
    }
}

/// Answers one control request from the CLI, owning it while it waits.
async fn answer(message: Value, turn: &Turn<'_>) -> Value {
    control(&message, turn).await
}

/// The base64 data of an `image` content block; `None` for other blocks.
fn image(block: &Value) -> Option<&str> {
    let source = &block["source"];
    (block["type"] == "image" && source["type"] == "base64")
        .then(|| source["data"].as_str())
        .flatten()
}

/// The user message of `text` and `images`: the plain text without images,
/// else a block for each image in order, then the text unless it is empty.
fn user(text: String, images: &[Picture]) -> Value {
    let content = if images.is_empty() {
        text.into()
    } else {
        let mut blocks: Vec<Value> = images
            .iter()
            .map(|image| {
                object([
                    ("type", "image".into()),
                    (
                        "source",
                        object([
                            ("type", "base64".into()),
                            ("media_type", image.mime().into()),
                            ("data", STANDARD.encode(image.bytes()).into()),
                        ]),
                    ),
                ])
            })
            .collect();
        if !text.is_empty() {
            blocks.push(object([("type", "text".into()), ("text", text.into())]));
        }
        blocks.into()
    };
    object([("role", "user".into()), ("content", content)])
}

/// One steering input as a user message the CLI reads in the running
/// turn, without stopping a croffle call that is still waiting.
fn steering(text: String, images: &[Picture], id: &str) -> Value {
    object([
        ("type", "user".into()),
        ("message", user(text, images)),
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
            let reply = if request["server_name"] == SERVER && turn.has_tool() {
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
        Some("tools/list") => {
            let mut tool = turn.offered(SERVER);
            if turn.app_context() {
                // Lets the CLI send calls together; see the module docs.
                tool["annotations"] = json!({"readOnlyHint": true});
            }
            json!({"tools": [tool]})
        }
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
/// is reported to the model as a tool error, as [`told`] words it. An
/// answer's images follow its text as ordered MCP `image` blocks.
async fn call(params: &Value, turn: &Turn<'_>) -> Value {
    let action = match (params["name"].as_str(), params["arguments"].as_object()) {
        (Some(SERVER), Some(arguments)) if arguments.len() == 1 => arguments["action"].as_str(),
        _ => None,
    };
    let outcome = match action {
        Some(action) => turn.tool(action).await,
        None => Err(turn.malformed(true).await),
    };
    let output = match outcome {
        Ok(output) => output,
        Err(failure) => {
            return json!({"content": [{"type": "text", "text": told(failure)}], "isError": true});
        }
    };
    let mut content = Vec::with_capacity(1 + output.images.len());
    content.push(object([
        ("type", "text".into()),
        ("text", output.text.into()),
    ]));
    for image in output.images {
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
    canonical(text).then(|| text.to_owned())
}

fn canonical(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => matches!(byte, b'0'..=b'9' | b'a'..=b'f'),
        })
}

/// Adds the fixed flags of `turn`: with the `croffle` server if it has the
/// tool, and the memory skill for an app chat turn. They settle the tools
/// and the system prompt every request starts with, and so whether it finds
/// the session in the provider's cache. A `/compact` run (`compacting`)
/// therefore takes those of the session's turns, the web tools if they have
/// them ([`Turn::web`]); it only may use no tool, and needs slash commands.
fn opening(command: &mut Command, turn: &Turn<'_>, compacting: bool) {
    let tool = turn.has_tool();
    command.args(args(turn.web).into_iter().filter(|arg| {
        if arg.starts_with("--allowedTools=") {
            tool && !compacting
        } else {
            !(compacting && *arg == NO_COMMANDS)
        }
    }));
    if tool {
        command.arg(MCP_CONFIG);
        if compacting && turn.web {
            command.arg(REFUSE_WEB);
        }
    }
    if !turn.isolated && !compacting {
        command.arg(REPLAY);
    }
    if turn.app_context() {
        command.args(skill(turn));
    }
}

/// Adds the flags of `turn`: the [`opening`], then its model,
/// effort, Fast mode, and session, each only when set. Fast mode comes as
/// flag settings, which `--setting-sources=` leaves in place.
fn configure(command: &mut Command, turn: &Turn<'_>, warm: bool) {
    opening(command, turn, false);
    if turn.unsaved() {
        command.arg("--no-session-persistence");
    }
    // A resumed CLI may otherwise compact on its own *before* the first
    // message when the cache has expired. Keep normal in-turn compaction.
    let settings = match (warm, turn.fast) {
        (true, true) => Some(r#"--settings={"idleCompaction":false,"fastMode":true}"#),
        (true, false) => Some(r#"--settings={"idleCompaction":false}"#),
        (false, true) => Some(FAST),
        (false, false) => None,
    };
    options(command, turn, settings);
}

fn options(command: &mut Command, turn: &Turn<'_>, settings: Option<&str>) {
    if !turn.model.is_empty() {
        command.arg(format!("--model={}", turn.model));
    }
    if let Some(effort) = turn.effort {
        command.arg(format!("--effort={effort}"));
    }
    if let Some(settings) = settings {
        command.arg(settings);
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

    #[tokio::test]
    async fn delivers_private_answer_photos_in_order() {
        use crate::nodes::{Image, ToolOutput};

        let (tx, mut rx) = mpsc::channel(1);
        let turn = Turn::new("hi", "", None, &tx, crate::ai::IDLE);
        let params = json!({"name": SERVER, "arguments": {"action": "/ask {}"}});
        let answer = async {
            let Some(Piece::Tool { reply, .. }) = rx.recv().await else {
                panic!("expected a tool request");
            };
            reply
                .send(Ok(ToolOutput {
                    text: "answer".to_owned(),
                    images: vec![
                        Image {
                            mime: "image/png",
                            data: "iVBORw0KGgo=".to_owned(),
                        },
                        Image {
                            mime: "image/jpeg",
                            data: "/9j/2Q==".to_owned(),
                        },
                    ],
                    observation: false,
                }))
                .expect("tool receiver");
        };
        let (output, ()) = tokio::join!(call(&params, &turn), answer);
        assert_eq!(
            output,
            json!({"content": [
                {"type": "text", "text": "answer"},
                {"type": "image", "mimeType": "image/png", "data": "iVBORw0KGgo="},
                {"type": "image", "mimeType": "image/jpeg", "data": "/9j/2Q=="},
            ]})
        );
    }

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
        configure(&mut command, turn, false);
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
        configure(&mut command, &turn, false);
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

    #[test]
    fn web_is_an_explicit_pair_of_built_ins_even_on_warm_resume() {
        let (tx, _rx) = mpsc::channel(1);
        let mut turn = Turn::new("hi", "", Some(SESSION), &tx, crate::ai::IDLE);
        for warm in [false, true] {
            for web in [false, true] {
                turn.web = web;
                let mut command = Command::new("claude");
                configure(&mut command, &turn, warm);
                let args: Vec<_> = command
                    .as_std()
                    .get_args()
                    .filter_map(|a| a.to_str())
                    .collect();
                let tools: Vec<_> = args
                    .iter()
                    .copied()
                    .filter(|a| a.starts_with("--tools") || a.starts_with("--allowedTools"))
                    .collect();
                let expected = if web {
                    [
                        "--tools=WebSearch,WebFetch",
                        "--allowedTools=mcp__croffle__croffle,WebSearch,WebFetch",
                    ]
                } else {
                    ["--tools=", "--allowedTools=mcp__croffle__croffle"]
                };
                assert_eq!(tools, expected);
                for fixed in [
                    MCP_CONFIG,
                    "--strict-mcp-config",
                    "--permission-mode=dontAsk",
                    "--setting-sources=",
                    "--disable-slash-commands",
                ] {
                    assert!(args.contains(&fixed));
                }
            }
        }
    }

    /// What a request starts with settles whether the provider finds the
    /// session in its cache, so a `/compact` lists the same as the turns
    /// before it, and only refuses more.
    #[test]
    fn a_compaction_differs_from_a_turn_only_in_what_it_allows() {
        let (tx, _rx) = mpsc::channel(1);
        let args = |web: bool, compacting: bool| -> Vec<String> {
            let mut turn = Turn::new("hi", "", Some(SESSION), &tx, crate::ai::IDLE);
            turn.web = web;
            let mut command = Command::new("claude");
            opening(&mut command, &turn, compacting);
            command
                .as_std()
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect()
        };
        let differing = |web: bool| -> Vec<String> {
            let (turn, compaction) = (args(web, false), args(web, true));
            let removed = turn.iter().filter(|arg| !compaction.contains(arg));
            let added = compaction.iter().filter(|arg| !turn.contains(arg));
            removed.chain(added).cloned().collect()
        };
        assert_eq!(
            differing(true),
            [
                "--disable-slash-commands",
                "--allowedTools=mcp__croffle__croffle,WebSearch,WebFetch",
                "--replay-user-messages",
                "--disallowedTools=WebFetch(domain:*)"
            ]
        );
        assert_eq!(
            differing(false),
            [
                "--disable-slash-commands",
                "--allowedTools=mcp__croffle__croffle",
                "--replay-user-messages"
            ]
        );
    }

    /// Every app chat turn, new or resumed, carries this build's skill with
    /// the snapshot off, whatever the turn's prompt or session: a session
    /// from an older build (or with empty documents) gets the current
    /// guidance. A channel turn and a review get none.
    #[test]
    fn passes_the_memory_skill_to_every_app_chat_turn_only() {
        use crate::ai::context::MEMORY_SKILL;

        let (tx, _rx) = mpsc::channel(1);
        let args = |turn: &Turn<'_>| -> Vec<String> {
            let mut command = Command::new("claude");
            configure(&mut command, turn, false);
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
        for turn in [&fresh, &resumed, &grouped] {
            let args = args(turn);
            let text = crate::ai::context::memory_skill(turn);
            assert!(text.starts_with(MEMORY_SKILL.trim_end()));
            assert_eq!(text.contains(crate::ai::group::GUIDE), turn.group);
            assert_eq!(skill(&args, text), 1);
            assert!(args.iter().any(|arg| arg == MCP_CONFIG));
            assert!(args.iter().any(|arg| arg == REPLAY));
            let unsaved = args.iter().any(|arg| arg == "--no-session-persistence");
            assert_eq!(unsaved, turn.group);
            let prompts = args.iter().filter(|arg| arg.contains("system-prompt"));
            assert_eq!(prompts.count(), 2);
            assert!(!args.iter().any(|arg| arg.contains(turn.prompt)));
        }
        assert!(!MEMORY_SKILL.trim().is_empty());

        let mut channel = Turn::new("hi", "", None, &tx, crate::ai::IDLE);
        channel.channel = true;
        let posted = args(&channel);
        assert!(!posted.iter().any(|arg| arg.contains("system-prompt")));
        assert!(posted.iter().any(|arg| arg == MCP_CONFIG));

        let mut review = Turn::new("hi", "", None, &tx, crate::ai::IDLE);
        review.isolated = true;
        let reviewed = args(&review);
        assert!(!reviewed.iter().any(|arg| arg.contains("system-prompt")));
        assert!(!reviewed.iter().any(|arg| arg == MEMORY_SKILL));
        assert!(!reviewed.iter().any(|arg| arg == REPLAY));
    }

    #[tokio::test]
    async fn channel_instructions_append_privately_for_every_tool_mode() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::Stdio;

        const SYSTEM: &str = "channel guide; owner instructions; SOUL-93b2\n\n";
        let dir = tempfile::tempdir().expect("temporary directory");
        let (requests, served) = crate::ai::lookup::serve(None, true, vec![]);
        // Full tools, lookup only, no tools, then an ordinary one-shot run.
        for mode in 0..4 {
            for user in [
                "MEMORY-42 USER-91 history-73 message-1 now-1",
                "MEMORY-13 USER-27 history-82 message-2 now-2",
            ] {
                let script = format!(
                    r#"
printf '%s\n' "$@" > '{record}/args'
file=
while [ "$#" -gt 0 ]; do
  case "$1" in --append-system-prompt-file) shift; file=$1 ;; esac
  shift
done
if [ -n "$file" ]; then cat "$file" > '{record}/system'; else : > '{record}/system'; fi
read -r line || exit 1
printf '%s\n' '{{"type":"control_response","response":{{"subtype":"success","request_id":"croffle-init","response":{{}}}}}}'
read -r line || exit 1
printf '%s\n' "$line" > '{record}/user'
printf '%s\n' '{{"type":"result","subtype":"success","is_error":false,"session_id":"{SESSION}","result":""}}'
"#,
                    record = dir.path().display(),
                );
                let mut command = Command::new("/bin/sh");
                command
                    .arg("-c")
                    .arg(script)
                    .arg("claude")
                    .env("TMPDIR", dir.path())
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());
                let (tx, _rx) = mpsc::channel(1);
                let mut turn = Turn::new(user, "", None, &tx, crate::ai::IDLE);
                turn.channel = mode == 0;
                turn.isolated = mode != 0;
                if mode < 3 {
                    turn.channel_system = SYSTEM;
                }
                if mode == 1 {
                    turn.lookup = Some(crate::ai::lookup::Lookup::new(&requests));
                }
                let process = launch(command, &turn, false).expect("launch");
                let path = process.1.as_ref().map(|file| file.path().to_owned());
                assert_eq!(path.is_some(), mode < 3);
                if let Some(path) = &path {
                    assert_eq!(path.parent(), Some(dir.path()));
                    let metadata = std::fs::metadata(path).expect("private prompt file");
                    assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
                }
                assert_eq!(run_child(process, &turn).await, Ok(SESSION.to_owned()));
                assert!(path.as_ref().is_none_or(|path| !path.exists()));
                assert_eq!(
                    std::fs::read_to_string(dir.path().join("system")).expect("system"),
                    if mode < 3 { SYSTEM } else { "" }
                );
                let sent: Value = serde_json::from_str(
                    &std::fs::read_to_string(dir.path().join("user")).expect("user"),
                )
                .expect("user JSON");
                assert_eq!(sent["message"]["role"], "user");
                assert_eq!(sent["message"]["content"], user);
                let args = std::fs::read_to_string(dir.path().join("args")).expect("args");
                assert!(!args.contains(SYSTEM));
                assert!(!args.contains("SOUL-93b2"));
                assert!(!args.contains(user));
                assert!(!args.contains(super::super::context::MEMORY_SKILL));
                assert!(!args.lines().any(|arg| {
                    arg == "--system-prompt"
                        || arg.starts_with("--system-prompt=")
                        || arg == "--system-prompt-file"
                        || arg == "--append-system-prompt"
                        || arg.starts_with("--resume")
                }));
                assert!(args.lines().any(|arg| arg == "--no-session-persistence"));
                assert_eq!(args.lines().any(|arg| arg == MCP_CONFIG), mode < 2);
            }
        }
        drop(requests);
        assert!(served.await.expect("lookup server").is_empty());
    }

    #[tokio::test]
    async fn private_channel_instructions_are_removed_on_cancellation() {
        use std::process::Stdio;

        let dir = tempfile::tempdir().expect("temporary directory");
        let (tx, _rx) = mpsc::channel(1);
        let mut turn = Turn::new("untrusted user data", "", None, &tx, crate::ai::IDLE);
        turn.channel = true;
        turn.channel_system = "owner instructions and SOUL";
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "read -r line"])
            .env("TMPDIR", dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let process = launch(command, &turn, false).expect("launch");
        let path = process
            .1
            .as_ref()
            .expect("private prompt")
            .path()
            .to_owned();
        drop(process);
        assert!(!path.exists());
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
        assert_eq!(tools[0]["description"], crate::ai::APP_DESCRIPTION);
        assert_eq!(tools[0]["annotations"], json!({"readOnlyHint": true}));

        let mut channel = Turn::new("hi", "", None, &tx, crate::ai::IDLE);
        channel.channel = true;
        let list = mcp(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
            &channel,
        )
        .await;
        assert_eq!(
            list["result"]["tools"][0]["description"],
            crate::ai::CHANNEL_DESCRIPTION
        );
        assert!(list["result"]["tools"][0]["annotations"].is_null());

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
                        Err(Fault::Forbidden.into())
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
        // The chat counts a call without an action as an empty one.
        let expected = ["/run ls", "/run rm -rf /", "", "", ""];
        assert_eq!(actions, Some(expected.map(str::to_owned).to_vec()));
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
                            images: vec![Image {
                                mime: "image/jpeg",
                                data: "/9j/2Q==".to_owned(),
                            }],
                            observation: true,
                        }));
                    }
                    Piece::Text(text) => seen.push(text),
                    Piece::Ended => seen.push("|".to_owned()),
                    Piece::Images(pictures) => seen.push(format!("{pictures:?}")),
                    Piece::Another | Piece::Drawing { .. } | Piece::Drawn { .. } => {}
                    Piece::Fallback(next) => seen.push(next),
                    Piece::Web { label, .. } => seen.push(label),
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

    /// Runs `script` as the CLI of a one-shot run that may read its
    /// conversation again, or only its older messages on `provider`,
    /// answered with `answers`. The script starts once the prompt came, and
    /// only with exactly the flags of such a run; its
    /// `mcp <server> <method> <params>` records the reply. Returns the
    /// outcome, the text sent, the replies, and the actions asked for.
    async fn look_up(
        provider: Option<&'static str>,
        script: &str,
        answers: Vec<Result<String, Fault>>,
    ) -> (Result<String, Fault>, Vec<String>, Vec<Value>, Vec<String>) {
        use std::process::Stdio;

        const START: &str = r#"
args=" $0 $* "
for flag in --tools= --setting-sources= --strict-mcp-config --disable-slash-commands \
  --permission-mode=dontAsk --allowedTools=mcp__croffle__croffle --no-session-persistence \
  '--mcp-config={"mcpServers":{"croffle":{"type":"sdk","name":"croffle"}}}'; do
  case "$args" in *" $flag "*) ;; *) exit 1 ;; esac
done
case "$args" in *' --resume='*|*' --append-system-prompt '*|*' --replay-user-messages '*) exit 1 ;; esac
mcp() {
  printf '{"type":"control_request","request_id":"m1","request":{"subtype":"mcp_message","server_name":"%s","message":{"jsonrpc":"2.0","id":5,"method":"%s","params":%s}}}\n' "$1" "$2" "$3"
  read -r l || exit 1
  printf '%s\n' "$l" >> '@RECORD@'
}
act() { mcp croffle tools/call "{\"name\":\"croffle\",\"arguments\":{\"action\":\"$1\"}}"; }
read -r l; case $l in *'"subtype":"initialize"'*) ;; *) exit 1 ;; esac
printf '%s\n' '{"type":"control_response","response":{"subtype":"success","request_id":"croffle-init","response":{}}}'
read -r l; case $l in *'"type":"user"'*) ;; *) exit 1 ;; esac
"#;
        let dir = tempfile::tempdir().expect("temporary directory");
        let record = dir.path().join("replies");
        let script = format!("{START}{script}").replace("@RECORD@", &record.display().to_string());
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let (requests, served) = crate::ai::lookup::serve(provider, provider.is_none(), answers);
        let (tx, mut rx) = mpsc::channel(8);
        let mut turn = Turn::new("hi", "", None, &tx, crate::ai::IDLE);
        turn.isolated = true;
        turn.lookup = Some(crate::ai::lookup::Lookup::new(&requests));
        let outcome = run(command, &turn).await;
        drop(turn);
        drop(tx);
        drop(requests);
        let mut texts = Vec::new();
        while let Some(piece) = rx.recv().await {
            match piece {
                Piece::Text(text) => texts.push(text),
                other => panic!("a one-shot run sends only text, got {other:?}"),
            }
        }
        let replies = std::fs::read_to_string(&record)
            .expect("replies")
            .lines()
            .map(|line| {
                let mut reply: Value = serde_json::from_str(line).expect("json");
                reply["response"]["response"]["mcp_response"].take()
            })
            .collect();
        (outcome, texts, replies, served.await.expect("served"))
    }

    /// A one-shot run with a lookup has the one action and no other: the
    /// tools of chat turns are neither listed nor run.
    #[tokio::test]
    async fn a_one_shot_run_may_only_read_its_conversation_again() {
        let (outcome, texts, replies, asked) = look_up(
            None,
            r#"
mcp croffle tools/list '{}'
mcp files tools/list '{}'
act '/run ls'
act '/channel-context C0OTHER'
mcp croffle tools/call '{"name":"croffle","arguments":{"action":"/channel-context","room":"C0OTHER"}}'
mcp croffle tools/call '{"name":"Bash","arguments":{"action":"/channel-context"}}'
act '/channel-context'
act '/channel-context'
act '/channel-context'
printf '%s\n' '{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Done"}}}'
printf '%s\n' '{"type":"result","subtype":"success","is_error":false}'
"#,
            vec![Ok("recent".to_owned()), Err(Fault::Conflict)],
        )
        .await;
        assert_eq!(outcome, Ok(String::new()));
        assert_eq!(texts, ["Done"]);
        assert_eq!(asked, ["/channel-context"; 2]);
        let tools = &replies[0]["result"]["tools"];
        assert_eq!(tools.as_array().map(Vec::len), Some(1));
        assert_eq!(
            tools[0]["inputSchema"]["properties"],
            json!({"action": {"type": "string", "enum": ["/channel-context"]}})
        );
        let description = tools[0]["description"].as_str().expect("description");
        assert!(!description.contains("/run") && !description.contains("/history"));
        assert_eq!(replies[1]["error"]["code"], -32601);
        let failed =
            |code: &str| json!({"content": [{"type": "text", "text": code}], "isError": true});
        let results: Vec<_> = replies[2..].iter().map(|reply| &reply["result"]).collect();
        assert_eq!(
            results,
            [
                &failed("forbidden"),
                &failed("forbidden"),
                &failed("invalid"),
                &failed("invalid"),
                &json!({"content": [{"type": "text", "text": "recent"}]}),
                &failed("conflict"),
                &failed("limited"),
            ]
        );
    }

    /// Older messages come from the run's own provider only, and the action
    /// reaches the reader as the model wrote it.
    #[tokio::test]
    async fn a_one_shot_run_may_read_older_messages() {
        let (outcome, texts, replies, asked) = look_up(
            Some("discord"),
            r#"
mcp croffle tools/list '{}'
act '/run ls'
act '/channel-context'
mcp croffle tools/call '{"name":"croffle","arguments":{"action":"/slack {\"op\":\"history\"}"}}'
mcp croffle tools/call '{"name":"croffle","arguments":{"action":"/discord {\"op\":\"history\",\"channel\":\"175928847299117063\"}"}}'
mcp croffle tools/call '{"name":"croffle","arguments":{"action":"/discord {\"op\":\"history\",\"limit\":10}"}}'
printf '%s\n' '{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Done"}}}'
printf '%s\n' '{"type":"result","subtype":"success","is_error":false}'
"#,
            vec![Ok("older".to_owned())],
        )
        .await;
        assert_eq!(outcome, Ok(String::new()));
        assert_eq!(texts, ["Done"]);
        assert_eq!(asked, [r#"/discord {"op":"history","limit":10}"#]);
        let tools = &replies[0]["result"]["tools"];
        assert_eq!(tools.as_array().map(Vec::len), Some(1));
        assert_eq!(
            tools[0]["inputSchema"]["properties"],
            json!({"action": {"type": "string"}})
        );
        for refused in &replies[1..5] {
            assert_eq!(refused["result"]["isError"], true, "{refused}");
        }
        assert_eq!(
            replies[5]["result"],
            json!({"content": [{"type": "text", "text": "older"}]})
        );
    }

    #[tokio::test]
    async fn endless_lookups_end_the_run() {
        let (outcome, texts, _, asked) = look_up(
            None,
            "while :; do act '/channel-context'; done\n",
            vec![Ok("one".to_owned()), Ok("two".to_owned())],
        )
        .await;
        assert_eq!(outcome, Err(Fault::Unavailable));
        assert_eq!(texts, Vec::<String>::new());
        assert_eq!(asked, ["/channel-context"; 2]);
    }

    /// Without a lookup, a one-shot run has no server to call at all.
    #[tokio::test]
    async fn a_plain_one_shot_run_has_no_tool() {
        let (tx, mut rx) = mpsc::channel(1);
        let mut turn = Turn::new("hi", "", None, &tx, crate::ai::IDLE);
        turn.isolated = true;
        let mut command = Command::new("claude");
        configure(&mut command, &turn, false);
        assert!(!command.as_std().get_args().any(|arg| {
            let arg = arg.to_string_lossy();
            arg.starts_with("--mcp-config") || arg.starts_with("--allowedTools")
        }));
        for method in ["tools/list", "tools/call"] {
            let reply = control(
                &json!({"type": "control_request", "request_id": "r1", "request": {
                    "subtype": "mcp_message", "server_name": "croffle",
                    "message": {"jsonrpc": "2.0", "id": 1, "method": method, "params": {
                        "name": "croffle", "arguments": {"action": "/channel-context"},
                    }},
                }}),
                &turn,
            )
            .await;
            assert_eq!(
                reply["response"]["response"]["mcp_response"]["error"]["code"],
                -32601
            );
        }
        assert!(rx.try_recv().is_err());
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

    #[tokio::test]
    async fn an_interrupted_web_call_prevents_fallback_before_its_input_arrives() {
        let script = format!(
            "{PRELUDE}{}",
            r#"
echo '{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","name":"WebSearch","id":"s","input":{}}}}'
echo '{"type":"result","subtype":"error_during_execution","is_error":true,"api_error_status":429}'
"#
        );
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(script.replace("@SESSION@", SESSION))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped());
        let (tx, mut rx) = mpsc::channel(1);
        let mut turn = Turn::new("hi", "", None, &tx, crate::ai::IDLE);
        turn.web = true;
        assert_eq!(run(command, &turn).await, Err(Fault::Limited));
        assert!(turn.acted());
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn an_opaque_assistant_error_can_precede_the_structured_overflow_reason() {
        use std::process::Stdio;

        let script = format!(
            "{PRELUDE}{}",
            r#"
echo '{"type":"assistant","error":"invalid_request","message":{"model":"<synthetic>"}}'
echo '{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"prompt_too_long"}'
"#
        );
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(script.replace("@SESSION@", SESSION))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let (tx, _rx) = mpsc::channel(1);
        let turn = Turn::new("hi", "", Some(SESSION), &tx, crate::ai::IDLE);
        assert_eq!(run(command, &turn).await, Err(Fault::Limited));
        assert!(turn.meter.snapshot().overflow);
    }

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
                    Piece::Ended => seen.push("|".to_owned()),
                    Piece::Images(pictures) => seen.push(format!("{pictures:?}")),
                    Piece::Another | Piece::Drawing { .. } | Piece::Drawn { .. } => {}
                    Piece::Fallback(next) => seen.push(next),
                    Piece::Web { label, .. } => seen.push(label),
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

    /// Two different PNG files.
    const PICTURES: [&str; 2] = [
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGMQUDAAAACkAGE0Zn1yAAAAAElFTkSuQmCC",
        "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR4nGMQUDAAIgACZwDBk0QOYQAAAABJRU5ErkJggg==",
    ];

    /// An `image` content block of a PNG.
    fn block(data: &str) -> Value {
        json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": data}})
    }

    /// The user's pictures go before the text, in order; the CLI's API
    /// refuses an empty text block, so an image-only message has none.
    #[test]
    fn gives_pictures_before_the_text() {
        let pictures = PICTURES.map(|data| {
            Picture::new("image/png", STANDARD.decode(data).expect("base64")).expect("picture")
        });
        let [first, second] = PICTURES.map(block);
        assert_eq!(
            user("compare".to_owned(), &pictures),
            json!({"role": "user", "content": [first, second, {"type": "text", "text": "compare"}]})
        );
        assert_eq!(
            steering(String::new(), &pictures, "id")["message"],
            json!({"role": "user", "content": [first, second]})
        );
        assert_eq!(
            user("hi".to_owned(), &[]),
            json!({"role": "user", "content": "hi"})
        );
    }

    /// Image blocks of the model's own message arrive as one gallery with
    /// no text around it, and never in a one-shot run; the echo of the user's
    /// pictures and a subagent's message never do.
    #[tokio::test]
    async fn hands_on_only_the_models_own_images() {
        use std::process::Stdio;

        let [first, second] = PICTURES.map(block);
        let line = |kind: &str, parent: Value, content: Value| {
            let message = json!({
                "type": kind,
                "message": {"role": kind, "content": content},
                "parent_tool_use_id": parent,
            });
            format!("printf '%s\\n' '{message}'\n")
        };
        let lines = [
            line("user", Value::Null, json!([first])),
            line("assistant", json!("toolu_01"), json!([first])),
            line(
                "assistant",
                Value::Null,
                json!([first, {"type": "text", "text": ""}, second]),
            ),
        ]
        .concat();
        let script = format!("{PRELUDE}{lines}done_\n").replace("@SESSION@", SESSION);
        for app_chat in [true, false] {
            let mut command = Command::new("/bin/sh");
            command
                .arg("-c")
                .arg(&script)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true);
            let (tx, mut rx) = mpsc::channel(8);
            let mut turn = Turn::new("hi", "", None, &tx, crate::ai::IDLE);
            turn.isolated = !app_chat;
            assert_eq!(run(command, &turn).await, Ok(SESSION.to_owned()));
            drop(turn);
            drop(tx);
            if app_chat {
                let Some(Piece::Images(gallery)) = rx.recv().await else {
                    panic!("expected the model's pictures");
                };
                let shown: Vec<_> = gallery
                    .iter()
                    .map(|picture| STANDARD.encode(picture.bytes()))
                    .collect();
                assert_eq!(shown, PICTURES);
            }
            assert!(rx.recv().await.is_none());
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
        assert_eq!(steered.seen, ["/run ls", "^7", "redirected", "|", " done"]);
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
