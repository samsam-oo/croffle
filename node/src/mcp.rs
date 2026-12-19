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
//! | `read_file`  | `{path}`                  | [`FILES`]       |
//! | `write_file` | `{path, content}`         | [`FILES`]       |
//! | `computer`   | `{action}` (see below)    | [`SCREEN`]      |
//!
//! `computer` additionally needs the operator to configure cua-driver through
//! [`DRIVER_ENV`]; it is disabled by default. Its `action` object is described
//! in the `computer` module. Tool text is limited to 12 KiB and the whole
//! response to 32 KiB; error messages are fixed strings.

mod computer;
mod cua;

use std::path::Path;

use serde_json::{Map, Value, json};

pub use cua::DRIVER_ENV;

use crate::ops::MAX_OUTPUT as MAX_TOOL_TEXT;
use crate::wire::{FILES, MAX_TEXT as MAX_MESSAGE, SCREEN, SHELL};
use cua::Driver;

/// The MCP protocol revision spoken by the node and to cua-driver.
pub const PROTOCOL_VERSION: &str = "2025-06-18";
/// Appended to text cut at [`MAX_TOOL_TEXT`].
const TRUNCATED: &str = "\n[truncated]";

/// Answers one JSON-RPC request. `scopes` are the effective scopes.
pub async fn handle(root: &Path, scopes: u32, id: u64, request: &str) -> String {
    respond(root, scopes, id, request, Driver::from_env().as_ref()).await
}

async fn respond(
    root: &Path,
    scopes: u32,
    id: u64,
    request: &str,
    driver: Option<&Driver>,
) -> String {
    match dispatch(root, scopes, id, request, driver).await {
        Ok(Answer::Value(result)) => {
            json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
        }
        Ok(Answer::Tool { text, error }) => tool_result(id, &text, error),
        Err(fault) => {
            let (code, message) = fault.code();
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
                .to_string()
        }
    }
}

enum Answer {
    Value(Value),
    Tool { text: String, error: bool },
}

impl Answer {
    fn tool(outcome: Result<String, &'static str>) -> Self {
        match outcome {
            Ok(text) => Self::Tool { text, error: false },
            Err(message) => Self::failure(message),
        }
    }

    fn failure(message: &'static str) -> Self {
        Self::Tool {
            text: message.to_owned(),
            error: true,
        }
    }
}

/// JSON-RPC protocol errors.
#[derive(Debug, PartialEq)]
enum Fault {
    Parse,
    Request(&'static str),
    Method,
    Params(&'static str),
}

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
    root: &Path,
    scopes: u32,
    id: u64,
    request: &str,
    driver: Option<&Driver>,
) -> Result<Answer, Fault> {
    if request.len() > MAX_MESSAGE {
        return Err(Fault::Request("request too large"));
    }
    let message: Value = serde_json::from_str(request).map_err(|_| Fault::Parse)?;
    let Value::Object(message) = message else {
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
    let method = message
        .get("method")
        .and_then(Value::as_str)
        .ok_or(Fault::Request("method must be a string"))?;
    let empty = Map::new();
    let params = match message.get("params") {
        None => &empty,
        Some(Value::Object(params)) => params,
        Some(_) => return Err(Fault::Request("params must be an object")),
    };
    match method {
        "initialize" => Ok(Answer::Value(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "croffle-node", "version": env!("CARGO_PKG_VERSION")},
        }))),
        "ping" => Ok(Answer::Value(json!({}))),
        "tools/list" => Ok(Answer::Value(
            json!({"tools": tools(scopes, driver.is_some())}),
        )),
        "tools/call" => call(root, scopes, params, driver).await,
        _ => Err(Fault::Method),
    }
}

/// Tool definitions allowed by `scopes` and the local backend.
fn tools(scopes: u32, computer_configured: bool) -> Vec<Value> {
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
    }
    if scopes & FILES != 0 {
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
            "description": "Perform one input action on the node's desktop through cua-driver.",
            "inputSchema": object(json!({"action": computer::schema()}), &["action"]),
        }));
    }
    tools
}

