//! MCP server for tasks arriving over the node link.
//!
//! Each `task` frame carries one JSON-RPC 2.0 request whose numeric `id`
//! equals the frame id; the returned string is the matching response for the
//! `result` frame. Supported methods: `initialize`, `ping`, `tools/list`, and
//! `tools/call` (protocol revision `2025-06-18`). Every call checks the
//! effective scopes (local opt-in intersected with the engine grant):
//!
//! | Tool         | Arguments                 | Scope           |
//! |--------------|---------------------------|-----------------|
//! | `shell`      | `{command}`               | [`SHELL`]       |
//! | `shell_private` | `{argv, masks}`        | [`SHELL`]       |
//! | `shell_start` | `{id, command, seconds?}` | [`SHELL`]       |
//! | `shell_start_private` | `{id, argv, masks, seconds?}` | [`SHELL`] |
//! | `shell_poll` | `{id, tail}`              | [`SHELL`]       |
//! | `shell_stop` | `{id}`                    | none            |
//! | `read_file`  | `{path}`                  | [`FILES`]       |
//! | `read_file_chunk` | `{path, offset, length}` | [`FILES`]   |
//! | `discover_bot_import` | `{}`             | [`FILES`]      |
//! | `discover_openmausbot` | `{}`            | [`FILES`]      |
//! | `list_bot_import` | `{folder, history}`   | [`FILES`]      |
//! | `read_bot_import_chunk` | `{folder, path, history, snapshot?, offset, length}` | [`FILES`] |
//! | `write_file` | `{path, content}`         | [`FILES`]       |
//! | `computer`   | `{action}` (see below)    | [`SCREEN`]      |
//! | `computer_observe` | `{action}` (see below) | [`SCREEN`]   |
//! | `browser`    | `{bot_id, action}`        | [`BROWSER`]     |
//!
//! The two private shell RPCs are engine-only, not advertised as tools. They
//! run a native program and argv directly, never through an implicit shell,
//! and replace exact `masks` on both pipes before output capture or polling.
//! Pending match prefixes stay private until complete or safe to release.
//!
//! `shell_start` runs a command in the background under an `id` the engine
//! made up, 32 random lowercase hex digits, and kills it after `seconds`, at
//! most [`MAX_RUN`], or [`DEFAULT_RUN`] without them. `shell_poll` answers the JSON
//! `{"state","code"?,"signal"?,"output","cut"}`: `state` is `running`,
//! `exited` (with `code`), `signaled` (with `signal` where known),
//! `stopped`, or `timed_out`, `output` the latest at most `tail` bytes, at
//! most 12 KiB and less where the response would not hold them, and `cut`
//! whether older output is left out. `shell_stop` kills the command and
//! answers the same without output; it only takes away, so it works without
//! the scope. An `id` this process does not know is the tool error
//! `no such command`. A link without [`SHELL`] stops them all.
//!
//! `computer` and `computer_observe` additionally need the operator to
//! configure cua-driver through [`DRIVER_ENV`], or on macOS to start with
//! `croffle run --computer-use` for the Cua-signed app beside
//! `croffle`, or else at [`SIGNED_APP`]; they are disabled by default.
//! The desktop app's node uses the driver included in the app by itself.
//! [`Computer`] checks the driver once when the node starts, and only a
//! driver it accepted is advertised and run.
//! Their `action` objects are described in the `computer` module.
//!
//! `browser` drives the own, persistent browser of the bot `bot_id`, which
//! the engine alone chooses. It is likewise advertised and run only when the
//! operator configured it; see the `browser` module. [`handle_browser`]
//! also answers a private form operation, never offered on the node link.
//!
//! Tool text is limited to 12 KiB and the whole response to 32 KiB; error
//! messages are fixed strings. The `browser` actions `snapshot`, `read`, and
//! `observe` answer in pages of at most 20 KiB that are never clipped. Only a successful `computer_observe` capture
//! (`screenshot`, `get_window_state` unless asked for the tree alone, or
//! `zoom`) and the `browser` actions `frame`, `screenshot`, `thumbnail`, and,
//! if there is a new picture, `watch` also yield an image: raw PNG or JPEG
//! bytes of at most [`MAX_IMAGE`], carried beside the response, never inside
//! it.

mod browser;
mod computer;
mod cua;
mod driver;

use std::time::Duration;

use serde_json::{Map, Value, json};

pub use cua::{Computer, DRIVER_ENV, NOT_MACOS};
pub use driver::{App, NEEDS_PERMISSIONS, SIGNED_APP};
pub(crate) use driver::{DriverState, Step, setup};

use crate::ops::{MAX_OUTPUT as MAX_TOOL_TEXT, Report, Root, State};
use crate::wire::{BROWSER, FILES, MAX_IMAGE, MAX_TEXT as MAX_MESSAGE, SCREEN, SHELL, image_mime};
use cua::{Driver, Reply};

/// The MCP protocol revision spoken by the node and to cua-driver.
pub const PROTOCOL_VERSION: &str = "2025-06-18";
/// Appended to text cut at [`MAX_TOOL_TEXT`].
const TRUNCATED: &str = "\n[truncated]";
/// Seconds a background command may run when the engine names no limit: what
/// an engine from before `seconds` tells its bots.
const DEFAULT_RUN: u64 = 60 * 60;
/// Most seconds an engine can give a background command: 7 days.
const MAX_RUN: u64 = 7 * 24 * 60 * 60;
const NOT_CONFIGURED: &str = "computer use is not configured on this node";
const NO_BROWSER: &str = "the browser is not configured";

/// Whether the operator configured the bots' browsers.
pub fn browser_configured() -> bool {
    browser::configured()
}

/// The start-up line about the bots' browsers, when `scopes` offer them.
pub fn browser_summary(scopes: u32) -> Option<&'static str> {
    (scopes & BROWSER != 0).then(|| {
        if browser::configured() {
            "browser on: the AI gets the browser tool only while the app grants this node browser"
        } else {
            "browser off: set CROFFLE_AGENT_BROWSER and CROFFLE_BROWSER_PROFILES to the absolute \
             paths of the agent-browser executable and the profile directory"
        }
    })
}

/// Closes the bots' browsers so they save their profiles. Call it once no
/// more requests arrive, before the process exits.
pub async fn close_browsers() {
    browser::close_all().await;
}

/// One JSON-RPC response and, for a successful screen or browser capture,
/// its image; file-read calls instead carry raw bytes in `image` for the
/// dedicated file-result frame.
pub struct Response {
    pub text: String,
    pub image: Vec<u8>,
    pub file: bool,
}

/// Answers one JSON-RPC request. `scopes` are the effective scopes;
/// `computer` is the local Computer Use checked at start.
pub async fn handle(
    root: &Root,
    scopes: u32,
    id: u64,
    request: &str,
    computer: &Computer,
) -> Response {
    respond(root, scopes, id, request, computer.driver()).await
}

/// Answers one JSON-RPC request with the `id` 1 for the default browser:
/// only browser commands and private form submissions exist here. The
/// caller limits the length of `request`.
pub async fn handle_browser(request: &[u8]) -> Response {
    const ID: u64 = 1;
    let answer = async {
        let message = serde_json::from_slice(request).map_err(|_| Fault::Parse)?;
        let (method, params) = envelope(ID, message)?;
        if method != "tools/call" {
            return Err(Fault::Method);
        }
        match tool(&params)? {
            ("browser", arguments) if request.len() <= 131_072 => browse(arguments, true).await,
            ("submit_secrets", arguments) => Ok(Answer::tool(
                browser::submit_secrets(arguments).await.map(str::to_owned),
            )),
            _ => Err(UNKNOWN_TOOL),
        }
    };
    encode(ID, answer.await)
}

/// Whether `request` is a viewer's look at a browser, which costs little but
/// time. Every such request is short, even with a proxy.
pub(crate) fn watches(request: &str) -> bool {
    request.len() <= 16 * 1024
        && serde_json::from_str::<Value>(request).is_ok_and(|request| {
            let params = &request["params"];
            let kind = params["arguments"]["action"]["type"].as_str();
            params["name"] == "browser" && matches!(kind, Some("watch" | "thumbnail"))
        })
}

async fn respond(
    root: &Root,
    scopes: u32,
    id: u64,
    request: &str,
    driver: Option<&Driver>,
) -> Response {
    encode(id, dispatch(root, scopes, id, request, driver).await)
}

fn encode(id: u64, answer: Result<Answer, Fault>) -> Response {
    let file = matches!(&answer, Ok(Answer::File(_)));
    let (text, image) = match answer {
        Ok(Answer::Value(result)) => (
            json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string(),
            Vec::new(),
        ),
        Ok(Answer::File(Ok((data, size)))) => (
            tool_result(id, &size.to_string(), false, MAX_TOOL_TEXT),
            data,
        ),
        Ok(Answer::File(Err(message))) => {
            (tool_result(id, message, true, MAX_TOOL_TEXT), Vec::new())
        }
        Ok(Answer::Tool {
            text,
            error,
            image,
            limit,
        }) => (tool_result(id, &text, error, limit), image),
        Err(fault) => {
            let (code, message) = fault.code();
            (
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
                    .to_string(),
                Vec::new(),
            )
        }
    };
    Response { text, image, file }
}

enum Answer {
    Value(Value),
    /// Raw file bytes and stable file size on the dedicated `file_result` frame.
    File(Result<(Vec<u8>, u64), &'static str>),
    /// Tool text; `image` is non-empty only for a successful capture.
    Tool {
        text: String,
        error: bool,
        image: Vec<u8>,
        /// Longer text is clipped. Text that was cut into pages to fit the
        /// response passes whole.
        limit: usize,
    },
}

impl Answer {
    fn tool(outcome: Result<String, &'static str>) -> Self {
        match outcome {
            Ok(text) => Self::text(Reply { text, error: false }),
            Err(message) => Self::failure(message),
        }
    }

    fn text(reply: Reply) -> Self {
        Self::Tool {
            text: reply.text,
            error: reply.error,
            image: Vec::new(),
            limit: MAX_TOOL_TEXT,
        }
    }

