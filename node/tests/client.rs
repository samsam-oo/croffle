//! Engine link tests against mock engines on loopback: pairing over HTTP,
//! the protected state file, and the node WebSocket protocol.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use croffle_node::client::{self, Engine, State};
use croffle_node::host;
use croffle_node::wire::{self, Frame};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, Role};

const TOKEN: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const KEY: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const WAIT: Duration = Duration::from_secs(10);

#[path = "client/update.rs"]
mod update;

async fn bind() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    (listener, origin)
}

/// Reads one HTTP request (head and `Content-Length` body) as text.
async fn read_request(stream: &mut TcpStream) -> String {
    let mut raw = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = stream.read(&mut chunk).await.expect("read");
        assert!(read > 0, "request ended early");
        raw.extend_from_slice(&chunk[..read]);
        let text = String::from_utf8_lossy(&raw).to_string();
        if let Some(end) = text.find("\r\n\r\n") {
            let length = text[..end]
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().expect("length"))
                })
                .unwrap_or(0);
            if raw.len() >= end + 4 + length {
                return text;
            }
        }
    }
}

/// Serves one pairing request with `status` and `body`; returns the request.
fn pair_engine(listener: TcpListener, status: &'static str, body: String) -> JoinHandle<String> {
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        let request = read_request(&mut stream).await;
        let response = format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\nlocation: http://127.0.0.1:1/\r\n\
             content-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).await.expect("write");
        request
    })
}

#[tokio::test]
async fn pairing_asks_for_a_node_and_accepts_only_node_keys() {
    let (listener, origin) = bind().await;
    let engine = pair_engine(
        listener,
        "200 OK",
        format!(r#"{{"id":5,"key":"{KEY}","kind":"node"}}"#),
    );
    let state = client::pair(&format!("{origin}/#pair={TOKEN}"))
        .await
        .expect("paired");
    assert_eq!(state.id(), 5);
    assert_eq!(state.engine().origin(), origin);
    let request = timeout(WAIT, engine)
        .await
        .expect("engine answers")
        .expect("engine");
    let lower = request.to_ascii_lowercase();
    assert!(
        request.starts_with("POST /api/pair HTTP/1.1\r\n"),
        "{request}"
    );
    assert!(lower.contains("content-type: application/json\r\n"));
    assert!(!lower.contains("origin:"), "a node is not a browser");
    assert!(!lower.contains("authorization:"));
    assert!(
        request.ends_with(&format!(
            "\r\n\r\n{{\"token\":\"{TOKEN}\",\"kind\":\"node\"}}"
        )),
        "{request}"
    );

    let (listener, origin) = bind().await;
    let engine = pair_engine(
        listener,
        "200 OK",
        format!(r#"{{"id":6,"key":"{KEY}","kind":"device"}}"#),
    );
    let refused = client::pair(&format!("{origin}/#pair={TOKEN}")).await;
    assert_eq!(refused, Err("the engine sent an invalid pairing response"));
    let request = timeout(WAIT, engine)
        .await
        .expect("engine answers")
        .expect("engine");
    assert!(request.ends_with(r#","kind":"node"}"#), "{request}");
}

#[tokio::test]
async fn pairing_fails_on_refusals_redirects_and_bad_answers() {
    for (status, body, expected) in [
        (
            "401 Unauthorized",
            r#"{"error":"unauthorized"}"#.to_owned(),
            "the pairing link is invalid, expired, already used, or not for a node; create a \
             new node link in the app and try again",
        ),
        ("302 Found", String::new(), "the engine refused pairing"),
        (
            "200 OK",
            r#"{"id":1,"key":"short","kind":"node"}"#.to_owned(),
            "the engine sent an invalid pairing response",
        ),
        (
            "200 OK",
            "x".repeat(5000),
            "the engine sent an invalid pairing response",
        ),
    ] {
        let (listener, origin) = bind().await;
        let engine = pair_engine(listener, status, body);
        let result = client::pair(&format!("{origin}/#pair={TOKEN}")).await;
        assert_eq!(result, Err(expected), "{status}");
        timeout(WAIT, engine)
            .await
            .expect("engine answers")
            .expect("engine");
    }
    // Plain http to a public name never leaves the machine.
    assert!(
        client::pair(&format!("http://engine.example.com/#pair={TOKEN}"))
            .await
            .is_err()
    );
}

struct Paths {
    home: tempfile::TempDir,
    state: PathBuf,
}

impl Paths {
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_croffle"));
        command
            .env_clear()
            .env("HOME", self.home.path())
            .env("USERPROFILE", self.home.path())
            .env("TOKIO_WORKER_THREADS", "2")
            .kill_on_drop(true);
        #[cfg(windows)]
        for name in ["SystemRoot", "COMPUTERNAME"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command
    }

    fn run(&self, origin: &str, scopes: Option<&str>) -> Child {
        save(&self.state, origin);
        let mut command = self.command();
        command.arg("run").env("CROFFLE_NODE_STATE", &self.state);
        if let Some(scopes) = scopes {
            command.env("CROFFLE_NODE_SCOPES", scopes);
        }
        command.spawn().expect("spawn")
    }
}

/// A fresh directory that only its owner can write, as the node requires
/// for its state file, whatever the umask.
fn private_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))
            .expect("chmod");
    }
    dir
}

