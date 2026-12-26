//! MCP servers this computer reaches for the engine: programs (stdio), named
//! by the operator or by a request itself, and Streamable HTTP endpoints.
//!
//! The engine asks through `task` frames whose JSON-RPC method starts with
//! `croffle/mcp.`; everything else is a node tool (see [`crate::mcp`]). They
//! need the effective scope [`wire::MCP`], and only a program in the request
//! needs [`wire::SHELL`] too:
//!
//! - `croffle/mcp.list` `{}` answers `{"stdio": [<alias>, …]}`, the names in
//!   [`PROGRAMS_ENV`] and nothing else about them.
//! - `croffle/mcp.open` `{"url"}` connects to `stdio://<alias>` or an
//!   endpoint the `http` module allows, completes the MCP handshake, and
//!   answers `{}`. The session then waits up to [`HOLD`] under this task's
//!   id. `{"stdio": {"command", "args"}}` instead of `url` starts that
//!   program, an absolute path or a bare name, with `args` (optional) as
//!   they are.
//! - `croffle/mcp.request` `{"session", "method", "params"}` takes the
//!   session opened by the task `session`, sends its one `tools/list` or
//!   `tools/call`, and answers the server's result object unchanged.
//!
//! Sessions belong to one link: no other link can use them, and they end
//! with it, as does an unfinished task. At most [`MAX_SESSIONS`] are open at
//! once, from the start of `open` to the end of `request`; they do not count
//! against the node's other tasks. Nothing is retried.
//!
//! Answers are `result` frames; only an answer longer than
//! [`wire::MAX_TEXT`] is an `mcp_result` frame. Errors are the fixed codes
//! and messages of [`Error`]; what a server or program said is dropped.

mod http;
mod stdio;

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout, timeout_at};

use crate::wire::{self, Frame};

/// The operator's stdio programs: a JSON object of alias to
/// `{"command": "/absolute/path", "args": […]}`, `args` optional.
const PROGRAMS_ENV: &str = "CROFFLE_NODE_MCP_STDIO";
const BAD_PROGRAMS: &str = "invalid CROFFLE_NODE_MCP_STDIO: use a JSON object of at most 32 names \
                            (a-z, 0-9, _ and -) such as {\"files\": {\"command\": \
                            \"/absolute/path\", \"args\": [\"optional\"]}}";
const MAX_PROGRAMS: usize = 32;
const MAX_ALIAS: usize = 64;
/// Limits of a program in a request; the bytes are those of its compact JSON.
const MAX_PROGRAM: usize = 2048;
const MAX_ARGS: usize = 64;

/// Sessions opening, waiting, or in use at once per link.
const MAX_SESSIONS: usize = 4;
/// Tasks answered at once per link; the ones beyond [`MAX_SESSIONS`] leave
/// room for lists and refusals.
const MAX_TASKS: usize = 2 * MAX_SESSIONS;
/// Time to connect and complete the handshake.
const OPEN_TIMEOUT: Duration = Duration::from_secs(25);
/// Time an opened session waits for its request.
const HOLD: Duration = Duration::from_secs(10);
const LIST_TIMEOUT: Duration = Duration::from_secs(60);
const CALL_TIMEOUT: Duration = Duration::from_secs(300);

const PREFIX: &str = "croffle/mcp.";
const LIST: &str = "croffle/mcp.list";
const OPEN: &str = "croffle/mcp.open";
const REQUEST: &str = "croffle/mcp.request";
const STDIO: &str = "stdio://";

/// MCP protocol versions spoken to servers, the offered one first.
pub(super) const VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

/// Why a server could not be used. Each has one fixed JSON-RPC error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Error {
    /// The request is malformed, or the server says so.
    Invalid,
    /// The scope or the operator's settings do not allow it.
    Forbidden,
    /// Too many sessions, or the server limits its callers.
    Limited,
    /// The server wants a sign-in.
    Unauthorized,
    /// No usable answer in time, or no such session.
    Unavailable,
}