    fn failure(message: &'static str) -> Self {
        Self::text(Reply {
            text: message.to_owned(),
            error: true,
        })
    }

    /// The answer to `shell_poll`, with only as much of the end of the
    /// output as the response can hold: it is escaped twice there, which can
    /// make it seven times as long.
    fn polled(report: Report) -> Self {
        let Report {
            state,
            mut output,
            mut cut,
        } = report;
        loop {
            let mut answer = ended(state);
            answer["output"] = output.as_str().into();
            answer["cut"] = cut.into();
            let text = answer.to_string();
            if output.is_empty() || tool_result_len(&text) <= MAX_MESSAGE {
                return Self::Tool {
                    text,
                    error: false,
                    image: Vec::new(),
                    limit: MAX_MESSAGE,
                };
            }
            output.drain(..output.ceil_char_boundary(output.len().div_ceil(2)));
            cut = true;
        }
    }

    /// The answer to an observation. A successful one that is `imaged` must
    /// carry a valid image; any other and failed calls never carry one.
    fn observed(imaged: bool, reply: Reply, image: Vec<u8>) -> Self {
        if reply.error || !imaged {
            return Self::text(reply);
        }
        if image.len() > MAX_IMAGE || image_mime(&image).is_none() {
            return Self::failure("computer use backend returned no valid image");
        }
        Self::Tool {
            text: reply.text,
            error: false,
            image,
            limit: MAX_TOOL_TEXT,
        }
    }

    /// The answer to a successful browser action `kind`. `frame`,
    /// `screenshot`, and `thumbnail` must carry a valid image and `watch` may;
    /// no other action carries one.
    fn browsed(kind: &str, text: String, image: Vec<u8>) -> Self {
        if matches!(kind, "snapshot" | "read" | "observe") {
            return Self::Tool {
                text,
                error: false,
                image: Vec::new(),
                limit: MAX_MESSAGE,
            };
        }
        if !matches!(kind, "frame" | "screenshot" | "watch" | "thumbnail") {
            return Self::text(Reply { text, error: false });
        }
        if image_mime(&image).is_none() && !(kind == "watch" && image.is_empty()) {
            return Self::failure("the browser returned no valid image");
        }
        // The viewer parses its text, so it must not be clipped.
        let limit = if kind == "screenshot" {
            MAX_TOOL_TEXT
        } else if tool_result_len(&text) > MAX_MESSAGE {
            return Self::failure("the browser state is too large");
        } else {
            MAX_MESSAGE
        };
        Self::Tool {
            text,
            error: false,
            image,
            limit,
        }
    }
}

/// JSON-RPC protocol errors.
#[derive(Debug, PartialEq)]
pub(crate) enum Fault {
    Parse,
    Request(&'static str),
    Method,
    Params(&'static str),
}

const UNKNOWN_TOOL: Fault = Fault::Params("unknown tool");

impl Fault {
    fn code(&self) -> (i64, &'static str) {
        match self {
            Self::Parse => (-32700, "parse error"),
            Self::Request(message) => (-32600, message),
            Self::Method => (-32601, "method not found"),
            Self::Params(message) => (-32602, message),
        }
    }
}

async fn dispatch(
    root: &Root,
    scopes: u32,
    id: u64,
    request: &str,
    driver: Option<&Driver>,
) -> Result<Answer, Fault> {
    if request.len() > MAX_MESSAGE {
        return Err(Fault::Request("request too large"));
    }
    let message = serde_json::from_str(request).map_err(|_| Fault::Parse)?;
    let (method, params) = envelope(id, message)?;
    match method.as_str() {
        "initialize" => Ok(Answer::Value(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "croffle-node", "version": env!("CARGO_PKG_VERSION")},
        }))),
        "ping" => Ok(Answer::Value(json!({}))),
        "tools/list" => {
            let browser = scopes & BROWSER != 0 && browser::configured();
            Ok(Answer::Value(
                json!({"tools": tools(scopes, driver.is_some(), browser)}),
            ))
        }
        "tools/call" => call(root, scopes, &params, driver).await,
        _ => Err(Fault::Method),
    }
}

/// The method and parameters of the JSON-RPC request `message`, whose `id`
/// must be `id`.
pub(crate) fn envelope(id: u64, message: Value) -> Result<(String, Map<String, Value>), Fault> {
    let Value::Object(mut message) = message else {
        return Err(Fault::Request("request must be an object"));
    };
    if message
        .keys()
        .any(|key| !["jsonrpc", "id", "method", "params"].contains(&key.as_str()))
    {
        return Err(Fault::Request("unknown request member"));
    }
    if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(Fault::Request("jsonrpc must be \"2.0\""));
    }
    if message.get("id").and_then(Value::as_u64) != Some(id) {
        return Err(Fault::Request("id must equal the task id"));
    }
    let Some(Value::String(method)) = message.remove("method") else {
        return Err(Fault::Request("method must be a string"));
    };
    let params = match message.remove("params") {
        None => Map::new(),
        Some(Value::Object(params)) => params,
        Some(_) => return Err(Fault::Request("params must be an object")),
    };
    Ok((method, params))
}

/// Tool definitions allowed by `scopes` and the local backends.
fn tools(scopes: u32, computer_configured: bool, browser_configured: bool) -> Vec<Value> {
    let text = |name: &str| json!({"type": "string", "description": name});
    let object = |properties: Value, required: &[&str]| {
        json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        })
    };
    let mut tools = Vec::new();
    if scopes & SHELL != 0 {
        tools.push(json!({
            "name": "shell",
            "description": "Run a shell command in the node's root directory (10 s limit, 12 KiB output). Not a sandbox.",
            "inputSchema": object(json!({"command": text("Shell command")}), &["command"]),
        }));
        let id = json!({"type": "string", "pattern": "^[0-9a-f]{32}$", "description": "Name of the background command, random and used once"});
        tools.push(json!({
            "name": "shell_start",
            "description": "Start a shell command in the background in the node's root directory (8 at a time). Not a sandbox.",
            "inputSchema": object(
                json!({
                    "id": id,
                    "command": text("Shell command"),
                    "seconds": {"type": "integer", "minimum": 1, "maximum": MAX_RUN, "default": DEFAULT_RUN, "description": "Time after which it is killed"},
                }),
                &["id", "command"],
            ),
        }));
        tools.push(json!({
            "name": "shell_poll",
            "description": "Read the state and the latest output of a background command.",
            "inputSchema": object(
                json!({"id": id, "tail": {"type": "integer", "minimum": 0, "maximum": MAX_TOOL_TEXT}}),
                &["id", "tail"],
            ),
        }));
        tools.push(json!({
            "name": "shell_stop",
            "description": "Kill a background command.",
            "inputSchema": object(json!({"id": id}), &["id"]),
        }));
    }
    if scopes & FILES != 0 {
        tools.push(json!({
            "name": "discover_bot_import",
            "description": "Find bot import folders at or near the shared root.",
            "inputSchema": object(json!({}), &[]),
        }));
        tools.push(json!({
            "name": "discover_openmausbot",
            "description": "Find OpenMausBot bots to import, with their names.",
            "inputSchema": object(json!({}), &[]),
        }));
        tools.push(json!({
            "name": "list_bot_import",
            "description": "List recognized bot import sources in a relative directory.",
            "inputSchema": object(json!({
                "folder": text("Relative directory, or empty for the shared root"),
                "history": {"type": "boolean", "default": false}
            }), &["folder"]),
        }));
        tools.push(json!({
            "name": "read_bot_import_chunk",
            "description": "Read a recognized file from a hidden installation, or a listed Hermes preview with history enabled.",
            "inputSchema": object(json!({
                "folder": text("Hidden installation, or the original import folder for a snapshot"),
                "path": text("Path relative to the installation folder"),
                "history": {"type": "boolean"},
                "snapshot": {"type": "string", "pattern": "^[0-9a-f]{32}$", "description": "Preview token for state.db only"},
                "offset": {"type": "integer", "minimum": 0},
                "length": {"type": "integer", "minimum": 1, "maximum": 524288}
            }), &["folder", "path", "history", "offset", "length"]),
        }));
        tools.push(json!({
            "name": "read_file_chunk",
            "description": "Read a bounded raw byte chunk from a file by relative path.",
            "inputSchema": object(json!({
                "path": text("Relative path"),
                "offset": {"type": "integer", "minimum": 0},
                "length": {"type": "integer", "minimum": 1, "maximum": 524288}
            }), &["path", "offset", "length"]),
        }));
        tools.push(json!({
            "name": "read_file",
            "description": "Read a UTF-8 file (up to 12 KiB) by path relative to the node's root directory.",
            "inputSchema": object(json!({"path": text("Relative path")}), &["path"]),
        }));
        tools.push(json!({
            "name": "write_file",
            "description": "Write a UTF-8 file (up to 12 KiB) by path relative to the node's root directory.",
            "inputSchema": object(
                json!({"path": text("Relative path"), "content": text("File content")}),
                &["path", "content"],
            ),
        }));
    }
    if scopes & SCREEN != 0 && computer_configured {
        tools.push(json!({
            "name": "computer",
            "description": "Perform one input action through cua-driver, on the node's desktop or, with pid and window_id, in one window in the background.",
            "inputSchema": object(json!({"action": computer::schema()}), &["action"]),
        }));
        tools.push(json!({
            "name": "computer_observe",
            "description": "Look at the node's screen through cua-driver: a desktop screenshot, the window list, one window's accessibility tree with or without its screenshot, or a zoomed window region. Captures are at most 1280 px on the long edge.",
            "inputSchema": object(json!({"action": computer::observation_schema()}), &["action"]),
        }));
    }
    if scopes & BROWSER != 0 && browser_configured {
        tools.push(json!({
            "name": "browser",
            "description": "Use one bot's own persistent browser on this node.",
            "inputSchema": object(
                json!({
                    "bot_id": {"type": "integer", "minimum": 1},
                    "action": browser_schema(),
                }),
                &["bot_id", "action"],
            ),
        }));
    }
    tools
}