fn paths() -> Paths {
    let home = private_dir();
    Paths {
        state: home.path().join("node.state"),
        home,
    }
}

fn save(path: &Path, origin: &str) {
    let engine = Engine::parse(origin).expect("engine");
    State::new(engine, 4, KEY.to_owned())
        .expect("state")
        .save(path)
        .expect("saved");
}

#[test]
fn state_file_is_fresh_private_and_checked_on_load() {
    let paths = paths();
    save(&paths.state, "https://engine.example.com");
    let loaded = State::load(&paths.state).expect("loaded");
    assert_eq!(loaded.id(), 4);
    assert_eq!(loaded.engine().origin(), "https://engine.example.com");
    assert_eq!(
        State::check_new(&paths.state),
        Err(
            "this node is already paired; run it in the background with `croffle daemon \
             install`, or, to pair it again, remove the node in the app, delete the state file, \
             and run `croffle pair`"
        )
    );
    let engine = Engine::parse("https://engine.example.com").expect("engine");
    let again = State::new(engine, 9, KEY.to_owned()).expect("state");
    assert!(again.save(&paths.state).is_err(), "never replaced");
    assert_eq!(State::load(&paths.state).expect("loaded").id(), 4);
    assert!(State::load(Path::new("relative.state")).is_err());
}

#[cfg(unix)]
#[test]
fn state_file_refuses_loose_permissions_and_links() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let paths = paths();
    save(&paths.state, "https://engine.example.com");
    let mode = fs::metadata(&paths.state)
        .expect("meta")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);

    fs::set_permissions(&paths.state, fs::Permissions::from_mode(0o640)).expect("chmod");
    assert!(State::load(&paths.state).is_err());
    fs::set_permissions(&paths.state, fs::Permissions::from_mode(0o600)).expect("chmod");

    let link = paths.state.with_file_name("link.state");
    std::os::unix::fs::symlink(&paths.state, &link).expect("symlink");
    assert_eq!(
        State::load(&link).map(|_| ()),
        Err("the state file must be a regular file, not a link")
    );

    let dir = paths.state.parent().expect("dir").to_owned();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o777)).expect("chmod");
    assert!(State::load(&paths.state).is_err());
    assert!(State::check_new(&dir.join("other.state")).is_err());
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("chmod");
}

type Socket = WebSocketStream<TcpStream>;

async fn accept(listener: &TcpListener) -> Socket {
    let (stream, _) = timeout(WAIT, listener.accept())
        .await
        .expect("node connects")
        .expect("accept");
    tokio_tungstenite::accept_async(stream)
        .await
        .expect("upgrade")
}

