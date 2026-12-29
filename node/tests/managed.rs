//! Runs `croffle managed` as the desktop app does, over pipes, against
//! mock engines on loopback.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use croffle_node::wire::{self, Frame};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, Role};

const TOKEN: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const KEY: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const WAIT: Duration = Duration::from_secs(10);

const BAD_INPUT: i32 = 65;
const BAD_FOLDER: i32 = 66;

/// A throwaway home folder with a folder to share.
struct Home {
    dir: tempfile::TempDir,
    root: PathBuf,
}

fn home() -> Home {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("croffle-work");
    std::fs::create_dir(&root).expect("folder");
    Home { dir, root }
}

fn command(home: &Home) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_croffle"));
    command
        .arg("managed")
        .env_clear()
        .env("HOME", home.dir.path())
        .env("USERPROFILE", home.dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    command
}

/// The running node, seen from the app.
struct Node {
    child: Child,
    stdin: ChildStdin,
    stdout: Lines<BufReader<ChildStdout>>,
}

impl Node {
    async fn start(mut command: Command, input: &str) -> Self {
        let mut child = command.spawn().expect("spawn");
        let mut stdin = child.stdin.take().expect("stdin");
        stdin.write_all(input.as_bytes()).await.expect("input");
        let stdout = BufReader::new(child.stdout.take().expect("stdout")).lines();
        Self {
            child,
            stdin,
            stdout,
        }
    }

    /// The next line on stdout, or `None` at its end.
    async fn line(&mut self) -> Option<Value> {
        let line = timeout(WAIT, self.stdout.next_line())
            .await
            .expect("node writes")
            .expect("UTF-8 line")?;
        Some(serde_json::from_str(&line).expect("JSON line"))
    }

    async fn expect_state(&mut self, state: &str) {
        assert_eq!(self.line().await, Some(json!({ "state": state })));
    }

    /// Waits until the node ends by itself, checks that it logged no secret,
    /// and returns its exit status.
    async fn ended(mut self) -> Option<i32> {
        let status = timeout(WAIT, self.child.wait())
            .await
            .expect("node ends")
            .expect("wait");
        let mut log = String::new();
        let mut stderr = self.child.stderr.take().expect("stderr");
        stderr.read_to_string(&mut log).await.expect("UTF-8 log");
        assert!(!log.contains(TOKEN) && !log.contains(KEY), "{log}");
        status.code()
    }

    /// Ends the app's side, as its exit or crash does.
    async fn abandon(self) -> Option<i32> {
        let Self {
            mut child,
            stdin,
            // Still open, so that the end of stdin is what ends the node.
            stdout: _stdout,
        } = self;
        drop(stdin);
        timeout(WAIT, child.wait())
            .await
            .expect("node ends with the app")
            .expect("wait")
            .code()
    }
}

fn pair_line(origin: &str) -> String {
    format!("{}\n", json!({"origin": origin, "token": TOKEN}))
}

/// The line of a setup from before scopes could be chosen: files alone.
fn run_line(origin: &str, root: &Path) -> String {
    format!("{}\n", json!({"origin": origin, "key": KEY, "root": root}))
}

fn scoped_line(origin: &str, root: &Path, scopes: u32) -> String {
    let run = json!({"origin": origin, "key": KEY, "root": root, "scopes": scopes});
    format!("{run}\n")
}

async fn bind() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    (listener, origin)
}

async fn connection(listener: &TcpListener) -> TcpStream {
    let (stream, _) = timeout(WAIT, listener.accept())
        .await
        .expect("node connects")
        .expect("accept");
    stream
}

/// Reads one HTTP request until it ends with `end`.
async fn read_until(stream: &mut TcpStream, end: &str) -> String {
    let mut raw = Vec::new();
    let mut chunk = [0u8; 1024];
    while !raw.ends_with(end.as_bytes()) {
        let read = timeout(WAIT, stream.read(&mut chunk))
            .await
            .expect("node sends")
            .expect("read");
        assert!(read > 0, "request ended early");
        raw.extend_from_slice(&chunk[..read]);
    }
    String::from_utf8(raw).expect("UTF-8 request")
}