/// JSON Schema of the `browser` tool's `action` argument.
fn browser_schema() -> Value {
    use computer::variant;
    let string = json!({"type": "string"});
    let position = json!({"type": "integer", "minimum": 0});
    let phrase = json!({"type": "string", "minLength": 1, "maxLength": 500});
    let ms = json!({"type": "integer", "minimum": 1, "maximum": 15000});
    json!({
        "description": "One browser action. URLs are http or https without credentials; ref is an element reference such as @e1 from the latest snapshot; x and y are viewport pixels of the latest frame; delta is vertical pixels, negative for up. frame and screenshot return an image. snapshot and read answer one page, which ends with the offset of the next one if there is more. select takes an option's value or label. keys presses a key for each ASCII character at the focused element and inserts the others; type inserts all text without key events. wait takes exactly one of text, ref, ms, and load, for at most timeout_ms (default 10000); gone waits until the element is no longer visible. observe tells what the page shows after an action: only the changes when fresh, that is, when the caller has already seen this page.",
        "oneOf": [
            variant("open", json!({"url": string}), &["url"]),
            variant("resume", json!({"url": string}), &["url"]),
            variant("snapshot", json!({"offset": position}), &[]),
            variant("observe", json!({"fresh": {"type": "boolean"}}), &[]),
            variant("click", json!({"ref": string}), &["ref"]),
            variant("hover", json!({"ref": string}), &["ref"]),
            variant("check", json!({"ref": string}), &["ref"]),
            variant("uncheck", json!({"ref": string}), &["ref"]),
            variant("select", json!({"ref": string, "value": string}), &["ref", "value"]),
            variant("fill", json!({"ref": string, "text": string}), &["ref", "text"]),
            variant("press", json!({"key": string}), &["key"]),
            variant("keys", json!({"text": phrase}), &["text"]),
            variant("wait", json!({"text": phrase, "timeout_ms": ms}), &["text"]),
            variant("wait", json!({"ref": string, "gone": {"type": "boolean"}, "timeout_ms": ms}), &["ref"]),
            variant("wait", json!({"load": {"enum": ["load", "networkidle"]}, "timeout_ms": ms}), &["load"]),
            variant("wait", json!({"ms": ms}), &["ms"]),
            variant("scroll", json!({"delta": {"type": "integer"}}), &["delta"]),
            variant("read", json!({"offset": position}), &[]),
            variant("screenshot", json!({}), &[]),
            variant("tabs", json!({}), &[]),
            variant("tab", json!({"index": position}), &["index"]),
            variant("new_tab", json!({"url": string}), &["url"]),
            variant("close_tab", json!({}), &[]),
            variant("back", json!({}), &[]),
            variant("forward", json!({}), &[]),
            variant("reload", json!({}), &[]),
            variant("frame", json!({}), &[]),
            variant("pointer", json!({"x": position, "y": position}), &["x", "y"]),
            variant("type", json!({"text": string}), &["text"]),
        ],
    })
}

/// The name and arguments in the parameters of a `tools/call`.
fn tool(params: &Map<String, Value>) -> Result<(&str, &Map<String, Value>), Fault> {
    if params
        .keys()
        .any(|key| !["name", "arguments", "_meta"].contains(&key.as_str()))
    {
        return Err(Fault::Params("unknown params member"));
    }
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or(Fault::Params("params.name must be a string"))?;
    match params.get("arguments") {
        Some(Value::Object(arguments)) => Ok((name, arguments)),
        _ => Err(Fault::Params("params.arguments must be an object")),
    }
}

async fn call(
    root: &Root,
    scopes: u32,
    params: &Map<String, Value>,
    driver: Option<&Driver>,
) -> Result<Answer, Fault> {
    let (name, arguments) = tool(params)?;
    let (scope, denied) = match name {
        "shell" | "shell_private" | "shell_start" | "shell_start_private" | "shell_poll" => {
            (SHELL, "shell scope is not granted on this node")
        }
        // Whoever may no longer use the shell can still end what it started.
        "shell_stop" => (0, ""),
        "read_file"
        | "read_bot_import_chunk"
        | "read_file_chunk"
        | "write_file"
        | "list_bot_import"
        | "discover_bot_import"
        | "discover_openmausbot" => (FILES, "files scope is not granted on this node"),
        "computer" | "computer_observe" => (SCREEN, "screen scope is not granted on this node"),
        "browser" => (BROWSER, "browser scope is not granted on this node"),
        _ => return Err(UNKNOWN_TOOL),
    };
    if scopes & scope != scope {
        return Ok(Answer::failure(denied));
    }
    match name {
        "shell" => {
            let [command] = strings(arguments, ["command"])?;
            Ok(Answer::tool(crate::ops::run(root, command).await))
        }
        "shell_private" => {
            let (argv, masks) = private_arguments(arguments, false)?;
            Ok(Answer::tool(
                crate::ops::run_private(root, &argv, &masks).await,
            ))
        }
        "shell_start_private" => {
            let (argv, masks) = private_arguments(arguments, true)?;
            let id = arguments
                .get("id")
                .and_then(Value::as_str)
                .ok_or(Fault::Params("id must be a string"))?;
            let limit = command_limit(arguments)?;
            let started = crate::ops::start_private(root, id, &argv, &masks, limit).await;
            Ok(Answer::tool(
                started.map(|()| ended(State::Running).to_string()),
            ))
        }
        "shell_start" => {
            let (id, command, limit) = start_arguments(arguments)?;
            let started = crate::ops::start(root, id, command, limit).await;
            Ok(Answer::tool(
                started.map(|()| ended(State::Running).to_string()),
            ))
        }
        "shell_poll" => {
            let (id, tail) = poll_arguments(arguments)?;
            Ok(match crate::ops::poll(root, id, tail) {
                Ok(report) => Answer::polled(report),
                Err(message) => Answer::failure(message),
            })
        }
        "shell_stop" => {
            let [id] = strings(arguments, ["id"])?;
            let stopped = crate::ops::stop(root, id).await;
            Ok(Answer::tool(stopped.map(|state| ended(state).to_string())))
        }
        "read_file" => {
            let [path] = strings(arguments, ["path"])?;
            Ok(Answer::tool(crate::ops::read(root, path).await))
        }
        "discover_bot_import" => {
            if !arguments.is_empty() {
                return Err(Fault::Params("invalid bot import arguments"));
            }
            Ok(Answer::File(crate::ops::discover_bot_import(root).await))
        }
        "discover_openmausbot" => {
            if !arguments.is_empty() {
                return Err(Fault::Params("invalid bot import arguments"));
            }
            Ok(Answer::File(crate::ops::discover_openmausbot(root).await))
        }
        "list_bot_import" => {
            if arguments
                .keys()
                .any(|key| !matches!(key.as_str(), "folder" | "history"))
            {
                return Err(Fault::Params("invalid bot import arguments"));
            }
            let folder = arguments
                .get("folder")
                .and_then(Value::as_str)
                .ok_or(Fault::Params("invalid bot import folder"))?;
            let history = match arguments.get("history") {
                Some(Value::Bool(enabled)) => *enabled,
                None => false,
                _ => return Err(Fault::Params("invalid bot import history option")),
            };
            Ok(Answer::File(
                crate::ops::list_bot_import(root, folder, history).await,
            ))
        }
        "read_file_chunk" | "read_bot_import_chunk" => {
            let import = name == "read_bot_import_chunk";
            let snapshot = match arguments.get("snapshot") {
                None => None,
                Some(Value::String(token))
                    if import
                        && token.len() == 32
                        && token
                            .bytes()
                            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
                {
                    Some(token.as_str())
                }
                _ => return Err(Fault::Params("invalid bot import snapshot")),
            };
            if arguments.len()
                != if import {
                    5 + usize::from(snapshot.is_some())
                } else {
                    3
                }
            {
                return Err(Fault::Params("invalid file range"));
            }
            let path = arguments
                .get("path")
                .and_then(Value::as_str)
                .ok_or(Fault::Params("invalid file path"))?;
            let offset = arguments
                .get("offset")
                .and_then(Value::as_u64)
                .ok_or(Fault::Params("invalid file offset"))?;
            let length = arguments
                .get("length")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| (1..=512 * 1024).contains(n))
                .ok_or(Fault::Params("invalid file length"))?;
            let bytes = if import {
                let folder = arguments
                    .get("folder")
                    .and_then(Value::as_str)
                    .ok_or(Fault::Params("invalid bot import folder"))?;
                let history = arguments
                    .get("history")
                    .and_then(Value::as_bool)
                    .ok_or(Fault::Params("invalid bot import history option"))?;
                crate::ops::read_bot_import_chunk(
                    root, folder, path, history, snapshot, offset, length,
                )
                .await
            } else {
                crate::ops::read_bytes(root, path, offset, length).await
            };
            Ok(Answer::File(bytes))
        }
        "write_file" => {
            let [path, content] = strings(arguments, ["path", "content"])?;
            Ok(Answer::tool(crate::ops::write(root, path, content).await))
        }
        "computer" => {
            let action = computer::parse(action(arguments)?).map_err(Fault::Params)?;
            let Some(driver) = driver else {
                return Ok(Answer::failure(NOT_CONFIGURED));
            };
            Ok(match driver.call(action.tool, action.arguments).await {
                Ok(reply) => Answer::text(reply),
                Err(message) => Answer::failure(message),
            })
        }
        "browser" => browse(arguments, false).await,
        _ => {
            let action = computer::parse_observation(action(arguments)?).map_err(Fault::Params)?;
            let Some(driver) = driver else {
                return Ok(Answer::failure(NOT_CONFIGURED));
            };
            let imaged = cua::imaged(action.tool, &action.arguments);
            Ok(match driver.observe(action.tool, action.arguments).await {
                Ok((reply, image)) => Answer::observed(imaged, reply, image),
                Err(message) => Answer::failure(message),
            })
        }
    }
}