impl Error {
    fn code(self) -> (i64, &'static str) {
        match self {
            Self::Invalid => (-32602, "invalid MCP request"),
            Self::Forbidden => (-32001, "MCP server not allowed on this node"),
            Self::Limited => (-32002, "too many MCP requests"),
            Self::Unauthorized => (-32003, "MCP server requires authorization"),
            Self::Unavailable => (-32000, "MCP server unavailable"),
        }
    }
}

/// The `initialize` request, id 1. It offers no client capabilities.
pub(super) fn initialize() -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": VERSIONS[0],
            "capabilities": {},
            "clientInfo": {"name": "croffle-node", "version": env!("CARGO_PKG_VERSION")},
        },
    })
}

/// The notification that ends the handshake.
pub(super) fn initialized() -> Value {
    json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
}

/// The session's one request, id 2; null `params` are left out.
pub(super) fn operation(method: &str, params: Value) -> Value {
    let mut message = json!({"jsonrpc": "2.0", "id": 2, "method": method});
    if !params.is_null() {
        message["params"] = params;
    }
    message
}

/// The result object of `message`, which must answer the request `id`. A
/// JSON-RPC error that blames the request is `Invalid`; any other error or
/// a malformed answer is `Unavailable`.
pub(super) fn result(message: Value, id: i64) -> Result<Value, Error> {
    let Value::Object(mut message) = message else {
        return Err(Error::Unavailable);
    };
    if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || message.get("id").and_then(Value::as_i64) != Some(id)
    {
        return Err(Error::Unavailable);
    }
    if let Some(error) = message.get("error") {
        return Err(match error.get("code").and_then(Value::as_i64) {
            Some(-32602..=-32600) => Error::Invalid,
            _ => Error::Unavailable,
        });
    }
    match message.remove("result") {
        Some(result @ Value::Object(_)) => Ok(result),
        _ => Err(Error::Unavailable),
    }
}

/// The operator's stdio programs by alias. `Debug` shows only the aliases,
/// as arguments may hold secrets.
#[derive(Default)]
pub(crate) struct Programs(BTreeMap<String, Program>);

/// No `Debug`, as arguments may hold secrets.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Program {
    command: String,
    #[serde(default)]
    args: Vec<String>,
}

impl Program {
    /// Whether a request may name this program: within the limits, with no
    /// text that could look different in an approval than it is. The form of
    /// the command is up to [`stdio::locate`].
    fn is_plain(&self) -> bool {
        self.args.len() <= MAX_ARGS
            && self.command.trim() == self.command
            && !std::iter::once(&self.command)
                .chain(&self.args)
                .any(|text| text.chars().any(|c| c.is_control() || is_bidi(c)))
            && serde_json::to_vec(self).is_ok_and(|text| text.len() <= MAX_PROGRAM)
    }
}

/// Whether `c` is an invisible character that reorders the text around it.
fn is_bidi(c: char) -> bool {
    matches!(
        c,
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

impl fmt::Debug for Programs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

impl Programs {
    /// Reads [`PROGRAMS_ENV`] when `scopes` offer MCP; unset or empty means
    /// no programs.
    pub(crate) fn from_env(scopes: u32) -> Result<Self, &'static str> {
        if scopes & wire::MCP == 0 {
            return Ok(Self::default());
        }
        match std::env::var_os(PROGRAMS_ENV) {
            Some(text) if !text.is_empty() => Self::parse(&text),
            _ => Ok(Self::default()),
        }
    }

    fn parse(text: &OsStr) -> Result<Self, &'static str> {
        let programs: BTreeMap<String, Program> = text
            .to_str()
            .and_then(|text| serde_json::from_str(text).ok())
            .ok_or(BAD_PROGRAMS)?;
        let valid = programs.len() <= MAX_PROGRAMS
            && programs.iter().all(|(alias, program)| {
                is_alias(alias) && Path::new(&program.command).is_absolute()
            });
        if valid {
            Ok(Self(programs))
        } else {
            Err(BAD_PROGRAMS)
        }
    }
}