type Socket = WebSocketStream<TcpStream>;

/// Accepts a link of a node that offers `files` alone.
async fn accept(listener: &TcpListener) -> Socket {
    accept_offer(listener, wire::FILES).await
}

/// Accepts a link as an engine that takes the `mcp` scope, and checks that
/// the node offers exactly `scopes`.
async fn accept_offer(listener: &TcpListener, scopes: u32) -> Socket {
    let mut stream = connection(listener).await;
    let request = read_until(&mut stream, "\r\n\r\n").await;
    let key = request
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("sec-websocket-key")
                .then(|| value.trim())
        })
        .expect("websocket key");
    let response = format!(
        "HTTP/1.1 101 Switching Protocols\r\nconnection: Upgrade\r\nupgrade: websocket\r\n\
         sec-websocket-accept: {}\r\n{}: 1\r\n\r\n",
        derive_accept_key(key.as_bytes()),
        wire::MCP_HEADER,
    );
    stream.write_all(response.as_bytes()).await.expect("write");
    let mut socket = WebSocketStream::from_raw_socket(stream, Role::Server, None).await;
    let auth = next_frame(&mut socket).await;
    assert_eq!(
        (auth.kind.as_str(), auth.text.as_str(), auth.scopes),
        ("auth", KEY, scopes)
    );
    socket
}

/// The next frame from the node, skipping keepalives.
async fn next_frame(socket: &mut Socket) -> Frame {
    loop {
        match timeout(WAIT, socket.next()).await.expect("node sends") {
            Some(Ok(Message::Binary(raw))) => return wire::decode(&raw).expect("valid frame"),
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            other => panic!("unexpected message: {other:?}"),
        }
    }
}

async fn send(socket: &mut Socket, frame: Frame) {
    let raw = wire::encode(&frame).expect("encode");
    socket
        .send(Message::Binary(raw.into()))
        .await
        .expect("send");
}

async fn grant(socket: &mut Socket, scopes: u32) {
    let ready = Frame {
        kind: "ready".to_owned(),
        scopes,
        ..Frame::default()
    };
    send(socket, ready).await;
}

/// Closes the link as the engine does and waits until the node let go.
async fn close(mut socket: Socket, code: CloseCode) {
    let reason = CloseFrame {
        code,
        reason: "".into(),
    };
    socket.close(Some(reason)).await.expect("close");
    while let Some(Ok(_)) = timeout(WAIT, socket.next()).await.expect("link ends") {}
}

/// Sends one JSON-RPC task and returns its response frame.
async fn task(socket: &mut Socket, id: u64, method: &str, params: Value) -> Frame {
    let text = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    let task = Frame {
        kind: "task".to_owned(),
        id,
        text: text.to_string(),
        ..Frame::default()
    };
    send(socket, task).await;
    next_frame(socket).await
}

async fn ask(socket: &mut Socket, id: u64, method: &str, params: Value) -> Value {
    let frame = task(socket, id, method, params).await;
    assert_eq!((frame.kind.as_str(), frame.id), ("result", id));
    serde_json::from_str(&frame.text).expect("JSON response")
}

async fn call(socket: &mut Socket, id: u64, tool: &str, arguments: Value) -> Value {
    let params = json!({"name": tool, "arguments": arguments});
    ask(socket, id, "tools/call", params).await
}