/// [`accept`] as an engine whose upgrade response has `headers`, each with
/// the value `1`.
async fn accept_announcing(listener: &TcpListener, headers: &[&str]) -> Socket {
    let (mut stream, _) = timeout(WAIT, listener.accept())
        .await
        .expect("node connects")
        .expect("accept");
    let request = read_request(&mut stream).await;
    let key = request
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("sec-websocket-key")
                .then(|| value.trim())
        })
        .expect("websocket key");
    let mut response = format!(
        "HTTP/1.1 101 Switching Protocols\r\nconnection: Upgrade\r\nupgrade: websocket\r\n\
         sec-websocket-accept: {}\r\n",
        derive_accept_key(key.as_bytes())
    );
    for header in headers {
        response.push_str(header);
        response.push_str(": 1\r\n");
    }
    response.push_str("\r\n");
    stream.write_all(response.as_bytes()).await.expect("write");
    WebSocketStream::from_raw_socket(stream, Role::Server, None).await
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

/// Reads until the node ends the link, answering its close frame as a real
/// engine does, then drops the connection.
async fn finish(mut socket: Socket) {
    while let Some(Ok(_)) = timeout(WAIT, socket.next()).await.expect("link ends") {}
}

async fn send(socket: &mut Socket, frame: Frame) {
    let raw = wire::encode(&frame).expect("encode");
    socket
        .send(Message::Binary(raw.into()))
        .await
        .expect("send");
}

fn frame(kind: &str, id: u64, text: &str, scopes: u32) -> Frame {
    Frame {
        kind: kind.to_owned(),
        id,
        text: text.to_owned(),
        scopes,
        ..Frame::default()
    }
}

/// Exercise the link with an isolated home and a portable shutdown signal:
/// closing the desktop app's pipe requests a graceful stop on every OS.
async fn start(paths: &Paths, origin: &str, scopes: u32) -> (ChildStdin, Child) {
    let mut node = paths
        .command()
        .arg("managed")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn");
    let mut input = node.stdin.take().expect("stdin");
    let home = paths.home.path().canonicalize().expect("canonical home");
    let request = json!({"origin": origin, "key": KEY, "root": home, "scopes": scopes});
    input
        .write_all(format!("{request}\n").as_bytes())
        .await
        .expect("start");
    (input, node)
}

async fn exit_code(mut node: Child) -> Option<i32> {
    timeout(WAIT, node.wait())
        .await
        .expect("node exits")
        .expect("wait")
        .code()
}

async fn expect_auth(socket: &mut Socket, scopes: u32) {
    let auth = next_frame(socket).await;
    assert_eq!(auth, frame("auth", 0, KEY, scopes));
}

/// The mock engines above announce nothing, like engines from before host
/// names, and get an `auth` without one; this one takes it.
#[tokio::test]
async fn host_name_goes_only_to_an_engine_that_takes_it() {
    let paths = paths();
    let (listener, origin) = bind().await;
    let (stop, node) = start(&paths, &origin, wire::FILES).await;
    let mut socket = accept_announcing(&listener, &[wire::HOSTNAME_HEADER]).await;
    let auth = next_frame(&mut socket).await;
    assert_eq!(
        auth,
        Frame {
            hostname: host::name(),
            ..frame("auth", 0, KEY, wire::FILES)
        }
    );
    drop(stop);
    finish(socket).await;
    assert_eq!(exit_code(node).await, Some(0));
}

/// Engines from before the `mcp` scope drop a link that offers it, so they
/// get the other scopes only.
#[tokio::test]
async fn mcp_is_offered_only_to_an_engine_that_knows_it() {
    let cases: [(&[&str], u32); 2] = [
        (&[], wire::FILES),
        (&[wire::MCP_HEADER], wire::FILES | wire::MCP),
    ];
    for (headers, offered) in cases {
        let paths = paths();
        let (listener, origin) = bind().await;
        let (stop, node) = start(&paths, &origin, wire::FILES | wire::MCP).await;
        let mut socket = accept_announcing(&listener, headers).await;
        expect_auth(&mut socket, offered).await;
        drop(stop);
        finish(socket).await;
        assert_eq!(exit_code(node).await, Some(0));
    }
}