/// Whether `text` matches `[a-z0-9][a-z0-9_-]{0,63}`.
fn is_alias(text: &str) -> bool {
    text.len() <= MAX_ALIAS
        && text.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && text
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

/// One request of the engine.
enum Call {
    List,
    Open(Open),
    Request(Request),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

/// Exactly one of the two, by its key.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Open {
    Url(String),
    Stdio(Program),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    session: u64,
    method: String,
    params: Option<Map<String, Value>>,
}

impl Call {
    /// The call in the text of task `id`, or `None` when its method is not
    /// one of this module's.
    fn parse(id: u64, text: &str) -> Option<Result<Self, Error>> {
        // Most tasks are node tools: do not parse those here.
        if !text.contains(PREFIX) {
            return None;
        }
        let message: Value = serde_json::from_str(text).ok()?;
        if !message.get("method")?.as_str()?.starts_with(PREFIX) {
            return None;
        }
        Some(Self::read(id, message))
    }

    fn read(id: u64, message: Value) -> Result<Self, Error> {
        let (method, params) = crate::mcp::envelope(id, message).map_err(|_| Error::Invalid)?;
        match method.as_str() {
            LIST => arguments(params).map(|Nothing {}| Self::List),
            OPEN => arguments(params).map(Self::Open),
            REQUEST => arguments(params).map(Self::Request),
            _ => Err(Error::Invalid),
        }
    }
}

fn arguments<T: DeserializeOwned>(params: Map<String, Value>) -> Result<T, Error> {
    serde_json::from_value(Value::Object(params)).map_err(|_| Error::Invalid)
}

/// A session after its handshake. Dropping it ends the program or HTTP
/// session.
enum Session {
    Http(http::Session),
    Stdio(stdio::Session),
}

impl Session {
    async fn request(self, method: &str, params: Value) -> Result<Value, Error> {
        match self {
            Self::Http(session) => session.request(method, params).await,
            Self::Stdio(session) => session.request(method, params).await,
        }
    }
}

/// A session waiting for its request.
struct Held {
    session: Session,
    slot: OwnedSemaphorePermit,
    /// Dropped when the session is taken, which ends its expiry.
    waiting: oneshot::Sender<()>,
}

/// The MCP side of one engine link. Its sessions end once it and the tasks
/// it started are dropped.
pub(crate) struct Relay(Arc<Shared>);

struct Shared {
    /// The effective scopes of the link.
    scopes: u32,
    root: PathBuf,
    programs: Arc<Programs>,
    hold: Duration,
    tasks: Arc<Semaphore>,
    slots: Arc<Semaphore>,
    /// By the id of the task that opened them.
    sessions: Mutex<HashMap<u64, Held>>,
}

impl Relay {
    /// The relay of a new link with the `effective` scopes. Programs start
    /// in `root`.
    pub(crate) fn new(root: &Path, programs: &Arc<Programs>, effective: u32) -> Self {
        Self::holding(root, programs, effective, HOLD)
    }

    fn holding(root: &Path, programs: &Arc<Programs>, effective: u32, hold: Duration) -> Self {
        Self(Arc::new(Shared {
            scopes: effective,
            root: root.to_owned(),
            programs: Arc::clone(programs),
            hold,
            tasks: Arc::new(Semaphore::new(MAX_TASKS)),
            slots: Arc::new(Semaphore::new(MAX_SESSIONS)),
            sessions: Mutex::default(),
        }))
    }

    /// Serves the task `id` in `tasks`, answering through `tx`, without
    /// waiting for it. `false` when `text` is not a request for this module.
    pub(crate) fn serve(
        &self,
        id: u64,
        text: &str,
        tx: &mpsc::Sender<Frame>,
        tasks: &mut JoinSet<()>,
    ) -> bool {
        let Some(call) = Call::parse(id, text) else {
            return false;
        };
        let Ok(turn) = Arc::clone(&self.0.tasks).try_acquire_owned() else {
            // Dropped when the queue is full; the engine times out.
            let _ = tx.try_send(reply(id, Err(Error::Limited)));
            return true;
        };
        let call = if self.0.scopes & wire::MCP == 0 {
            Err(Error::Forbidden)
        } else {
            call
        };
        tasks.spawn(Arc::clone(&self.0).run(id, call, tx.clone(), turn));
        true
    }
}

impl Shared {
    async fn run(
        self: Arc<Self>,
        id: u64,
        call: Result<Call, Error>,
        tx: mpsc::Sender<Frame>,
        turn: OwnedSemaphorePermit,
    ) {
        let mut opened = None;
        let answer = match call {
            Ok(Call::List) => Ok(json!({"stdio": self.programs.0.keys().collect::<Vec<_>>()})),
            Ok(Call::Open(open)) => self.open(id, &open).await.map(|taken| {
                opened = Some((taken, Instant::now() + self.hold));
                json!({})
            }),
            Ok(Call::Request(request)) => self.request(request).await,
            Err(error) => Err(error),
        };
        // A closed queue means the link is gone; nothing to tell.
        let _ = tx.send(reply(id, answer)).await;
        drop(turn);
        if let Some((taken, deadline)) = opened
            && timeout_at(deadline, taken).await.is_err()
        {
            self.sessions().remove(&id);
        }
    }

    /// Opens a session and holds it as `id`. The receiver ends once the
    /// session is taken.
    async fn open(&self, id: u64, open: &Open) -> Result<oneshot::Receiver<()>, Error> {
        let slot = Arc::clone(&self.slots)
            .try_acquire_owned()
            .map_err(|_| Error::Limited)?;
        let session = timeout(OPEN_TIMEOUT, self.connect(open))
            .await
            .map_err(|_| Error::Unavailable)??;
        let (waiting, taken) = oneshot::channel();
        let held = Held {
            session,
            slot,
            waiting,
        };
        self.sessions().insert(id, held);
        Ok(taken)
    }

    async fn connect(&self, open: &Open) -> Result<Session, Error> {
        let session = match open {
            Open::Stdio(program) => {
                // The operator did not name this one: it is a command like
                // those of the shell tool.
                if self.scopes & wire::SHELL == 0 {
                    return Err(Error::Forbidden);
                }
                if !program.is_plain() {
                    return Err(Error::Invalid);
                }
                let command = stdio::locate(&program.command)?;
                stdio::open(&self.root, &command, &program.args).await?
            }
            Open::Url(url) => {
                let Some(alias) = url.strip_prefix(STDIO) else {
                    return http::Session::open(url).await.map(Session::Http);
                };
                if !is_alias(alias) {
                    return Err(Error::Invalid);
                }
                let program = self.programs.0.get(alias).ok_or(Error::Forbidden)?;
                stdio::open(&self.root, Path::new(&program.command), &program.args).await?
            }
        };
        Ok(Session::Stdio(session))
    }

    /// Takes the session, whatever becomes of the request.
    async fn request(&self, request: Request) -> Result<Value, Error> {
        let held = self.sessions().remove(&request.session);
        let Held {
            session,
            slot: _slot,
            waiting,
        } = held.ok_or(Error::Unavailable)?;
        drop(waiting);
        let limit = match request.method.as_str() {
            "tools/list" => LIST_TIMEOUT,
            "tools/call" => CALL_TIMEOUT,
            _ => return Err(Error::Invalid),
        };
        let params = request.params.map_or(Value::Null, Value::Object);
        timeout(limit, session.request(&request.method, params))
            .await
            .map_err(|_| Error::Unavailable)?
    }

    fn sessions(&self) -> MutexGuard<'_, HashMap<u64, Held>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The frame answering task `id`: `mcp_result` only when the text does not
/// fit a `result`, and an error when it fits neither.
fn reply(id: u64, answer: Result<Value, Error>) -> Frame {
    let mut text = envelope(id, answer);
    if text.len() > wire::MAX_MCP_RESULT {
        text = envelope(id, Err(Error::Unavailable));
    }
    let kind = if text.len() > wire::MAX_TEXT {
        "mcp_result"
    } else {
        "result"
    };
    Frame {
        kind: kind.to_owned(),
        id,
        text,
        ..Frame::default()
    }
}

fn envelope(id: u64, answer: Result<Value, Error>) -> String {
    let mut response = json!({"jsonrpc": "2.0", "id": id});
    match answer {
        // Moved, as `json!` would copy a possibly large result.
        Ok(result) => response["result"] = result,
        Err(error) => {
            let (code, message) = error.code();
            response["error"] = json!({"code": code, "message": message});
        }
    }
    response.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_checked_and_never_shown() {
        let parse = |text: &str| Programs::parse(OsStr::new(text));
        let command = if cfg!(windows) { "C:/bin/x" } else { "/bin/x" };
        let entry = json!({ "command": command });
        let programs = parse(
            &json!({"b-2_": entry, "0a": {"command": command, "args": ["--key", "hush"]}})
                .to_string(),
        )
        .expect("valid programs");
        assert_eq!(format!("{programs:?}"), r#"{"0a", "b-2_"}"#);
        assert_eq!(programs.0["0a"].args, ["--key", "hush"]);
        assert!(programs.0["b-2_"].args.is_empty());

        let many = |count: usize| {
            let entries: Map<String, Value> = (0..count)
                .map(|index| (format!("p{index}"), entry.clone()))
                .collect();
            Value::Object(entries).to_string()
        };
        assert!(parse(&many(32)).is_ok());
        let long = "a".repeat(64);
        assert!(parse(&json!({ long.as_str(): entry }).to_string()).is_ok());
        let longer = "a".repeat(65);
        for bad in [
            "x".to_owned(),
            "[]".to_owned(),
            many(33),
            json!({ longer.as_str(): entry }).to_string(),
            json!({ "": entry }).to_string(),
            json!({ "-a": entry }).to_string(),
            json!({ "A": entry }).to_string(),
            json!({ "a/b": entry }).to_string(),
            json!({"a": {"command": "bin/x"}}).to_string(),
            json!({"a": {"args": []}}).to_string(),
            json!({"a": {"command": command, "args": "x"}}).to_string(),
            json!({"a": {"command": command, "env": {}}}).to_string(),
        ] {
            assert_eq!(parse(&bad).err(), Some(BAD_PROGRAMS), "{bad}");
        }
    }

    #[test]
    fn programs_in_requests_are_limited() {
        let plain = |command: &str, args: &[&str]| {
            Program {
                command: command.to_owned(),
                args: args.iter().map(|&arg| arg.to_owned()).collect(),
            }
            .is_plain()
        };
        assert!(plain("/opt/my tools/run", &["", " a  b ", "가", "$(x)"]));
        for bad in [
            "x\n",
            "a\0b",
            "a\u{7f}b",
            "a\u{202e}b",
            "a\u{2066}b",
            "\u{200f}",
        ] {
            assert!(!plain(bad, &[]), "{bad:?}");
            assert!(!plain("x", &["a", bad]), "{bad:?}");
        }
        for bad in [" x", "x ", "x\u{a0}"] {
            assert!(!plain(bad, &[]), "{bad:?}");
        }
        assert!(plain("x", &[""; 64]));
        assert!(!plain("x", &[""; 65]));
        // Counted as JSON, where a quotation mark takes two bytes.
        let room = 2048 - r#"{"command":"x","args":[""]}"#.len();
        assert!(plain("x", &[&"a".repeat(room)]));
        assert!(!plain("x", &[&"a".repeat(room + 1)]));
        assert!(plain("x", &[&"\"".repeat(room / 2)]));
        assert!(!plain("x", &[&"\"".repeat(room / 2 + 1)]));
    }

    #[test]
    fn server_answers_must_match_and_hold_an_object() {
        assert_eq!(
            result(json!({"jsonrpc": "2.0", "id": 2, "result": {"a": 1}}), 2),
            Ok(json!({"a": 1}))
        );
        for bad in [
            json!([]),
            json!({"id": 2, "result": {}}),
            json!({"jsonrpc": "2.0", "id": 1, "result": {}}),
            json!({"jsonrpc": "2.0", "id": "2", "result": {}}),
            json!({"jsonrpc": "2.0", "id": 2, "result": "x"}),
            json!({"jsonrpc": "2.0", "id": 2}),
            json!({"jsonrpc": "2.0", "id": 2, "error": {"code": -32603, "message": "x"}}),
        ] {
            assert_eq!(result(bad.clone(), 2), Err(Error::Unavailable), "{bad}");
        }
        for code in [-32600, -32601, -32602] {
            let refused = json!({"jsonrpc": "2.0", "id": 2, "error": {"code": code}});
            assert_eq!(result(refused, 2), Err(Error::Invalid), "{code}");
        }
    }

    #[test]
    fn only_long_answers_use_the_long_frame() {
        let answer = |length: usize| reply(9, Ok(json!({"text": "x".repeat(length)})));
        let overhead = answer(0).text.len();
        for (length, kind) in [
            (wire::MAX_TEXT, "result"),
            (wire::MAX_TEXT + 1, "mcp_result"),
            (wire::MAX_MCP_RESULT, "mcp_result"),
        ] {
            let frame = answer(length - overhead);
            assert_eq!((frame.kind.as_str(), frame.text.len()), (kind, length));
            assert!(wire::encode(&frame).is_ok(), "{length}");
        }
        let frame = answer(wire::MAX_MCP_RESULT + 1 - overhead);
        assert_eq!(frame, reply(9, Err(Error::Unavailable)));
        assert_eq!(frame.kind, "result");
    }

    /// Stdio programs are real children here, run by the system shell.
    #[cfg(unix)]
    mod links {
        use super::*;

        const WAIT: Duration = Duration::from_secs(10);
        /// Completes the handshake, then answers one request with its own
        /// first argument.
        const SERVER: &str = r#"
            read -r line
            echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"mock","version":"1"}}}'
            read -r line
            read -r line
            printf '{"jsonrpc":"2.0","id":2,"result":{"name":"%s"}}\n' "$1"
            read -r line
        "#;

        struct Link {
            relay: Relay,
            tasks: JoinSet<()>,
            tx: mpsc::Sender<Frame>,
            rx: mpsc::Receiver<Frame>,
            root: tempfile::TempDir,
        }

        fn connect(effective: u32, hold: Duration) -> Link {
            let program =
                |name: &str| json!({"command": "/bin/sh", "args": ["-c", SERVER, "sh", name]});
            let programs = json!({"one": program("one"), "two": program("two")}).to_string();
            let programs = Arc::new(Programs::parse(OsStr::new(&programs)).expect("programs"));
            let root = tempfile::tempdir().expect("root");
            let (tx, rx) = mpsc::channel(32);
            Link {
                relay: Relay::holding(root.path(), &programs, effective, hold),
                tasks: JoinSet::new(),
                tx,
                rx,
                root,
            }
        }

        impl Link {
            fn send(&mut self, id: u64, method: &str, params: Value) {
                let text = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
                    .to_string();
                assert!(
                    self.relay.serve(id, &text, &self.tx, &mut self.tasks),
                    "{method}"
                );
            }

            /// The result of one task, or its error code.
            async fn ask(&mut self, id: u64, method: &str, params: Value) -> Result<Value, i64> {
                self.send(id, method, params);
                let frame = timeout(WAIT, self.rx.recv())
                    .await
                    .expect("an answer in time")
                    .expect("an answer");
                assert_eq!((frame.kind.as_str(), frame.id), ("result", id));
                let mut answer: Value = serde_json::from_str(&frame.text).expect("json");
                assert_eq!(answer["id"], id);
                match answer["error"]["code"].as_i64() {
                    Some(code) => Err(code),
                    None => Ok(answer["result"].take()),
                }
            }

            async fn open(&mut self, id: u64, alias: &str) -> Result<Value, i64> {
                let url = format!("stdio://{alias}");
                self.ask(id, OPEN, json!({ "url": url })).await
            }

            async fn start(&mut self, id: u64, command: &str, args: &[&str]) -> Result<Value, i64> {
                let params = json!({"stdio": {"command": command, "args": args}});
                self.ask(id, OPEN, params).await
            }

            async fn list(&mut self, id: u64, session: u64) -> Result<Value, i64> {
                let params = json!({"session": session, "method": "tools/list", "params": null});
                self.ask(id, REQUEST, params).await
            }
        }

        #[tokio::test]
        async fn sessions_serve_one_request_on_their_own_link() {
            let mut link = connect(wire::MCP, HOLD);
            let mut other = connect(wire::MCP, HOLD);
            assert_eq!(
                link.ask(1, LIST, json!({})).await,
                Ok(json!({"stdio": ["one", "two"]}))
            );
            assert_eq!(link.open(2, "one").await, Ok(json!({})));
            assert_eq!(link.open(3, "two").await, Ok(json!({})));
            assert_eq!(other.list(4, 2).await, Err(-32000), "another link");
            assert_eq!(link.list(5, 3).await, Ok(json!({"name": "two"})));
            assert_eq!(link.list(6, 2).await, Ok(json!({"name": "one"})));
            assert_eq!(link.list(7, 2).await, Err(-32000), "already used");
        }

        /// Installs a server that leaves the file `started` beside it and
        /// answers its request with its arguments. Its path has a space.
        fn install(root: &Path) -> String {
            let script = r#"#!/bin/sh
: > "$(dirname "$0")/started"
read -r line
echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{}}}'
read -r line
read -r line
printf '{"jsonrpc":"2.0","id":2,"result":{"count":%s,"args":["%s","%s","%s"]}}\n' "$#" "$1" "$2" "$3"
"#;
            let source = root.join("source");
            let server = root.join("my server");
            std::fs::write(&source, script).expect("server script");
            // Written by another process, so that no child another test forks
            // meanwhile holds it open for writing.
            let installed = std::process::Command::new("install")
                .args(["-m", "700"])
                .args([&source, &server])
                .status()
                .expect("install runs");
            assert!(installed.success());
            server.to_str().expect("UTF-8 path").to_owned()
        }

        #[tokio::test]
        async fn a_program_in_the_request_gets_its_arguments_as_they_are() {
            let mut link = connect(wire::MCP | wire::SHELL, HOLD);
            let server = install(link.root.path());
            let args = ["two  words", "$(touch made)", ""];
            let echoed = json!({"count": 3, "args": args});
            assert_eq!(link.start(1, &server, &args).await, Ok(json!({})));
            assert_eq!(link.list(2, 1).await, Ok(echoed.clone()));

            // By a bare name, found in the fixed search path.
            let args = [&[server.as_str()][..], &args].concat();
            assert_eq!(link.start(3, "sh", &args).await, Ok(json!({})));
            assert_eq!(link.list(4, 3).await, Ok(echoed));
            assert!(!link.root.path().join("made").exists());

            let params = json!({"stdio": {"command": server}});
            assert_eq!(link.ask(5, OPEN, params).await, Ok(json!({})));
            let none = json!({"count": 0, "args": ["", "", ""]});
            assert_eq!(link.list(6, 5).await, Ok(none), "no arguments");
        }

        #[tokio::test]
        async fn a_program_in_the_request_needs_mcp_and_shell() {
            for scopes in [
                wire::MCP,
                wire::SHELL,
                wire::ALL & !wire::MCP,
                wire::ALL & !wire::SHELL,
            ] {
                let mut link = connect(scopes, HOLD);
                let server = install(link.root.path());
                assert_eq!(link.start(1, &server, &[]).await, Err(-32001), "{scopes}");
                assert!(!link.root.path().join("started").exists(), "{scopes}");
            }
        }

        #[tokio::test]
        async fn malformed_programs_do_not_start() {
            let mut link = connect(wire::ALL, HOLD);
            let server = install(link.root.path());
            for params in [
                json!({"url": "stdio://one", "stdio": {"command": server}}),
                json!({"url": null, "stdio": {"command": server}}),
                json!({"url": "stdio://one", "stdio": null}),
                json!({"stdio": null}),
                json!({"stdio": server}),
                json!({"stdio": {"args": []}}),
                json!({"stdio": {"command": server, "args": null}}),
                json!({"stdio": {"command": server, "args": "x"}}),
                json!({"stdio": {"command": server, "args": [1]}}),
                json!({"stdio": {"command": server, "env": {}}}),
                json!({"stdio": {"command": server}, "cwd": "/"}),
                json!({"stdio": {"command": server, "args": ["a\nb"]}}),
                json!({"stdio": {"command": "./my server"}}),
                json!({"stdio": {"command": ""}}),
            ] {
                assert_eq!(
                    link.ask(1, OPEN, params.clone()).await,
                    Err(-32602),
                    "{params}"
                );
            }
            assert!(!link.root.path().join("started").exists());
            assert_eq!(link.relay.0.slots.available_permits(), MAX_SESSIONS);
        }

        #[tokio::test]
        async fn a_link_has_four_sessions_at_once() {
            let mut link = connect(wire::MCP, HOLD);
            for id in 1..=4 {
                assert_eq!(link.open(id, "one").await, Ok(json!({})), "{id}");
            }
            assert_eq!(link.open(5, "one").await, Err(-32002));
            assert_eq!(link.list(6, 1).await, Ok(json!({"name": "one"})));
            assert_eq!(link.open(7, "two").await, Ok(json!({})), "room again");
        }

        #[tokio::test]
        async fn an_unused_session_expires_and_makes_room() {
            let mut link = connect(wire::MCP, Duration::from_millis(100));
            assert_eq!(link.open(1, "one").await, Ok(json!({})));
            // The task that opened a session ends with its wait.
            timeout(WAIT, link.tasks.join_next())
                .await
                .expect("the session expires");
            assert_eq!(link.list(2, 1).await, Err(-32000));
            assert_eq!(link.relay.0.slots.available_permits(), MAX_SESSIONS);
        }

        #[tokio::test]
        async fn refusals_have_fixed_codes() {
            let mut denied = connect(wire::ALL & !wire::MCP, HOLD);
            assert_eq!(denied.ask(1, LIST, json!({})).await, Err(-32001));
            assert_eq!(denied.open(2, "one").await, Err(-32001));

            let mut link = connect(wire::MCP, HOLD);
            assert_eq!(link.open(1, "three").await, Err(-32001), "not named");
            for (method, params) in [
                (LIST, json!({"x": 1})),
                (LIST, json!([])),
                (OPEN, json!({})),
                (OPEN, json!({"url": "stdio://"})),
                (OPEN, json!({"url": "stdio://One"})),
                (OPEN, json!({"url": "stdio://one/x"})),
                (OPEN, json!({"url": "stdio://one", "args": []})),
                (REQUEST, json!({"session": 1})),
                (
                    REQUEST,
                    json!({"session": 1, "method": "tools/list", "params": []}),
                ),
                ("croffle/mcp.close", json!({})),
            ] {
                assert_eq!(
                    link.ask(2, method, params.clone()).await,
                    Err(-32602),
                    "{method} {params}"
                );
            }
            assert_eq!(link.open(3, "one").await, Ok(json!({})));
            let other = json!({"session": 3, "method": "resources/list", "params": null});
            assert_eq!(link.ask(4, REQUEST, other).await, Err(-32602));
            assert_eq!(link.list(5, 3).await, Err(-32000), "spent");

            // The id must be the task's, and node tools are not taken over.
            let text = json!({"jsonrpc": "2.0", "id": 7, "method": LIST}).to_string();
            assert!(link.relay.serve(6, &text, &link.tx, &mut link.tasks));
            let frame = timeout(WAIT, link.rx.recv()).await.expect("in time");
            assert!(frame.is_some_and(|frame| frame.id == 6 && frame.text.contains("-32602")));
            let shell = json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": {"name": "shell", "arguments": {"command": "echo croffle/mcp.list"}},
            })
            .to_string();
            assert!(!link.relay.serve(8, &shell, &link.tx, &mut link.tasks));
        }
    }
}