/// The names in the answer to `tools/list`.
async fn tools(socket: &mut Socket, id: u64) -> Vec<String> {
    let tools = ask(socket, id, "tools/list", json!({})).await;
    tools["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|tool| tool["name"].as_str().expect("name").to_owned())
        .collect()
}

#[tokio::test]
async fn pairing_answers_with_the_key_and_leaves_nothing_behind() {
    let home = home();
    let (listener, origin) = bind().await;
    let mut node = Node::start(command(&home), &pair_line(&origin)).await;
    let mut stream = connection(&listener).await;
    let body = format!(r#"{{"token":"{TOKEN}","kind":"node"}}"#);
    let request = read_until(&mut stream, &body).await;
    assert!(request.starts_with("POST /api/pair HTTP/1.1\r\n"));
    let answer = json!({"id": 12, "key": KEY, "kind": "node"}).to_string();
    let response = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{answer}",
        answer.len()
    );
    stream.write_all(response.as_bytes()).await.expect("write");
    assert_eq!(node.line().await, Some(json!({"id": 12, "key": KEY})));
    assert_eq!(node.line().await, None, "one line only");
    assert_eq!(node.ended().await, Some(0));
    let left: Vec<_> = std::fs::read_dir(home.dir.path())
        .expect("home")
        .map(|entry| entry.expect("entry").path())
        .collect();
    assert_eq!(left, [home.root.as_path()]);
}

#[tokio::test]
async fn refused_pairing_fails_without_output() {
    let home = home();
    let (listener, origin) = bind().await;
    let mut node = Node::start(command(&home), &pair_line(&origin)).await;
    let mut stream = connection(&listener).await;
    read_until(&mut stream, "}").await;
    stream
        .write_all(b"HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\n\r\n")
        .await
        .expect("write");
    assert_eq!(node.line().await, None);
    assert_eq!(node.ended().await, Some(1));
}

/// Neither the engine's grant nor exported settings of a node set up by hand
/// add anything to the files of the one folder when only those were chosen.
#[tokio::test]
async fn only_files_are_served_whatever_the_engine_and_environment_say() {
    let home = home();
    let state = home.dir.path().join("node.state");
    std::fs::write(&state, "by hand").expect("state");
    std::fs::write(home.dir.path().join("private"), "private").expect("file");
    let (listener, origin) = bind().await;
    let mut command = command(&home);
    command
        .env("CROFFLE_NODE_STATE", &state)
        .env("CROFFLE_NODE_SCOPES", "shell,files,screen,browser,mcp")
        .env("CROFFLE_NODE_MCP_STDIO", "not JSON")
        .env("CROFFLE_CUA_DRIVER", env!("CARGO_BIN_EXE_croffle"))
        .env("CROFFLE_AGENT_BROWSER", env!("CARGO_BIN_EXE_croffle"))
        .env("CROFFLE_BROWSER_PROFILES", home.dir.path())
        .env("CROFFLE_VNC_PORT", "5900");
    let mut node = Node::start(command, &run_line(&origin, &home.root)).await;
    node.expect_state("connecting").await;
    let mut socket = accept(&listener).await;
    grant(&mut socket, wire::ALL).await;
    node.expect_state("ready").await;

    let write = json!({"path": "note", "content": "hello"});
    let written = call(&mut socket, 1, "write_file", write).await;
    assert_eq!(written["result"]["isError"], false, "{written}");
    let note = std::fs::read_to_string(home.root.join("note")).expect("note");
    assert_eq!(note, "hello");
    node.expect_state("busy").await;
    node.expect_state("ready").await;

    let names = tools(&mut socket, 2).await;
    assert_eq!(
        names,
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
    let denied = [
        ("shell", json!({"command": "echo hi > marker"})),
        ("computer", json!({"action": {"type": "left_click"}})),
        (
            "computer_observe",
            json!({"action": {"type": "screenshot"}}),
        ),
        ("browser", json!({"bot_id": 1, "action": {"type": "read"}})),
        ("read_file", json!({"path": "../private"})),
    ];
    for (id, (tool, arguments)) in (3..).zip(denied) {
        let refused = call(&mut socket, id, tool, arguments).await;
        assert_eq!(refused["result"]["isError"], true, "{tool}: {refused}");
    }
    assert!(!home.root.join("marker").exists());
    let servers = ask(&mut socket, 8, "croffle/mcp.list", json!({})).await;
    assert_eq!(servers["error"]["code"], -32001, "{servers}");
    let open = Frame {
        kind: "open".to_owned(),
        id: 9,
        ..Frame::default()
    };
    send(&mut socket, open).await;
    assert_eq!(next_frame(&mut socket).await.kind, "close");

    assert_eq!(node.abandon().await, Some(0));
    let kept = std::fs::read_to_string(&state).expect("state");
    assert_eq!(kept, "by hand");
}

/// Everything in the home folder: a missing browser or driver keeps nothing
/// else from working, and the file tools leave alone what is not the user's
/// own files.
#[tokio::test]
async fn every_scope_is_served_in_the_home_folder() {
    let home = home();
    let root = home.dir.path().canonicalize().expect("canonical");
    std::fs::write(root.join(".env"), "secret").expect("file");
    let state = home.root.join("node.state");
    std::fs::write(&state, "by hand").expect("state");
    let (listener, origin) = bind().await;
    let mut command = command(&home);
    command
        .env("CROFFLE_NODE_STATE", &state)
        .env("CROFFLE_NODE_SCOPES", "none")
        .env("CROFFLE_NODE_MCP_STDIO", "not JSON")
        .env("CROFFLE_CUA_DRIVER", home.root.join("missing"));
    let line = scoped_line(&origin, &root, wire::ALL);
    let mut node = Node::start(command, &line).await;
    node.expect_state("connecting").await;
    let mut socket = accept_offer(&listener, wire::ALL).await;
    grant(&mut socket, wire::ALL).await;
    node.expect_state("ready").await;

    let names = tools(&mut socket, 1).await;
    assert_eq!(
        names,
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
    let shell = json!({"command": "echo hello > note"});
    let ran = call(&mut socket, 2, "shell", shell).await;
    assert_eq!(ran["result"]["isError"], false, "{ran}");
    let note = call(&mut socket, 3, "read_file", json!({"path": "note"})).await;
    let text = note["result"]["content"][0]["text"].as_str();
    assert_eq!(text.map(str::trim), Some("hello"), "{note}");
    let write = json!({"path": "croffle-work/new", "content": "x"});
    let written = call(&mut socket, 4, "write_file", write).await;
    assert_eq!(written["result"]["isError"], false, "{written}");
    for (id, path) in (5..).zip([".env", ".zshrc", "croffle-work/node.state"]) {
        let write = json!({"path": path, "content": "x"});
        for (tool, arguments) in [("read_file", json!({"path": path})), ("write_file", write)] {
            let refused = call(&mut socket, id, tool, arguments).await;
            assert_eq!(refused["result"]["isError"], true, "{tool} {path}");
        }
    }
    let servers = ask(&mut socket, 8, "croffle/mcp.list", json!({})).await;
    assert_eq!(servers["result"], json!({"stdio": []}), "{servers}");

    assert_eq!(node.abandon().await, Some(0));
    assert!(!root.join(".zshrc").exists());
    assert_eq!(std::fs::read(&state).expect("state"), b"by hand");
}

#[tokio::test]
async fn bot_import_discovers_agent_homes_but_not_other_protected_folders() {
    let home = home();
    let root = home.dir.path().canonicalize().expect("canonical");
    for folder in [
        ".hermes",
        ".openclaw",
        ".openmanus",
        "OpenManus",
        ".ssh",
        "Documents/.hermes",
        "Library",
        "Documents/PowerShell",
        "Private",
        "Documents/Bell",
    ] {
        let path = root.join(folder);
        std::fs::create_dir_all(&path).expect("folder");
        std::fs::write(path.join("SOUL.md"), "private").expect("soul");
    }
    let maus = root.join(".openmausbot");
    std::fs::create_dir(&maus).expect("folder");
    let bots = json!([{"id": "bot_a", "name": "Fake Bird", "soul": "Sing"}]);
    std::fs::write(maus.join("bots.json"), bots.to_string()).expect("bots");
    let (listener, origin) = bind().await;
    let mut command = command(&home);
    command.env("XDG_CONFIG_HOME", root.join("Private"));
    let mut node = Node::start(command, &run_line(&origin, &root)).await;
    node.expect_state("connecting").await;
    let mut socket = accept(&listener).await;
    grant(&mut socket, wire::FILES).await;
    node.expect_state("ready").await;

    let params = json!({"name": "discover_bot_import", "arguments": {}});
    let frame = task(&mut socket, 1, "tools/call", params).await;
    assert_eq!((frame.kind.as_str(), frame.id), ("file_result", 1));
    assert_eq!(
        serde_json::from_slice::<Value>(&frame.data).expect("folders"),
        json!({
            "folders": [".hermes", ".openclaw", ".openmanus", "Documents/Bell", "OpenManus"],
            "truncated": false
        })
    );
    let params = json!({"name": "discover_openmausbot", "arguments": {}});
    let frame = task(&mut socket, 2, "tools/call", params).await;
    assert_eq!((frame.kind.as_str(), frame.id), ("file_result", 2));
    assert_eq!(
        serde_json::from_slice::<Value>(&frame.data).expect("bots"),
        json!({
            "bots": [{"folder": ".openmausbot/bot_a", "name": "Fake Bird"}],
            "truncated": false
        })
    );
    assert_eq!(node.abandon().await, Some(0));
}

/// What was not chosen stays off even when the engine grants it.
#[tokio::test]
async fn a_wider_grant_adds_nothing_to_the_chosen_scopes() {
    let home = home();
    let (listener, origin) = bind().await;
    let line = scoped_line(&origin, &home.root, wire::SHELL | wire::BROWSER);
    let mut node = Node::start(command(&home), &line).await;
    node.expect_state("connecting").await;
    let mut socket = accept_offer(&listener, wire::SHELL | wire::BROWSER).await;
    grant(&mut socket, wire::ALL).await;
    node.expect_state("ready").await;
    assert_eq!(
        tools(&mut socket, 1).await,
        ["shell", "shell_start", "shell_poll", "shell_stop"]
    );
    let write = json!({"path": "note", "content": "x"});
    let refused = call(&mut socket, 2, "write_file", write).await;
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    assert!(!home.root.join("note").exists());
    let import = json!({
        "folder": ".hermes", "path": "SOUL.md", "history": false, "offset": 0, "length": 10
    });
    let refused = call(&mut socket, 3, "read_bot_import_chunk", import).await;
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    let servers = ask(&mut socket, 4, "croffle/mcp.list", json!({})).await;
    assert_eq!(servers["error"]["code"], -32001, "{servers}");
    assert_eq!(node.abandon().await, Some(0));
}

#[tokio::test]
async fn states_follow_the_grant_until_the_key_is_rejected() {
    let home = home();
    let (listener, origin) = bind().await;
    let mut node = Node::start(command(&home), &run_line(&origin, &home.root)).await;
    node.expect_state("connecting").await;
    // A grant of nothing this node offers is as good as none.
    let mut socket = accept(&listener).await;
    grant(&mut socket, wire::SHELL | wire::SCREEN).await;
    node.expect_state("waiting").await;
    close(socket, CloseCode::Again).await;
    node.expect_state("connecting").await;

    let mut socket = accept(&listener).await;
    grant(&mut socket, wire::FILES).await;
    node.expect_state("ready").await;
    close(socket, CloseCode::Policy).await;
    node.expect_state("rejected").await;
    assert_eq!(node.line().await, None);
    assert_eq!(node.ended().await, Some(1));
}

/// Whatever the node waits for, it ends with the app.
#[tokio::test]
async fn the_node_ends_when_the_app_is_gone() {
    let home = home();

    let (listener, origin) = bind().await;
    let node = Node::start(command(&home), &pair_line(&origin)).await;
    let _pairing = connection(&listener).await;
    assert!(node.abandon().await.is_some(), "while pairing");

    let (listener, origin) = bind().await;
    let node = Node::start(command(&home), &run_line(&origin, &home.root)).await;
    let _silent = connection(&listener).await;
    assert_eq!(node.abandon().await, Some(0), "while connecting");

    let (listener, origin) = bind().await;
    let node = Node::start(command(&home), &run_line(&origin, &home.root)).await;
    let _unanswered = accept(&listener).await;
    assert_eq!(node.abandon().await, Some(0), "before the grant");

    let (listener, origin) = bind().await;
    let node = Node::start(command(&home), &run_line(&origin, &home.root)).await;
    drop(connection(&listener).await);
    drop(connection(&listener).await);
    assert_eq!(node.abandon().await, Some(0), "while waiting to retry");
}

/// More input also ends the node: the app only ever sends one line.
#[tokio::test]
async fn unexpected_input_stops_the_node() {
    let home = home();
    let (listener, origin) = bind().await;
    let input = run_line(&origin, &home.root);
    let mut node = Node::start(command(&home), &input).await;
    let _socket = accept(&listener).await;
    node.stdin.write_all(input.as_bytes()).await.expect("input");
    assert_eq!(node.ended().await, Some(0));
}

#[tokio::test]
async fn bad_input_is_refused_before_anything_starts() {
    let home = home();
    let origin = "https://engine.example.com";
    let run = run_line(origin, &home.root);
    for input in [
        "\n".to_owned(),
        format!("{TOKEN}\n"),
        scoped_line(origin, &home.root, 0),
        scoped_line(origin, &home.root, wire::ALL + 1),
        format!("{}{run}", " ".repeat(16 * 1024)),
        pair_line("http://engine.example.com"),
        pair_line("https://engine.example.com/app"),
    ] {
        let mut node = Node::start(command(&home), &input).await;
        assert_eq!(node.line().await, None, "{input}");
        assert_eq!(node.ended().await, Some(BAD_INPUT), "{input}");
    }
    // A line the app did not finish.
    let node = Node::start(command(&home), run.trim_end()).await;
    assert_eq!(node.abandon().await, Some(BAD_INPUT));
}

/// Exit status 69 is what the app reads as an unsupported system.
#[cfg(not(target_os = "macos"))]
#[tokio::test]
async fn screen_setup_is_for_macos_only() {
    let home = home();
    for step in ["status", "driver"] {
        let input = format!("{}\n", json!({ "screen_setup": step }));
        let mut node = Node::start(command(&home), &input).await;
        assert_eq!(node.line().await, None, "{step}");
        assert_eq!(node.ended().await, Some(69), "{step}");
    }
}

#[tokio::test]
async fn unsafe_folders_are_refused_without_connecting() {
    let home = home();
    let hidden = home.dir.path().join(".config").join("croffle");
    std::fs::create_dir_all(&hidden).expect("hidden");
    let missing = home.root.join("missing");
    let program = Path::new(env!("CARGO_BIN_EXE_croffle"));
    let canonical = home.dir.path().canonicalize().expect("canonical");
    // The home folder itself, but not by its own path.
    let around = canonical.join("croffle-work").join("..");
    let (listener, origin) = bind().await;
    for folder in [
        canonical.parent().expect("folder"),
        around.as_path(),
        hidden.as_path(),
        missing.as_path(),
        Path::new("croffle-work"),
        program.parent().expect("directory"),
    ] {
        let mut node = Node::start(command(&home), &run_line(&origin, folder)).await;
        node.expect_state("error").await;
        assert_eq!(node.line().await, None);
        assert_eq!(node.ended().await, Some(BAD_FOLDER), "{folder:?}");
    }
    let contacted = timeout(Duration::from_millis(50), listener.accept()).await;
    assert!(contacted.is_err(), "the engine was contacted");
}

/// A key must not end up in a file, so stdout has to be a pipe.
#[cfg(unix)]
#[tokio::test]
async fn output_to_a_file_is_refused() {
    let home = home();
    let path = home.dir.path().join("out");
    let file = std::fs::File::create(&path).expect("file");
    let mut command = command(&home);
    command.stdout(file);
    let status = timeout(WAIT, command.status())
        .await
        .expect("ends")
        .expect("status");
    assert_eq!(status.code(), Some(64));
    assert_eq!(std::fs::read(&path).expect("file"), b"");
}