/// The real program offers `mcp` when `CROFFLE_NODE_SCOPES` is unset, and an
/// explicit list without it opts out, even where the engine takes it.
#[tokio::test]
async fn run_offers_mcp_unless_an_explicit_scope_list_leaves_it_out() {
    let screen = if cfg!(target_os = "macos") {
        wire::SCREEN
    } else {
        0
    };
    let cases = [
        (None, wire::SHELL | wire::FILES | wire::MCP | screen),
        (Some("shell,files"), wire::SHELL | wire::FILES),
    ];
    for (scopes, offered) in cases {
        let paths = paths();
        let (listener, origin) = bind().await;
        let mut node = paths.run(&origin, scopes);
        let mut socket = accept_announcing(&listener, &[wire::MCP_HEADER]).await;
        expect_auth(&mut socket, offered).await;
        node.kill().await.expect("kill");
    }
}

async fn tool(socket: &mut Socket, id: u64, name: &str, arguments: Value) -> (Value, Vec<u8>) {
    let params = json!({"name": name, "arguments": arguments});
    send_task(socket, id, "tools/call", params).await;
    let frame = next_frame(socket).await;
    let kind = match name {
        "read_file" | "write_file" | "shell" | "shell_start" | "shell_poll" | "shell_stop" => {
            "result"
        }
        _ => "file_result",
    };
    assert_eq!((frame.kind.as_str(), frame.id), (kind, id));
    let response: Value = serde_json::from_str(&frame.text).expect("json");
    assert_eq!(response["id"], id);
    (response, frame.data)
}