async fn call(
    root: &Path,
    scopes: u32,
    params: &Map<String, Value>,
    driver: Option<&Driver>,
) -> Result<Answer, Fault> {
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
    let arguments = match params.get("arguments") {
        Some(Value::Object(arguments)) => arguments,
        _ => return Err(Fault::Params("params.arguments must be an object")),
    };
    let (scope, denied) = match name {
        "shell" => (SHELL, "shell scope is not granted on this node"),
        "read_file" | "write_file" => (FILES, "files scope is not granted on this node"),
        "computer" => (SCREEN, "screen scope is not granted on this node"),
        _ => return Err(Fault::Params("unknown tool")),
    };
    if scopes & scope == 0 {
        return Ok(Answer::failure(denied));
    }
    match name {
        "shell" => {
            let [command] = strings(arguments, ["command"])?;
            Ok(Answer::tool(crate::ops::run(root, command).await))
        }
        "read_file" => {
            let [path] = strings(arguments, ["path"])?;
            Ok(Answer::tool(crate::ops::read(root, path).await))
        }
        "write_file" => {
            let [path, content] = strings(arguments, ["path", "content"])?;
            Ok(Answer::tool(crate::ops::write(root, path, content).await))
        }
        _ => {
            if arguments.keys().any(|key| key != "action") {
                return Err(Fault::Params("unknown argument"));
            }
            let action = arguments
                .get("action")
                .ok_or(Fault::Params("missing argument"))?;
            let action = computer::parse(action).map_err(Fault::Params)?;
            let Some(driver) = driver else {
                return Ok(Answer::failure(
                    "computer use is not configured on this node",
                ));
            };
            Ok(match driver.call(action.tool, action.arguments).await {
                Ok(reply) => Answer::Tool {
                    text: reply.text,
                    error: reply.error,
                },
                Err(message) => Answer::failure(message),
            })
        }
    }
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

/// Serializes a `tools/call` result whose text fits both size limits.
fn tool_result(id: u64, text: &str, error: bool) -> String {
    let mut limit = MAX_TOOL_TEXT;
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

    fn root() -> &'static Path {
        Path::new(".")
    }

    async fn ask(scopes: u32, request: Value, driver: Option<&Driver>) -> Value {
        let id = request["id"].as_u64().unwrap_or(7);
        let response = respond(root(), scopes, id, &request.to_string(), driver).await;
        assert!(response.len() <= MAX_MESSAGE);
        serde_json::from_str(&response).unwrap_or(Value::Null)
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
        send(handle(root(), 0, 1, ""));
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
    async fn tools_list_follows_scopes_and_backend() {
        let list = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/list"});
        assert!(names(&ask(0, list.clone(), None).await).is_empty());
        assert_eq!(names(&ask(SHELL, list.clone(), None).await), ["shell"]);
        assert_eq!(
            names(&ask(FILES, list.clone(), None).await),
            ["read_file", "write_file"]
        );
        assert_eq!(
            names(&ask(ALL, list.clone(), None).await),
            ["shell", "read_file", "write_file"]
        );
        let driver = Driver::new("/nonexistent/cua-driver".into(), std::time::Duration::ZERO);
        assert_eq!(
            names(&ask(ALL, list.clone(), Some(&driver)).await),
            ["shell", "read_file", "write_file", "computer"]
        );
        assert_eq!(
            names(&ask(SCREEN | FILES, list, Some(&driver)).await),
            ["read_file", "write_file", "computer"]
        );
    }

    #[tokio::test]
    async fn file_tools_round_trip_through_ops() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let write = tools_call(
            "write_file",
            json!({"path": "note.txt", "content": "hello"}),
        );
        let written = respond(dir.path(), FILES, 7, &write.to_string(), None).await;
        let read = tools_call("read_file", json!({"path": "note.txt"}));
        let read = respond(dir.path(), FILES, 7, &read.to_string(), None).await;
        let written: Value = serde_json::from_str(&written).unwrap_or(Value::Null);
        let read: Value = serde_json::from_str(&read).unwrap_or(Value::Null);
        assert_eq!(written["result"]["isError"], false);
        assert_eq!(
            read["result"],
            json!({"content": [{"type": "text", "text": "hello"}], "isError": false})
        );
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
        let response = ask(
            ALL,
            tools_call(
                "computer",
                json!({"action": {"type": "key", "key": "enter"}}),
            ),
            None,
        )
        .await;
        assert_eq!(response["result"]["isError"], true);
        assert_eq!(
            response["result"]["content"][0]["text"],
            "computer use is not configured on this node"
        );
    }

    #[tokio::test]
    async fn malformed_requests_get_protocol_errors() {
        let code = |response: Value| response["error"]["code"].as_i64();
        let raw = |text: &'static str| async move {
            serde_json::from_str::<Value>(&respond(root(), ALL, 7, text, None).await)
                .unwrap_or(Value::Null)
        };
        assert_eq!(code(raw("{").await), Some(-32700));
        assert_eq!(raw("{").await["id"], 7);
        assert_eq!(code(raw("[]").await), Some(-32600));
        let large = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"{}\"}}",
            "a".repeat(MAX_MESSAGE)
        );
        assert_eq!(
            code(
                serde_json::from_str(&respond(root(), ALL, 7, &large, None).await)
                    .unwrap_or(Value::Null)
            ),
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
            (tools_call("browser", json!({})), -32602),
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
        ] {
            let response = respond(root(), ALL, 7, &request.to_string(), None).await;
            let response: Value = serde_json::from_str(&response).unwrap_or(Value::Null);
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
        let response = tool_result(9, &escaped, false);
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
}