/// Runs one call of the browser tool.
async fn browse(arguments: &Map<String, Value>, default_browser: bool) -> Result<Answer, Fault> {
    let (bot_id, action, proxy) = browser_arguments(arguments)?;
    let (kind, _) = computer::kind(action).map_err(Fault::Params)?;
    if !browser::configured() {
        return Ok(Answer::failure(NO_BROWSER));
    }
    let done = browser::run(bot_id, action, proxy, default_browser).await;
    Ok(match done {
        Ok((text, image)) => Answer::browsed(kind, text, image),
        Err(message) => Answer::failure(message),
    })
}

/// The only argument of the computer tools: `action`.
fn action(arguments: &Map<String, Value>) -> Result<&Value, Fault> {
    if arguments.keys().any(|key| key != "action") {
        return Err(Fault::Params("unknown argument"));
    }
    arguments
        .get("action")
        .ok_or(Fault::Params("missing argument"))
}

/// The arguments of the browser tool: a positive `bot_id`, `action`, and the
/// bot's `proxy` if it has one.
fn browser_arguments(
    arguments: &Map<String, Value>,
) -> Result<(i64, &Value, Option<&Value>), Fault> {
    if arguments
        .keys()
        .any(|key| !["bot_id", "action", "proxy"].contains(&key.as_str()))
    {
        return Err(Fault::Params("unknown argument"));
    }
    let bot_id = arguments
        .get("bot_id")
        .and_then(Value::as_i64)
        .filter(|id| *id > 0)
        .ok_or(Fault::Params("bot_id must be a positive integer"))?;
    let action = arguments
        .get("action")
        .ok_or(Fault::Params("missing argument"))?;
    Ok((bot_id, action, arguments.get("proxy")))
}

/// The arguments of `shell_start`: `id`, `command`, and optionally `seconds`.
fn start_arguments(arguments: &Map<String, Value>) -> Result<(&str, &str, Duration), Fault> {
    let known = |key: &String| matches!(key.as_str(), "id" | "command" | "seconds");
    if !arguments.keys().all(known) {
        return Err(Fault::Params("unknown argument"));
    }
    let string = |name| {
        arguments
            .get(name)
            .and_then(Value::as_str)
            .ok_or(Fault::Params("id and command must be strings"))
    };
    Ok((string("id")?, string("command")?, command_limit(arguments)?))
}

/// Direct-program arguments for engine-only private calls. Parse errors are
/// fixed text: neither malformed values nor masks may appear in a response.
fn private_arguments(
    arguments: &Map<String, Value>,
    background: bool,
) -> Result<(Vec<&str>, Vec<&str>), Fault> {
    if arguments.keys().any(|key| {
        !matches!(key.as_str(), "argv" | "masks")
            && !(background && matches!(key.as_str(), "id" | "seconds"))
    }) {
        return Err(Fault::Params("unknown argument"));
    }
    let array = |name| {
        arguments
            .get(name)
            .and_then(Value::as_array)
            .ok_or(Fault::Params("argv and masks must be string arrays"))?
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .ok_or(Fault::Params("argv and masks must be string arrays"))
            })
            .collect::<Result<Vec<_>, _>>()
    };
    Ok((array("argv")?, array("masks")?))
}

fn command_limit(arguments: &Map<String, Value>) -> Result<Duration, Fault> {
    let seconds = match arguments.get("seconds") {
        None => DEFAULT_RUN,
        Some(seconds) => seconds
            .as_u64()
            .filter(|seconds| (1..=MAX_RUN).contains(seconds))
            .ok_or(Fault::Params("seconds must be 1 to 604800"))?,
    };
    Ok(Duration::from_secs(seconds))
}

/// The arguments of `shell_poll`: `id` and `tail`.
fn poll_arguments(arguments: &Map<String, Value>) -> Result<(&str, usize), Fault> {
    if arguments.len() != 2 {
        return Err(Fault::Params("expected exactly id and tail"));
    }
    let id = arguments
        .get("id")
        .and_then(Value::as_str)
        .ok_or(Fault::Params("id must be a string"))?;
    let tail = arguments
        .get("tail")
        .and_then(Value::as_u64)
        .and_then(|tail| usize::try_from(tail).ok())
        .filter(|tail| *tail <= MAX_TOOL_TEXT)
        .ok_or(Fault::Params("tail must be 0 to 12288"))?;
    Ok((id, tail))
}

/// How far a background command got, without its output.
fn ended(state: State) -> Value {
    match state {
        State::Running => json!({"state": "running"}),
        State::Stopped => json!({"state": "stopped"}),
        State::TimedOut => json!({"state": "timed_out"}),
        State::Ended(status) => match status.code() {
            Some(code) => json!({"state": "exited", "code": code}),
            None => json!({"state": "signaled", "signal": signal(status)}),
        },
    }
}

#[cfg(unix)]
fn signal(status: std::process::ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    status.signal()
}

#[cfg(not(unix))]
fn signal(_: std::process::ExitStatus) -> Option<i32> {
    None
}

/// Extracts exactly the named string arguments, rejecting any other member.
fn strings<'a, const N: usize>(
    arguments: &'a Map<String, Value>,
    names: [&str; N],
) -> Result<[&'a str; N], Fault> {
    if arguments.keys().any(|key| !names.contains(&key.as_str())) {
        return Err(Fault::Params("unknown argument"));
    }
    let mut values = [""; N];
    for (value, name) in values.iter_mut().zip(names) {
        *value = arguments
            .get(name)
            .and_then(Value::as_str)
            .ok_or(Fault::Params("arguments must be strings"))?;
    }
    Ok(values)
}

/// Most bytes [`tool_result`] takes for the whole of `text`.
fn tool_result_len(text: &str) -> usize {
    /// Everything but the text, with the longest ID.
    const ENVELOPE: usize = 128;
    ENVELOPE + Value::from(text).to_string().len()
}

/// Serializes a `tools/call` result whose text fits `limit` and the response.
fn tool_result(id: u64, text: &str, error: bool, mut limit: usize) -> String {
    loop {
        let response = json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {"content": [{"type": "text", "text": clip(text, limit)}], "isError": error},
        })
        .to_string();
        // Escaping can grow text up to six times; shrink until it fits.
        if response.len() <= MAX_MESSAGE || limit == 0 {
            return response;
        }
        limit /= 2;
    }
}