#[tokio::test]
async fn run_refuses_an_unusable_home_instead_of_sharing_another_directory() {
    let paths = paths();
    let (listener, origin) = bind().await;
    save(&paths.state, &origin);
    let root = paths.home.path().ancestors().last().expect("root");
    let missing = paths.home.path().join("missing");
    for home in [Path::new("relative"), missing.as_path(), root] {
        let mut command = paths.command();
        command
            .arg("run")
            .env("HOME", home)
            .env("USERPROFILE", home)
            .env("CROFFLE_NODE_STATE", &paths.state);
        let output = timeout(WAIT, command.output())
            .await
            .expect("node exits")
            .expect("run");
        assert_eq!(output.status.code(), Some(1));
        let message = String::from_utf8(output.stderr).expect("message");
        assert!(message.contains("home folder"), "{message}");
    }
    assert!(
        timeout(Duration::from_millis(50), listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn run_starts_in_the_home_and_keeps_the_state_and_hidden_files_private() {
    let paths = paths();
    let home = paths.home.path();
    // The node's own files beside its state file are as private as that.
    let private = [".env", "node.state.daemon", "node.state.log"];
    for name in private {
        std::fs::write(home.join(name), "private").expect("file");
    }
    let (listener, origin) = bind().await;
    let mut node = paths.run(&origin, Some("shell,files"));
    let mut socket = accept(&listener).await;
    let scopes = wire::SHELL | wire::FILES;
    expect_auth(&mut socket, scopes).await;
    send(&mut socket, frame("ready", 0, "", scopes)).await;

    let command = json!({"command": "echo hello > note"});
    let (ran, _) = tool(&mut socket, 1, "shell", command).await;
    assert_eq!(ran["result"]["isError"], false, "{ran}");
    let note = std::fs::read_to_string(home.join("note")).expect("note");
    assert_eq!(note.trim(), "hello");
    let (read, _) = tool(&mut socket, 2, "read_file", json!({"path": "note"})).await;
    assert_eq!(read["result"]["content"][0]["text"], note);

    let mut id = 3;
    for path in private.into_iter().chain(["node.state", "node.state.lock"]) {
        for (name, args) in [
            ("read_file", json!({"path": path})),
            ("write_file", json!({"path": path, "content": "changed"})),
            (
                "read_file_chunk",
                json!({"path": path, "offset": 0, "length": 4}),
            ),
        ] {
            let (reply, data) = tool(&mut socket, id, name, args).await;
            assert_eq!(reply["result"]["isError"], true, "{name} {path}");
            assert!(data.is_empty());
            id += 1;
        }
    }
    node.kill().await.expect("kill");
    assert_eq!(State::load(&paths.state).expect("state").id(), 4);
    for name in private {
        assert_eq!(std::fs::read(home.join(name)).expect("file"), b"private");
    }
}

/// A background command goes on while the link is down, ends when the
/// engine's grant no longer has the shell, and ends with the program.
#[cfg(unix)]
#[tokio::test]
async fn background_commands_outlive_the_link_but_not_the_grant_or_the_node() {
    let paths = paths();
    let (listener, origin) = bind().await;
    let (stop, node) = start(&paths, &origin, wire::SHELL).await;
    let link = async |scopes| {
        let mut socket = accept(&listener).await;
        expect_auth(&mut socket, wire::SHELL).await;
        send(&mut socket, frame("ready", 0, "", scopes)).await;
        socket
    };
    let alive = |name: &str| {
        let pid = std::fs::read_to_string(paths.home.path().join(name)).expect("pid");
        std::process::Command::new("kill")
            .args(["-0", pid.trim()])
            .stderr(std::process::Stdio::null())
            .status()
            .expect("kill")
            .success()
    };
    let state = |answer: &Value| {
        let text = answer["result"]["content"][0]["text"]
            .as_str()
            .expect("text");
        serde_json::from_str::<Value>(text).expect("json")["state"].clone()
    };
    let begin = |id: &str, name: &str| json!({"id": id, "command": format!("echo $$ > {name}.new && mv {name}.new {name}; sleep 60")});
    let written = async |name: &str| {
        let path = paths.home.path().join(name);
        timeout(WAIT, async {
            while !path.exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("pid file");
    };

    let mut socket = link(wire::SHELL).await;
    let first = "1".repeat(32);
    tool(&mut socket, 1, "shell_start", begin(&first, "first")).await;
    written("first").await;
    drop(socket);
    let mut socket = link(wire::SHELL).await;
    let poll = json!({"id": first, "tail": 0});
    let (answer, _) = tool(&mut socket, 2, "shell_poll", poll).await;
    assert_eq!(state(&answer), "running");
    assert!(alive("first"));

    drop(socket);
    let mut socket = link(wire::FILES).await;
    let (answer, _) = tool(&mut socket, 3, "shell_stop", json!({"id": first})).await;
    assert_eq!(state(&answer), "stopped");
    assert!(!alive("first"));

    drop(socket);
    let mut socket = link(wire::SHELL).await;
    let second = "2".repeat(32);
    tool(&mut socket, 4, "shell_start", begin(&second, "second")).await;
    written("second").await;
    assert!(alive("second"));
    drop(stop);
    while let Some(Ok(_)) = timeout(WAIT, socket.next()).await.expect("node closes") {}
    drop(socket);
    assert_eq!(exit_code(node).await, Some(0));
    assert!(!alive("second"));
}

#[tokio::test]
async fn run_imports_only_recognized_files_from_a_hidden_agent_home() {
    let paths = paths();
    let agent = paths.home.path().join(".hermes");
    std::fs::create_dir(&agent).expect("agent");
    std::fs::write(agent.join("SOUL.md"), "hello").expect("soul");
    std::fs::write(agent.join("history.jsonl"), "chat").expect("history");
    std::fs::write(agent.join("auth.json"), "private").expect("private");
    let (listener, origin) = bind().await;
    let mut node = paths.run(&origin, Some("files"));
    let mut socket = accept(&listener).await;
    expect_auth(&mut socket, wire::FILES).await;
    send(&mut socket, frame("ready", 0, "", wire::FILES)).await;

    let (_, data) = tool(&mut socket, 1, "discover_bot_import", json!({})).await;
    assert_eq!(
        serde_json::from_slice::<Value>(&data).expect("discovery"),
        json!({"folders": [".hermes"], "truncated": false})
    );
    let list = json!({"folder": ".hermes", "history": false});
    let (_, data) = tool(&mut socket, 2, "list_bot_import", list).await;
    assert_eq!(
        serde_json::from_slice::<Value>(&data).expect("manifest"),
        json!({"files": [{"path": "SOUL.md", "size": 5}]})
    );
    let chunk = |path, history| json!({"folder": ".hermes", "path": path, "history": history, "offset": 1, "length": 3});
    let read = "read_bot_import_chunk";
    let (reply, data) = tool(&mut socket, 3, read, chunk("SOUL.md", false)).await;
    assert_eq!(reply["result"]["content"][0]["text"], "5");
    assert_eq!(data, b"ell");
    for (id, (name, args)) in (4..).zip([
        (read, chunk("auth.json", true)),
        (read, chunk("history.jsonl", false)),
        (
            "read_file_chunk",
            json!({"path": ".hermes/SOUL.md", "offset": 0, "length": 5}),
        ),
    ]) {
        let (reply, data) = tool(&mut socket, id, name, args).await;
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        assert!(data.is_empty());
    }
    node.kill().await.expect("kill");
}

#[tokio::test]
async fn serves_tasks_within_granted_and_local_scopes_and_stops_gracefully() {
    let paths = paths();
    let (listener, origin) = bind().await;
    let (stop, node) = start(&paths, &origin, wire::FILES).await;
    let mut socket = accept(&listener).await;
    expect_auth(&mut socket, wire::FILES).await;
    // The engine grants everything; locally only files are offered.
    send(
        &mut socket,
        frame("ready", 0, "", wire::SHELL | wire::FILES | wire::SCREEN),
    )
    .await;

    let list = r#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#;
    send(&mut socket, frame("task", 7, list, 0)).await;
    let result = next_frame(&mut socket).await;
    assert_eq!((result.kind.as_str(), result.id), ("result", 7));
    let response: serde_json::Value = serde_json::from_str(&result.text).expect("json");
    assert_eq!(response["jsonrpc"], "2.0");
    assert_eq!(response["id"], 7);

    let marker = paths.home.path().join("marker");
    let shell = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 8,
        "method": "tools/call",
        "params": {"name": "shell", "arguments": {"command": "echo hi > marker"}},
    })
    .to_string();
    send(&mut socket, frame("task", 8, &shell, 0)).await;
    let result = next_frame(&mut socket).await;
    assert_eq!((result.kind.as_str(), result.id), ("result", 8));
    let response: serde_json::Value = serde_json::from_str(&result.text).expect("json");
    assert!(
        response["result"]["isError"] == true || response.get("error").is_some(),
        "shell is not offered locally: {response}"
    );
    assert!(!marker.exists(), "the command must not run");

    drop(stop);
    // Reading on after the close frame sends the close reply; the stream
    // must then end without a reset.
    let mut closed = false;
    loop {
        match timeout(WAIT, socket.next()).await.expect("node closes") {
            Some(Ok(Message::Close(_))) => closed = true,
            None => break,
            Some(Ok(_)) => {}
            Some(Err(error)) => panic!("{error}"),
        }
    }
    assert!(closed, "the node sends a close frame");
    // A real engine drops the connection once the handshake is done.
    drop(socket);
    assert_eq!(exit_code(node).await, Some(0));
}

#[tokio::test]
async fn pending_node_reconnects_when_the_grant_changes() {
    let paths = paths();
    let (listener, origin) = bind().await;
    let (stop, node) = start(&paths, &origin, wire::SHELL | wire::FILES).await;

    let mut socket = accept(&listener).await;
    expect_auth(&mut socket, wire::SHELL | wire::FILES).await;
    send(&mut socket, frame("ready", 0, "", 0)).await;
    let grant_changed = CloseFrame {
        code: CloseCode::Again,
        reason: "".into(),
    };
    socket.close(Some(grant_changed)).await.expect("close");
    finish(socket).await;

    let mut socket = accept(&listener).await;
    expect_auth(&mut socket, wire::SHELL | wire::FILES).await;
    send(&mut socket, frame("ready", 0, "", wire::SHELL)).await;
    // A different grant without a close also forces a fresh link.
    send(&mut socket, frame("ready", 0, "", wire::FILES)).await;
    finish(socket).await;
    let mut socket = accept(&listener).await;
    expect_auth(&mut socket, wire::SHELL | wire::FILES).await;

    drop(stop);
    finish(socket).await;
    assert_eq!(exit_code(node).await, Some(0));
}

/// Screen streams need the scope both offered locally and granted by the
/// engine; otherwise `open` is answered with `close` and nothing starts,
/// whatever the platform's screen source.
#[tokio::test]
async fn screen_needs_the_local_offer_and_the_grant() {
    for (offered, granted) in [
        (wire::FILES | wire::SCREEN, wire::FILES),
        (wire::FILES, wire::FILES | wire::SCREEN),
    ] {
        let paths = paths();
        let (listener, origin) = bind().await;
        let (stop, node) = start(&paths, &origin, offered).await;
        let mut socket = accept(&listener).await;
        expect_auth(&mut socket, offered).await;
        send(&mut socket, frame("ready", 0, "", granted)).await;
        send(&mut socket, frame("open", 5, "", 0)).await;
        assert_eq!(next_frame(&mut socket).await, frame("close", 5, "", 0));
        drop(stop);
        finish(socket).await;
        assert_eq!(exit_code(node).await, Some(0));
    }
}

#[tokio::test]
async fn rejected_key_stops_the_node() {
    let paths = paths();
    let (listener, origin) = bind().await;
    let (_stop, node) = start(&paths, &origin, wire::FILES).await;
    let mut socket = accept(&listener).await;
    expect_auth(&mut socket, wire::FILES).await;
    let rejected = CloseFrame {
        code: CloseCode::Policy,
        reason: "".into(),
    };
    socket.close(Some(rejected)).await.expect("close");
    finish(socket).await;
    assert_eq!(exit_code(node).await, Some(1));
}

#[tokio::test]
async fn protocol_violations_end_the_link_and_retry() {
    let paths = paths();
    let (listener, origin) = bind().await;
    let (stop, node) = start(&paths, &origin, wire::FILES).await;
    let mut socket = accept(&listener).await;
    expect_auth(&mut socket, wire::FILES).await;
    socket
        .send(Message::Text("ready".into()))
        .await
        .expect("send");
    finish(socket).await;
    // The node drops the link and retries after the first backoff step.
    let mut socket = accept(&listener).await;
    expect_auth(&mut socket, wire::FILES).await;
    drop(stop);
    finish(socket).await;
    assert_eq!(exit_code(node).await, Some(0));
}

/// A loopback MCP server naming its sessions `s1`, `s2`, and so on. Its one
/// tool has a long description and never answers a call. The receiver gets
/// the name of each session the node ends.
async fn mcp_server() -> (String, mpsc::UnboundedReceiver<String>) {
    let (listener, origin) = bind().await;
    let (ended, sessions) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut opened = 0;
        loop {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let request = read_request(&mut stream).await;
            let session = request
                .lines()
                .find_map(|line| line.strip_prefix("mcp-session-id: "))
                .unwrap_or_default()
                .to_owned();
            if request.starts_with("DELETE ") {
                ended.send(session).expect("test listens");
            }
            let body = request.split_once("\r\n\r\n").map_or("", |(_, body)| body);
            let message: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
            let (header, result) = match message["method"].as_str() {
                Some("initialize") => {
                    opened += 1;
                    let version = &message["params"]["protocolVersion"];
                    let result = serde_json::json!({
                        "protocolVersion": version,
                        "capabilities": {"tools": {}},
                        "serverInfo": {"name": "mock", "version": "1"},
                    });
                    (format!("mcp-session-id: s{opened}\r\n"), result)
                }
                Some("tools/list") => {
                    let description = "x".repeat(wire::MAX_TEXT);
                    let tool = serde_json::json!({"name": "slow", "description": description});
                    (String::new(), serde_json::json!({ "tools": [tool] }))
                }
                Some("tools/call") => {
                    tokio::spawn(async move {
                        // Until the node gives up and closes the connection.
                        let _ = stream.read(&mut [0u8; 1]).await;
                    });
                    continue;
                }
                _ => {
                    let accepted = "HTTP/1.1 202 Accepted\r\ncontent-length: 0\r\n\r\n";
                    let _ = stream.write_all(accepted.as_bytes()).await;
                    continue;
                }
            };
            let body = serde_json::json!({"jsonrpc": "2.0", "id": message["id"], "result": result})
                .to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n{header}\
                 content-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes()).await;
        }
    });
    (format!("{origin}/mcp"), sessions)
}

async fn send_task(socket: &mut Socket, id: u64, method: &str, params: serde_json::Value) {
    let text = serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
        .to_string();
    send(socket, frame("task", id, &text, 0)).await;
}

/// The kind of the next frame, which answers task `id`, and its response.
async fn response(socket: &mut Socket, id: u64) -> (String, serde_json::Value) {
    let frame = next_frame(socket).await;
    assert_eq!(frame.id, id);
    let response: serde_json::Value = serde_json::from_str(&frame.text).expect("json");
    assert_eq!(response["id"], id);
    (frame.kind, response)
}

/// MCP sessions need the `mcp` scope alone, run beside other tasks, and end
/// with their link.
#[tokio::test]
async fn mcp_sessions_run_beside_other_tasks_and_end_with_the_link() {
    let paths = paths();
    let (listener, origin) = bind().await;
    let (url, mut ended) = mcp_server().await;
    let (stop, node) = start(&paths, &origin, wire::MCP).await;
    let mut socket = accept_announcing(&listener, &[wire::MCP_HEADER]).await;
    expect_auth(&mut socket, wire::MCP).await;
    send(&mut socket, frame("ready", 0, "", wire::MCP)).await;

    for id in 1..=3 {
        let open = serde_json::json!({ "url": url });
        send_task(&mut socket, id, "croffle/mcp.open", open).await;
        let (kind, opened) = response(&mut socket, id).await;
        assert_eq!(kind, "result");
        assert_eq!(opened["result"], serde_json::json!({}), "{opened}");
    }

    let list = serde_json::json!({"session": 1, "method": "tools/list", "params": null});
    send_task(&mut socket, 4, "croffle/mcp.request", list).await;
    let (kind, listed) = response(&mut socket, 4).await;
    assert_eq!(kind, "mcp_result");
    assert_eq!(listed["result"]["tools"][0]["name"], "slow");
    let session = timeout(WAIT, ended.recv()).await.expect("session ends");
    assert_eq!(session.as_deref(), Some("s1"));

    let call = serde_json::json!({
        "session": 2,
        "method": "tools/call",
        "params": {"name": "slow", "arguments": {}},
    });
    send_task(&mut socket, 5, "croffle/mcp.request", call).await;
    send_task(&mut socket, 6, "ping", serde_json::json!({})).await;
    let (kind, pong) = response(&mut socket, 6).await;
    assert_eq!(kind, "result");
    assert_eq!(pong["result"], serde_json::json!({}));

    // One session is in use and one still waits.
    let again = CloseFrame {
        code: CloseCode::Again,
        reason: "".into(),
    };
    socket.close(Some(again)).await.expect("close");
    finish(socket).await;
    let mut left = Vec::new();
    for _ in 0..2 {
        let session = timeout(WAIT, ended.recv()).await.expect("session ends");
        left.extend(session);
    }
    left.sort();
    assert_eq!(left, ["s2", "s3"]);

    let mut socket = accept_announcing(&listener, &[wire::MCP_HEADER]).await;
    expect_auth(&mut socket, wire::MCP).await;
    send(&mut socket, frame("ready", 0, "", wire::MCP)).await;
    let list = serde_json::json!({"session": 3, "method": "tools/list", "params": null});
    send_task(&mut socket, 7, "croffle/mcp.request", list).await;
    let (_, refused) = response(&mut socket, 7).await;
    assert_eq!(refused["error"]["code"], -32000, "{refused}");
    drop(stop);
    finish(socket).await;
    assert_eq!(exit_code(node).await, Some(0));
}