/// `text` cut to at most `limit` bytes on a character boundary, marked when cut.
fn clip(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut end = limit.saturating_sub(TRUNCATED.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{TRUNCATED}", &text[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::wire::ALL;

    fn root() -> Root {
        Root::new(".")
    }

    #[tokio::test]
    async fn private_forms_are_not_node_tools_even_with_all_scopes() {
        let request = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "submit_secrets", "arguments": {
                "bot_id": 1, "origin": "http://example.com", "inputs": [["id", "private-example"]]
            }}
        });
        let refused = ask(ALL, request.clone(), None).await;
        assert_eq!(refused["error"]["code"], -32602);
        let answer = handle_browser(request.to_string().as_bytes()).await;
        assert_eq!(parse(&answer.text)["result"]["isError"], true);
        assert!(answer.image.is_empty() && !answer.text.contains("private-example"));
    }

    async fn ask(scopes: u32, request: Value, driver: Option<&Driver>) -> Value {
        let id = request["id"].as_u64().unwrap_or(7);
        let response = respond(&root(), scopes, id, &request.to_string(), driver).await;
        assert!(response.image.is_empty());
        parse(&response.text)
    }

    fn parse(text: &str) -> Value {
        assert!(text.len() <= MAX_MESSAGE);
        serde_json::from_str(text).unwrap_or(Value::Null)
    }

    /// A 1x1 PNG with a valid header and trailer.
    fn png() -> Vec<u8> {
        let mut png =
            b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89"
                .to_vec();
        png.extend_from_slice(b"\0\0\0\0IEND\xae\x42\x60\x82");
        png
    }

    fn reply(text: &str, error: bool) -> Reply {
        Reply {
            text: text.to_owned(),
            error,
        }
    }

    fn tool_answer(answer: Answer) -> (String, bool, Vec<u8>) {
        match answer {
            Answer::Tool {
                text, error, image, ..
            } => (text, error, image),
            Answer::File(_) => panic!("not a tool answer"),
            Answer::Value(_) => panic!("not a tool answer"),
        }
    }

    fn tools_call(name: &str, arguments: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": {"name": name, "arguments": arguments}})
    }

    fn names(response: &Value) -> Vec<&str> {
        response["result"]["tools"]
            .as_array()
            .map(|tools| {
                tools
                    .iter()
                    .filter_map(|tool| tool["name"].as_str())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn handle_can_run_on_a_spawned_task() {
        fn send<T: Send>(_future: T) {}
        send(handle(&root(), 0, 1, "", &Computer::new(0, None)));
    }

    /// The computer tools are advertised exactly when the start-up check
    /// accepted the driver, whatever the effective scopes claim.
    #[cfg(unix)]
    #[tokio::test]
    async fn only_a_checked_driver_is_advertised() {
        use super::cua::tests::fake::Fake;
        let request = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/list"}).to_string();
        let list = request.as_str();
        let advertised = |computer: Computer| async move {
            let response = handle(&root(), SCREEN, 7, list, &computer).await;
            names(&parse(&response.text))
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let fake = Fake::answering("{}");
        assert_eq!(
            advertised(fake.computer()).await,
            ["computer", "computer_observe"]
        );
        let missing = std::env::temp_dir().join("croffle-no-such-cua-driver");
        let values: [Option<std::ffi::OsString>; 4] = [
            None,
            Some("".into()),
            Some("cua-driver".into()),
            Some(missing.into_os_string()),
        ];
        for value in values {
            assert!(
                advertised(Computer::new(SCREEN, value.clone()))
                    .await
                    .is_empty(),
                "{value:?}"
            );
        }
        // A driver checked under local scopes without screen stays off.
        assert!(
            advertised(Computer::new(SHELL, Some(fake.program().into_os_string())))
                .await
                .is_empty()
        );
    }

    #[tokio::test]
    async fn initialize_reports_the_protocol_and_tools_capability() {
        let response = ask(
            0,
            json!({"jsonrpc": "2.0", "id": 3, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": {"name": "engine", "version": "0"}}}),
            None,
        )
        .await;
        assert_eq!(response["id"], 3);
        assert_eq!(response["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert!(response["result"]["capabilities"]["tools"].is_object());
        let ping = ask(
            0,
            json!({"jsonrpc": "2.0", "id": 4, "method": "ping"}),
            None,
        )
        .await;
        assert_eq!(ping, json!({"jsonrpc": "2.0", "id": 4, "result": {}}));
    }

    #[tokio::test]
    async fn import_snapshot_requires_files_and_an_exact_token_and_cannot_be_a_raw_read() {
        let request = |snapshot: Value| {
            json!({
                "jsonrpc": "2.0", "id": 7, "method": "tools/call",
                "params": {"name":"read_bot_import_chunk", "arguments": {
                    "folder": "Exports/Hermes", "history": true, "path": "state.db",
                    "offset": 0, "length": 1, "snapshot": snapshot
                }}
            })
        };
        let token = "ab".repeat(16);
        let call = request(json!(token));
        let denied = ask(0, call.clone(), None).await;
        assert_eq!(
            denied["result"]["content"][0]["text"],
            "files scope is not granted on this node"
        );
        let expired = ask(FILES, call, None).await;
        assert_eq!(
            expired["result"]["content"][0]["text"],
            "Hermes preview expired"
        );
        for malformed in [
            Value::Null,
            json!(23),
            json!("abc"),
            json!(token.to_uppercase()),
            json!("z".repeat(32)),
        ] {
            let answer = ask(FILES, request(malformed), None).await;
            assert_eq!(answer["error"]["code"], -32602);
        }
        let raw = json!({
            "jsonrpc":"2.0", "id":7, "method":"tools/call",
            "params":{"name":"read_file_chunk", "arguments":{
                "path":"state.db", "snapshot":token, "offset":0, "length":1
            }}
        });
        assert_eq!(ask(FILES, raw, None).await["error"]["code"], -32602);
    }

    #[tokio::test]
    async fn private_commands_need_shell_scope_before_parsing_or_execution() {
        for name in ["shell_private", "shell_start_private"] {
            let denied = ask(
                FILES | SCREEN | BROWSER,
                tools_call(name, json!({"argv": ["fake-private-program"], "masks": []})),
                None,
            )
            .await;
            assert_eq!(
                denied["result"]["content"][0]["text"],
                "shell scope is not granted on this node"
            );
            assert_eq!(denied["result"]["isError"], true);
        }
    }

    #[tokio::test]
    async fn private_arguments_fail_closed_without_echoing_values() {
        for (name, arguments) in [
            (
                "shell_private",
                json!({"command": "fake-sensitive-value", "masks": []}),
            ),
            ("shell_private", json!({"argv": ["fake-sensitive-value"]})),
            (
                "shell_private",
                json!({"argv": "fake-sensitive-value", "masks": []}),
            ),
            (
                "shell_private",
                json!({"argv": [1], "masks": ["fake-sensitive-value"]}),
            ),
            (
                "shell_private",
                json!({"argv": [], "masks": ["fake-sensitive-value"]}),
            ),
            (
                "shell_private",
                json!({"argv": ["fake-sensitive-value"], "masks": [""]}),
            ),
            (
                "shell_private",
                json!({"argv": ["fake-sensitive-value"], "masks": [], "seconds": 1}),
            ),
            (
                "shell_start_private",
                json!({"id": 1, "argv": ["fake-sensitive-value"], "masks": []}),
            ),
            (
                "shell_start_private",
                json!({"id": "a".repeat(32), "argv": ["fake-sensitive-value"], "masks": [], "seconds": 0}),
            ),
            (
                "shell_start_private",
                json!({"id": "a".repeat(32), "command": "fake-sensitive-value", "masks": []}),
            ),
        ] {
            let response = ask(SHELL, tools_call(name, arguments), None).await;
            assert!(
                response["error"].is_object() || response["result"]["isError"] == true,
                "{response}"
            );
            assert!(!response.to_string().contains("fake-sensitive-value"));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn private_foreground_rpc_retains_useful_masked_output() {
        let response = ask(
            SHELL,
            tools_call(
                "shell_private",
                json!({
                    "argv": ["/usr/bin/printf", "accepted %s\\n", "synthetic-private-echo"],
                    "masks": ["synthetic-private-echo"]
                }),
            ),
            None,
        )
        .await;
        assert_eq!(response["result"]["isError"], false);
        assert_eq!(
            response["result"]["content"][0]["text"],
            "accepted [redacted]\n[exit status 0]"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn private_background_rpc_polls_masked_output_and_stops_without_scope() {
        let dir = tempfile::tempdir().expect("root");
        let root = Root::new(dir.path());
        let id = "ab".repeat(16);
        let request = |name: &str, arguments| tools_call(name, arguments).to_string();
        let start = request(
            "shell_start_private",
            json!({
                "id": id,
                "argv": [
                    "/bin/sh", "-c", "printf 'ready %s\\n' \"$1\"; sleep 60",
                    "test", "synthetic-private-echo"
                ],
                "masks": ["synthetic-private-echo"],
                "seconds": 60
            }),
        );
        let started = parse(&respond(&root, SHELL, 7, &start, None).await.text);
        assert_eq!(started["result"]["isError"], false, "{started}");
        let poll = request("shell_poll", json!({"id": id, "tail": 100}));
        let started_at = tokio::time::Instant::now();
        loop {
            let response = parse(&respond(&root, SHELL, 7, &poll, None).await.text);
            assert!(!response.to_string().contains("synthetic-private-echo"));
            let report: Value = serde_json::from_str(
                response["result"]["content"][0]["text"]
                    .as_str()
                    .expect("report"),
            )
            .expect("report JSON");
            if report["output"] == "ready [redacted]\n" {
                assert_eq!(report["state"], "running");
                break;
            }
            assert!(
                started_at.elapsed() < Duration::from_secs(5),
                "missing output"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let denied = parse(&respond(&root, 0, 7, &poll, None).await.text);
        assert_eq!(denied["result"]["isError"], true);
        let stop = request("shell_stop", json!({"id": id}));
        let stopped = parse(&respond(&root, 0, 7, &stop, None).await.text);
        assert_eq!(stopped["result"]["isError"], false, "{stopped}");
        let response = parse(&respond(&root, SHELL, 7, &poll, None).await.text);
        let report: Value = serde_json::from_str(
            response["result"]["content"][0]["text"]
                .as_str()
                .expect("report"),
        )
        .expect("report JSON");
        assert_eq!(report["state"], "stopped");
        assert_eq!(report["output"], "ready [redacted]\n");
        crate::ops::close(&root).await;
    }

    #[tokio::test]
    async fn tools_list_follows_scopes_and_backend() {
        let list = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/list"});
        assert!(names(&ask(0, list.clone(), None).await).is_empty());
        assert_eq!(
            names(&ask(SHELL, list.clone(), None).await),
            ["shell", "shell_start", "shell_poll", "shell_stop"]
        );
        assert_eq!(
            names(&ask(FILES, list.clone(), None).await),
            [
                "discover_bot_import",
                "discover_openmausbot",
                "list_bot_import",
                "read_bot_import_chunk",
                "read_file_chunk",
                "read_file",
                "write_file"
            ]
        );
        // Whether `browser` is listed depends on this machine's operator
        // settings; the next test covers it without them.
        let scopes = ALL & !BROWSER;
        assert_eq!(
            names(&ask(scopes, list.clone(), None).await),
            [
                "shell",
                "shell_start",
                "shell_poll",
                "shell_stop",
                "discover_bot_import",
                "discover_openmausbot",
                "list_bot_import",
                "read_bot_import_chunk",
                "read_file_chunk",
                "read_file",
                "write_file"
            ]
        );
        let driver = Driver::new("/nonexistent/cua-driver".into(), std::time::Duration::ZERO);
        assert_eq!(
            names(&ask(scopes, list.clone(), Some(&driver)).await),
            [
                "shell",
                "shell_start",
                "shell_poll",
                "shell_stop",
                "discover_bot_import",
                "discover_openmausbot",
                "list_bot_import",
                "read_bot_import_chunk",
                "read_file_chunk",
                "read_file",
                "write_file",
                "computer",
                "computer_observe"
            ]
        );
        assert_eq!(
            names(&ask(SCREEN | FILES, list.clone(), Some(&driver)).await),
            [
                "discover_bot_import",
                "discover_openmausbot",
                "list_bot_import",
                "read_bot_import_chunk",
                "read_file_chunk",
                "read_file",
                "write_file",
                "computer",
                "computer_observe"
            ]
        );
        assert_eq!(
            names(&ask(SHELL | FILES, list.clone(), Some(&driver)).await),
            [
                "shell",
                "shell_start",
                "shell_poll",
                "shell_stop",
                "discover_bot_import",
                "discover_openmausbot",
                "list_bot_import",
                "read_bot_import_chunk",
                "read_file_chunk",
                "read_file",
                "write_file"
            ]
        );
        assert!(names(&ask(SCREEN, list, None).await).is_empty());
    }

    #[test]
    fn the_browser_needs_its_scope_and_backend() {
        let files = [
            "shell",
            "shell_start",
            "shell_poll",
            "shell_stop",
            "discover_bot_import",
            "discover_openmausbot",
            "list_bot_import",
            "read_bot_import_chunk",
            "read_file_chunk",
            "read_file",
            "write_file",
        ];
        let screen = ["computer", "computer_observe"];
        for (scopes, computer, browser, expected) in [
            (BROWSER, false, true, vec!["browser"]),
            (BROWSER, true, false, vec![]),
            (ALL, false, false, files.to_vec()),
            (ALL, true, false, [&files[..], &screen].concat()),
            (ALL, false, true, [&files[..], &["browser"]].concat()),
            (
                ALL,
                true,
                true,
                [&files[..], &screen, &["browser"]].concat(),
            ),
            (ALL & !BROWSER, true, true, [&files[..], &screen].concat()),
        ] {
            let listed = json!({"result": {"tools": tools(scopes, computer, browser)}});
            assert_eq!(names(&listed), expected, "{scopes} {computer} {browser}");
        }
    }

    #[test]
    fn a_live_view_is_known_by_its_request_and_never_offered() {
        let call = |name: &str, kind: &str| {
            let action = json!({"type": kind, "seen": "1.2.3"});
            tools_call(name, json!({"bot_id": 1, "action": action})).to_string()
        };
        assert!(watches(&call("browser", "watch")));
        assert!(watches(&call("browser", "thumbnail")));
        let proxy =
            json!({"server": "http://proxy.example.com:8080", "password": "\"".repeat(1024)});
        let arguments = json!({"bot_id": 1, "action": {"type": "watch"}, "proxy": proxy});
        assert!(watches(&tools_call("browser", arguments).to_string()));
        for other in [
            call("browser", "frame"),
            call("computer", "watch"),
            "watch".to_owned(),
            json!({"text": call("browser", "watch")}).to_string(),
        ] {
            assert!(!watches(&other), "{other}");
        }
        let kinds = browser_schema()["oneOf"].to_string();
        assert!(kinds.contains("\"open\"") && !kinds.contains("\"watch\""));
        assert!(!kinds.contains("\"thumbnail\"") && !kinds.contains("\"tab\":{"));
    }

    #[test]
    fn only_browser_captures_carry_a_valid_image() {
        let browsed =
            |kind, text: &str, image| tool_answer(Answer::browsed(kind, text.to_owned(), image));
        for kind in ["frame", "screenshot", "thumbnail"] {
            assert_eq!(
                browsed(kind, "{}", png()),
                ("{}".to_owned(), false, png()),
                "{kind}"
            );
            for image in [Vec::new(), b"GIF89a".to_vec(), vec![0; MAX_IMAGE + 1]] {
                let (_, error, image) = browsed(kind, "{}", image);
                assert!(error && image.is_empty(), "{kind}");
            }
        }
        assert_eq!(
            browsed("read", "page", png()),
            ("page".to_owned(), false, Vec::new())
        );
        // Pages were cut to fit already; anything else is still clipped.
        let long = "x".repeat(20 * 1024);
        for (kind, whole) in [
            ("snapshot", true),
            ("read", true),
            ("observe", true),
            ("tabs", false),
        ] {
            let answer = Answer::browsed(kind, long.clone(), Vec::new());
            let sent = parse(&encode(1, Ok(answer)).text);
            let text = sent["result"]["content"][0]["text"].as_str();
            assert_eq!(text == Some(long.as_str()), whole, "{kind}");
        }
        assert_eq!(
            browsed("watch", "{}", png()),
            ("{}".to_owned(), false, png())
        );
        assert_eq!(
            browsed("watch", "{}", Vec::new()),
            ("{}".to_owned(), false, Vec::new())
        );
        assert!(browsed("watch", "{}", b"GIF89a".to_vec()).1);
        // A frame's JSON is refused rather than clipped into invalid JSON.
        let tabs = "x".repeat(2 * MAX_TOOL_TEXT);
        assert_eq!(browsed("watch", &tabs, png()).0, tabs);
        let (_, error, image) = browsed("frame", &"\"".repeat(MAX_MESSAGE / 2), png());
        assert!(error && image.is_empty());
    }

    #[tokio::test]
    async fn computer_observe_advertises_only_the_canonical_actions() {
        let driver = Driver::new("/nonexistent/cua-driver".into(), std::time::Duration::ZERO);
        let list = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/list"});
        let response = ask(SCREEN, list, Some(&driver)).await;
        let tool = response["result"]["tools"]
            .as_array()
            .and_then(|tools| tools.iter().find(|tool| tool["name"] == "computer_observe"))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(tool["inputSchema"]["required"], json!(["action"]));
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        let action = &tool["inputSchema"]["properties"]["action"]["oneOf"];
        let kinds: Vec<&str> = action
            .as_array()
            .map(|variants| {
                variants
                    .iter()
                    .filter_map(|variant| variant["properties"]["type"]["const"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            kinds,
            ["screenshot", "list_windows", "get_window_state", "zoom"]
        );
    }

    #[tokio::test]
    async fn file_tools_round_trip_through_ops() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        let write = tools_call(
            "write_file",
            json!({"path": "note.txt", "content": "hello"}),
        );
        let written = respond(&root, FILES, 7, &write.to_string(), None).await;
        let read = tools_call("read_file", json!({"path": "note.txt"}));
        let read = respond(&root, FILES, 7, &read.to_string(), None).await;
        assert!(written.image.is_empty() && read.image.is_empty());
        let written = parse(&written.text);
        let read = parse(&read.text);
        assert_eq!(written["result"]["isError"], false);
        assert_eq!(
            read["result"],
            json!({"content": [{"type": "text", "text": "hello"}], "isError": false})
        );
    }

    /// The text of the tool answer to `name` and whether it is an error.
    async fn tool_text(root: &Root, scopes: u32, name: &str, arguments: Value) -> (String, bool) {
        let request = tools_call(name, arguments).to_string();
        let answer = parse(&respond(root, scopes, 7, &request, None).await.text);
        let result = &answer["result"];
        (
            result["content"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            result["isError"] == true,
        )
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_background_command_is_started_polled_and_stopped() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        let id = "0123456789abcdef0123456789abcdef";
        let start = json!({"id": id, "command": "printf 'a\\033b\\n'; sleep 60"});
        let denied = tool_text(&root, FILES, "shell_start", start.clone()).await;
        assert_eq!(
            denied,
            ("shell scope is not granted on this node".to_owned(), true)
        );
        let stop = || tool_text(&root, 0, "shell_stop", json!({"id": id}));
        assert_eq!(stop().await, ("no such command".to_owned(), true));

        let started = tool_text(&root, SHELL, "shell_start", start).await;
        assert_eq!(started, (r#"{"state":"running"}"#.to_owned(), false));
        let poll = json!({"id": id, "tail": 100});
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let (text, error) = tool_text(&root, SHELL, "shell_poll", poll.clone()).await;
            assert!(!error, "{text}");
            if parse(&text) == json!({"state": "running", "output": "a\u{1b}b\n", "cut": false}) {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "{text}");
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        // Its output needs the scope; ending it does not.
        assert!(tool_text(&root, FILES, "shell_poll", poll).await.1);
        assert_eq!(stop().await, (r#"{"state":"stopped"}"#.to_owned(), false));

        for arguments in [
            json!({"id": id}),
            json!({"id": id, "tail": 12 * 1024 + 1}),
            json!({"id": id, "tail": -1}),
            json!({"id": id, "tail": 1, "extra": 1}),
        ] {
            let request = tools_call("shell_poll", arguments);
            assert_eq!(ask(SHELL, request, None).await["error"]["code"], -32602);
        }
    }

    /// Hours pass at once on a paused clock.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_background_command_runs_for_as_long_as_the_engine_says() {
        const MINUTE: Duration = Duration::from_secs(60);
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        let id = |n: usize| format!("{n:032x}");
        for seconds in [json!(0), json!(604_801), json!("60"), Value::Null] {
            let start = json!({"id": id(0), "command": "sleep 60", "seconds": seconds});
            let request = tools_call("shell_start", start);
            assert_eq!(ask(SHELL, request, None).await["error"]["code"], -32602);
        }
        // From an engine that knows no limit, for a day, and for 7 days.
        for (n, seconds) in [None, Some(86_400), Some(604_800)].into_iter().enumerate() {
            let mut start = json!({"id": id(n), "command": "sleep 60"});
            if let Some(seconds) = seconds {
                start["seconds"] = json!(seconds);
            }
            let started = tool_text(&root, SHELL, "shell_start", start).await;
            assert_eq!(started, (r#"{"state":"running"}"#.to_owned(), false));
        }

        tokio::time::pause();
        // The time of the last one begins once its task first runs.
        tokio::time::sleep(Duration::from_secs(1)).await;
        for (passed, n, state) in [
            (59 * MINUTE, 0, "running"),
            (MINUTE, 0, "timed_out"),
            (22 * 60 * MINUTE, 1, "running"),
            (60 * MINUTE, 1, "timed_out"),
            (143 * 60 * MINUTE, 2, "running"),
            (60 * MINUTE, 2, "timed_out"),
        ] {
            tokio::time::advance(passed).await;
            // More than a killed command gets to end.
            tokio::time::sleep(Duration::from_secs(5)).await;
            let poll = json!({"id": id(n), "tail": 0});
            let (text, _) = tool_text(&root, SHELL, "shell_poll", poll).await;
            assert_eq!(parse(&text)["state"], state, "{n} after {passed:?}");
        }
    }

    #[test]
    fn a_poll_answer_stays_whole_json_however_much_its_output_grows() {
        for (output, whole) in [
            ("a".repeat(MAX_TOOL_TEXT), true),
            ("\u{1}".repeat(MAX_TOOL_TEXT), false),
        ] {
            let answer = Answer::polled(Report {
                state: State::TimedOut,
                output: output.clone(),
                cut: false,
            });
            let sent = parse(&encode(u64::MAX, Ok(answer)).text);
            let text = sent["result"]["content"][0]["text"].as_str();
            let report = parse(text.expect("tool text"));
            assert_eq!(report["state"], "timed_out");
            let kept = report["output"].as_str().expect("output");
            assert!(!kept.is_empty() && output.ends_with(kept));
            assert_eq!((kept == output, report["cut"] == false), (whole, whole));
        }
    }

    #[tokio::test]
    async fn bot_import_discovery_takes_no_arguments_and_returns_only_folders() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        std::fs::write(root.join("history.json"), "private").expect("history");
        let request = tools_call("discover_bot_import", json!({}));
        let answer = respond(&root, FILES, 7, &request.to_string(), None).await;
        assert!(answer.file);
        assert_eq!(
            parse(&answer.text)["result"]["content"][0]["text"],
            answer.image.len().to_string()
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&answer.image).expect("discovery"),
            json!({"folders": [""], "truncated": false})
        );
        for args in [
            json!({"folder": ""}),
            json!({"history": true}),
            json!({"path": "history.json"}),
        ] {
            for tool in ["discover_bot_import", "discover_openmausbot"] {
                let request = tools_call(tool, args.clone());
                let failed = respond(&root, FILES, 7, &request.to_string(), None).await;
                assert!(failed.image.is_empty());
                assert_eq!(parse(&failed.text)["error"]["code"], -32602);
            }
        }
    }

    #[tokio::test]
    async fn bot_import_uses_file_frames_and_requires_explicit_history() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        std::fs::write(root.join("SOUL.md"), "hello").expect("soul");
        std::fs::write(root.join("history.json"), "[]").expect("history");
        let request = tools_call("list_bot_import", json!({"folder": ""}));
        let answer = respond(&root, FILES, 7, &request.to_string(), None).await;
        assert!(answer.file);
        assert_eq!(
            parse(&answer.text)["result"]["content"][0]["text"],
            answer.image.len().to_string()
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&answer.image).expect("manifest"),
            json!({"files": [{"path": "SOUL.md", "size": 5}]})
        );

        for args in [
            json!({"folder": "../outside", "history": true}),
            json!({"folder": "", "history": "true"}),
            json!({"folder": "", "command": "ls"}),
        ] {
            let request = tools_call("list_bot_import", args);
            let failed = respond(&root, FILES, 7, &request.to_string(), None).await;
            assert!(failed.image.is_empty());
            let parsed = parse(&failed.text);
            assert!(parsed["result"]["isError"] == true || parsed["error"].is_object());
        }
    }

    #[tokio::test]
    async fn bot_import_chunks_require_history_and_return_file_frames() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        std::fs::create_dir(root.join(".hermes")).expect("installation");
        std::fs::write(root.join(".hermes/state.db"), [0, 255, 1]).expect("history");
        let args = json!({
            "folder": ".hermes", "path": "state.db", "history": true, "offset": 1, "length": 2
        });
        let call = |args| tools_call("read_bot_import_chunk", args).to_string();
        let answer = respond(&root, FILES, 7, &call(args.clone()), None).await;
        assert!(answer.file);
        assert_eq!(answer.image, [255, 1]);
        assert_eq!(parse(&answer.text)["result"]["content"][0]["text"], "3");

        let mut disabled = args.clone();
        disabled["history"] = json!(false);
        let denied = respond(&root, FILES, 7, &call(disabled), None).await;
        assert!(denied.file && denied.image.is_empty());
        assert_eq!(parse(&denied.text)["result"]["isError"], true);

        let mut missing = args.clone();
        missing.as_object_mut().expect("args").remove("history");
        let mut wrong = args.clone();
        wrong["history"] = json!("true");
        let mut extra = args;
        extra["extra"] = json!(0);
        for args in [missing, wrong, extra] {
            let failed = respond(&root, FILES, 7, &call(args), None).await;
            assert!(failed.image.is_empty());
            assert_eq!(parse(&failed.text)["error"]["code"], -32602);
        }
    }

    #[tokio::test]
    async fn file_chunk_tool_preserves_binary_and_rejects_malformed_ranges() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let bytes = [0, 0xff, 0x80, b'\n', 0, 0x7f];
        std::fs::write(dir.path().join("binary"), bytes).expect("binary");
        let root = Root::new(dir.path());
        let request = tools_call(
            "read_file_chunk",
            json!({"path": "binary", "offset": 1, "length": 4}),
        );
        let answer = respond(&root, FILES, 7, &request.to_string(), None).await;
        let parsed = parse(&answer.text);
        assert!(answer.file);
        assert_eq!(answer.image, bytes[1..5]);
        assert_eq!(parsed["result"]["isError"], false);
        let request = tools_call(
            "read_file_chunk",
            json!({"path": "../outside", "offset": 0, "length": 1}),
        );
        let failed_read = respond(&root, FILES, 7, &request.to_string(), None).await;
        assert!(failed_read.file);
        assert_eq!(parse(&failed_read.text)["result"]["isError"], true);

        for args in [
            json!({"path": "binary", "offset": 0, "length": 524289}),
            json!({"path": "binary", "offset": 0, "length": 1, "extra": true}),
        ] {
            let request = tools_call("read_file_chunk", args);
            let malformed = respond(&root, FILES, 7, &request.to_string(), None).await;
            assert!(!malformed.file);
            assert!(parse(&malformed.text)["error"].is_object());
        }
    }

    #[tokio::test]
    async fn every_tool_requires_its_scope() {
        let driver = Driver::new("/nonexistent/cua-driver".into(), std::time::Duration::ZERO);
        let cases = [
            (
                "shell",
                json!({"command": "echo hi"}),
                SHELL,
                "shell scope is not granted on this node",
            ),
            (
                "read_file",
                json!({"path": "a.txt"}),
                FILES,
                "files scope is not granted on this node",
            ),
            (
                "discover_bot_import",
                json!({}),
                FILES,
                "files scope is not granted on this node",
            ),
            (
                "discover_openmausbot",
                json!({}),
                FILES,
                "files scope is not granted on this node",
            ),
            (
                "list_bot_import",
                json!({"folder": "", "history": true}),
                FILES,
                "files scope is not granted on this node",
            ),
            (
                "read_bot_import_chunk",
                json!({"folder": ".hermes", "path": "SOUL.md", "history": false, "offset": 0, "length": 32}),
                FILES,
                "files scope is not granted on this node",
            ),
            (
                "read_file_chunk",
                json!({"path": "a.txt", "offset": 0, "length": 32}),
                FILES,
                "files scope is not granted on this node",
            ),
            (
                "write_file",
                json!({"path": "a.txt", "content": "x"}),
                FILES,
                "files scope is not granted on this node",
            ),
            (
                "computer",
                json!({"action": {"type": "key", "key": "enter"}}),
                SCREEN,
                "screen scope is not granted on this node",
            ),
            (
                "computer_observe",
                json!({"action": {"type": "screenshot"}}),
                SCREEN,
                "screen scope is not granted on this node",
            ),
            (
                "computer_observe",
                json!({"action": {"type": "list_windows"}}),
                SCREEN,
                "screen scope is not granted on this node",
            ),
            (
                "browser",
                json!({"bot_id": 1, "action": {"type": "frame"}}),
                BROWSER,
                "browser scope is not granted on this node",
            ),
        ];
        for (name, arguments, scope, message) in cases {
            let response = ask(ALL & !scope, tools_call(name, arguments), Some(&driver)).await;
            assert_eq!(
                response["result"],
                json!({"content": [{"type": "text", "text": message}], "isError": true}),
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn computer_is_disabled_without_a_configured_driver() {
        for (name, action) in [
            ("computer", json!({"type": "key", "key": "enter"})),
            ("computer_observe", json!({"type": "screenshot"})),
            (
                "computer_observe",
                json!({"type": "get_window_state", "pid": 1, "window_id": 2}),
            ),
        ] {
            let response = ask(ALL, tools_call(name, json!({"action": action})), None).await;
            assert_eq!(response["result"]["isError"], true, "{name}");
            assert_eq!(
                response["result"]["content"][0]["text"],
                "computer use is not configured on this node",
                "{name}"
            );
        }
    }

    #[test]
    fn only_successful_captures_carry_a_valid_image() {
        assert_eq!(
            tool_answer(Answer::observed(true, reply("tree", false), png())),
            ("tree".to_owned(), false, png())
        );
        // A failed call never carries an image, whatever came with it.
        assert_eq!(
            tool_answer(Answer::observed(
                true,
                reply("window_id_not_found", true),
                png()
            )),
            ("window_id_not_found".to_owned(), true, Vec::new())
        );
        for image in [
            Vec::new(),
            b"GIF89a".to_vec(),
            png()[..png().len() - 1].to_vec(),
            vec![0; MAX_IMAGE + 1],
        ] {
            assert_eq!(
                tool_answer(Answer::observed(true, reply("ok", false), image)),
                (
                    "computer use backend returned no valid image".to_owned(),
                    true,
                    Vec::new()
                )
            );
        }
        assert_eq!(
            tool_answer(Answer::observed(false, reply("[]", false), png())),
            ("[]".to_owned(), false, Vec::new())
        );
    }

    #[test]
    fn an_image_survives_clipped_tool_text() {
        let long = "é".repeat(MAX_MESSAGE);
        let answer = Answer::observed(true, reply(&long, false), png());
        let (text, error, image) = tool_answer(answer);
        let response = parse(&tool_result(7, &text, error, MAX_TOOL_TEXT));
        assert_eq!(image, png());
        assert_eq!(response["result"]["isError"], false);
        assert!(
            response["result"]["content"][0]["text"]
                .as_str()
                .is_some_and(|text| text.ends_with(TRUNCATED))
        );
    }

    #[tokio::test]
    async fn malformed_requests_get_protocol_errors() {
        let code = |response: Value| response["error"]["code"].as_i64();
        let raw = |text: &'static str| async move {
            parse(&respond(&root(), ALL, 7, text, None).await.text)
        };
        assert_eq!(code(raw("{").await), Some(-32700));
        assert_eq!(raw("{").await["id"], 7);
        assert_eq!(code(raw("[]").await), Some(-32600));
        let large = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"{}\"}}",
            "a".repeat(MAX_MESSAGE)
        );
        assert_eq!(
            code(parse(&respond(&root(), ALL, 7, &large, None).await.text)),
            Some(-32600)
        );
        for (request, expected) in [
            (json!({"id": 7, "method": "ping"}), -32600),
            (json!({"jsonrpc": "1.0", "id": 7, "method": "ping"}), -32600),
            (json!({"jsonrpc": "2.0", "id": 8, "method": "ping"}), -32600),
            (
                json!({"jsonrpc": "2.0", "id": "7", "method": "ping"}),
                -32600,
            ),
            (json!({"jsonrpc": "2.0", "method": "ping"}), -32600),
            (
                json!({"jsonrpc": "2.0", "id": 7, "method": "ping", "extra": 1}),
                -32600,
            ),
            (
                json!({"jsonrpc": "2.0", "id": 7, "method": "ping", "params": []}),
                -32600,
            ),
            (
                json!({"jsonrpc": "2.0", "id": 7, "method": "resources/list"}),
                -32601,
            ),
            (
                json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "shell"}}),
                -32602,
            ),
            (tools_call("unknown", json!({})), -32602),
            (tools_call("browser", json!({})), -32602),
            (
                tools_call("browser", json!({"action": {"type": "read"}})),
                -32602,
            ),
            (
                tools_call("browser", json!({"bot_id": 0, "action": {"type": "read"}})),
                -32602,
            ),
            (
                tools_call(
                    "browser",
                    json!({"bot_id": "1", "action": {"type": "read"}}),
                ),
                -32602,
            ),
            (tools_call("browser", json!({"bot_id": 1})), -32602),
            (
                tools_call("browser", json!({"bot_id": 1, "action": "read"})),
                -32602,
            ),
            (
                tools_call(
                    "browser",
                    json!({"bot_id": 1, "action": {"type": "read"}, "profile": "x"}),
                ),
                -32602,
            ),
            (tools_call("shell", json!({})), -32602),
            (tools_call("shell", json!({"command": 1})), -32602),
            (
                tools_call("shell", json!({"command": "ls", "cwd": "/"})),
                -32602,
            ),
            (
                tools_call("read_file", json!({"path": "a", "content": "b"})),
                -32602,
            ),
            (tools_call("write_file", json!({"path": "a"})), -32602),
            (tools_call("computer", json!({})), -32602),
            (
                tools_call("computer", json!({"action": {"type": "screenshot"}})),
                -32602,
            ),
            (
                tools_call(
                    "computer",
                    json!({"action": {"type": "key", "key": "a"}, "pid": 1}),
                ),
                -32602,
            ),
            (
                tools_call(
                    "computer",
                    json!({"action": {"type": "key", "key": "a", "pid": 1}}),
                ),
                -32602,
            ),
            (tools_call("computer_observe", json!({})), -32602),
            (
                tools_call("computer_observe", json!({"action": "screenshot"})),
                -32602,
            ),
            (
                tools_call(
                    "computer_observe",
                    json!({"action": {"type": "get_desktop_state"}}),
                ),
                -32602,
            ),
            (
                tools_call(
                    "computer_observe",
                    json!({"action": {"type": "key", "key": "a"}}),
                ),
                -32602,
            ),
            (
                tools_call(
                    "computer_observe",
                    json!({"action": {"type": "screenshot"}, "pid": 1}),
                ),
                -32602,
            ),
            (
                tools_call(
                    "computer_observe",
                    json!({"action": {"type": "screenshot", "screenshot_out_file": "/tmp/x"}}),
                ),
                -32602,
            ),
            (
                tools_call(
                    "computer_observe",
                    json!({"action": {"type": "zoom", "pid": 1, "window_id": 2,
                        "x1": 5, "y1": 0, "x2": 5, "y2": 9}}),
                ),
                -32602,
            ),
        ] {
            let response = respond(&root(), ALL, 7, &request.to_string(), None).await;
            assert!(response.image.is_empty());
            let response = parse(&response.text);
            assert_eq!(response["id"], 7, "{request}");
            assert_eq!(code(response), Some(expected), "{request}");
        }
    }

    #[test]
    fn tool_text_is_bounded_on_char_boundaries() {
        assert_eq!(clip("short", MAX_TOOL_TEXT), "short");
        let long = "é".repeat(MAX_TOOL_TEXT);
        let clipped = clip(&long, MAX_TOOL_TEXT);
        assert!(clipped.len() <= MAX_TOOL_TEXT);
        assert!(clipped.ends_with(TRUNCATED));
        // Control characters expand sixfold when escaped; the response still fits.
        let escaped = "\u{1}".repeat(MAX_MESSAGE);
        let response = tool_result(9, &escaped, false, MAX_TOOL_TEXT);
        assert!(response.len() <= MAX_MESSAGE);
        let response: Value = serde_json::from_str(&response).unwrap_or(Value::Null);
        assert_eq!(response["result"]["isError"], false);
        assert!(
            response["result"]["content"][0]["text"]
                .as_str()
                .is_some_and(|text| text.ends_with(TRUNCATED))
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn computer_actions_reach_cua_driver_as_desktop_tool_calls() {
        use super::cua::tests::fake::Fake;
        let fake = Fake::answering(
            r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"typed"}]}}"#,
        );
        let driver = Driver::new(fake.program(), std::time::Duration::from_secs(10));
        let response = ask(
            SCREEN,
            tools_call(
                "computer",
                json!({"action": {"type": "type", "text": "hi"}}),
            ),
            Some(&driver),
        )
        .await;
        assert_eq!(
            response,
            json!({"jsonrpc": "2.0", "id": 7, "result": {
                "content": [{"type": "text", "text": "typed"}], "isError": false}})
        );
        let received = fake.received();
        assert_eq!(received.len(), 3);
        assert_eq!(
            received[2]["params"],
            json!({"name": "type_text", "arguments":
            {"scope": "desktop", "text": "hi", "literal": true}})
        );
    }

    /// The user moved to another window, so the driver refuses background
    /// input: the refusal is the answer, without the driver's own text, and
    /// nothing else is tried.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_refused_window_input_is_reported_and_never_sent_elsewhere() {
        use super::cua::tests::fake::Fake;
        let captured =
            r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"frame"}]}}"#;
        let refused = r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"Mail (\"Salary\") is in front"}],"structuredContent":{"effect":"refused","code":"background_unavailable"},"isError":true}}"#;
        for (action, replies, tools) in [
            (
                json!({"type": "click", "x": 3, "y": 4}),
                vec![captured, refused],
                vec!["get_window_state", "click"],
            ),
            (
                json!({"type": "scroll", "x": 3, "y": 4, "direction": "down"}),
                vec![captured, refused],
                vec!["get_window_state", "scroll"],
            ),
            // A window that is gone or not this process's cannot be captured.
            (
                json!({"type": "click", "x": 3, "y": 4}),
                vec![refused],
                vec!["get_window_state"],
            ),
            (
                json!({"type": "type", "text": "hi"}),
                vec![refused],
                vec!["type_text"],
            ),
            (
                json!({"type": "key", "key": "enter"}),
                vec![refused],
                vec!["press_key"],
            ),
            (
                json!({"type": "hotkey", "keys": ["cmd", "l"]}),
                vec![refused],
                vec!["hotkey"],
            ),
        ] {
            let mut action = action;
            action["pid"] = json!(9);
            action["window_id"] = json!(7);
            let fake = Fake::replying(&replies);
            let driver = Driver::new(fake.program(), std::time::Duration::from_secs(10));
            let call = tools_call("computer", json!({"action": action}));
            let response = ask(SCREEN, call, Some(&driver)).await;
            assert_eq!(
                response["result"],
                json!({"content": [{"type": "text", "text":
                    "the window input was refused (background_unavailable); nothing was sent"}],
                    "isError": true}),
                "{action}"
            );
            let calls: Vec<Value> = fake
                .received()
                .into_iter()
                .filter(|message| message["method"] == "tools/call")
                .map(|message| message["params"].clone())
                .collect();
            let names: Vec<&str> = calls
                .iter()
                .filter_map(|call| call["name"].as_str())
                .collect();
            assert_eq!(names, tools, "{action}");
            for call in &calls {
                assert_eq!(call["arguments"]["pid"], 9, "{call}");
                assert_eq!(call["arguments"]["window_id"], 7, "{call}");
                if call["name"] != "get_window_state" {
                    assert_eq!(call["arguments"]["delivery_mode"], "background", "{call}");
                }
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_window_tree_alone_is_a_success_without_an_image() {
        use super::cua::tests::fake::Fake;
        let fake = Fake::answering(
            r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"tree"}]}}"#,
        );
        let driver = Driver::new(fake.program(), std::time::Duration::from_secs(10));
        for (screenshot, error) in [(false, false), (true, true)] {
            let request = tools_call(
                "computer_observe",
                json!({"action": {"type": "get_window_state", "pid": 9, "window_id": 7,
                    "screenshot": screenshot}}),
            );
            let response = respond(&root(), SCREEN, 7, &request.to_string(), Some(&driver)).await;
            assert!(response.image.is_empty());
            assert_eq!(parse(&response.text)["result"]["isError"], error);
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn screenshots_return_the_driver_image_beside_its_text() {
        use super::cua::tests::fake::Fake;
        // `png()` in standard base64.
        let data = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAAElFTkSuQmCC";
        let fake = Fake::answering(&format!(
            r#"{{"jsonrpc":"2.0","id":2,"result":{{"content":[{{"type":"text","text":"desktop"}},{{"type":"image","mimeType":"image/png","data":"{data}"}}]}}}}"#
        ));
        let driver = Driver::new(fake.program(), std::time::Duration::from_secs(10));
        let request = tools_call(
            "computer_observe",
            json!({"action": {"type": "screenshot"}}),
        );
        let response = respond(&root(), SCREEN, 7, &request.to_string(), Some(&driver)).await;
        assert_eq!(response.image, png());
        assert_eq!(
            parse(&response.text),
            json!({"jsonrpc": "2.0", "id": 7, "result": {
                "content": [{"type": "text", "text": "desktop"}], "isError": false}})
        );
        let calls: Vec<Value> = fake
            .received()
            .into_iter()
            .filter(|message| message["method"] == "tools/call")
            .collect();
        assert_eq!(
            calls.last().map(|call| &call["params"]["name"]),
            Some(&json!("get_desktop_state"))
        );
    }
}
