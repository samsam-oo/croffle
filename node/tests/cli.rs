//! Runs the real `croffle-node` binary and checks its observable behavior.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output, Stdio};

const EXIT_USAGE: i32 = 64;
const USAGE: &str = "usage: croffle-node [--version | pair | run]\n";
const TOKEN: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const KEY: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

fn node() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_croffle-node"));
    command.env_clear();
    command
}

fn run(args: &[&str]) -> Output {
    node()
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("failed to spawn croffle-node")
}

fn run_with(args: &[&str], envs: &[(&str, &Path)], stdin: &str) -> Output {
    let mut child = node()
        .args(args)
        .envs(envs.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn croffle-node");
    // The node may exit before reading stdin; a closed pipe is fine then.
    let _ = child
        .stdin
        .take()
        .expect("stdin")
        .write_all(stdin.as_bytes());
    child.wait_with_output().expect("wait")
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

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).expect("UTF-8")
}

#[test]
fn version_prints_name_and_version_and_succeeds() {
    let output = run(&["--version"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        text(output.stdout),
        concat!("croffle-node ", env!("CARGO_PKG_VERSION"), "\n"),
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn other_invocations_fail_with_usage_and_no_stdout() {
    for args in [
        &[][..],
        &["--help"],
        &["serve"],
        &["--version", "extra"],
        &["pair", "https://engine.example.com/#pair=x"],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(EXIT_USAGE), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(text(output.stderr), USAGE, "{args:?}");
    }
}

#[test]
fn commands_need_their_environment() {
    let output = run(&["pair"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        text(output.stderr),
        "croffle-node: CROFFLE_NODE_STATE must name the node state file\n"
    );

    let dir = private_dir();
    let state = dir.path().join("node.state");
    let output = run_with(&["run"], &[("CROFFLE_NODE_STATE", state.as_path())], "");
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(output.stderr),
        "croffle-node: CROFFLE_NODE_ROOT must name the node working directory\n"
    );

    let root = private_dir();
    let output = run_with(
        &["run"],
        &[
            ("CROFFLE_NODE_STATE", state.as_path()),
            ("CROFFLE_NODE_ROOT", root.path()),
        ],
        "",
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(output.stderr),
        "croffle-node: no state file; pair first with `croffle-node pair`\n"
    );
}

#[test]
fn pair_reads_the_link_from_stdin_and_writes_a_private_state_file() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let engine = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .expect("timeout");
        let mut request = Vec::new();
        let mut chunk = [0u8; 1024];
        let pair = format!(r#"{{"token":"{TOKEN}","kind":"node"}}"#);
        while !String::from_utf8_lossy(&request).ends_with(&pair) {
            let read = stream.read(&mut chunk).expect("read");
            assert!(read > 0, "request ended early");
            request.extend_from_slice(&chunk[..read]);
        }
        let body = format!(r#"{{"id":12,"key":"{KEY}","kind":"node"}}"#);
        write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )
        .expect("respond");
    });

    let dir = private_dir();
    let state = dir.path().join("node.state");
    let link = format!("{origin}/#pair={TOKEN}\n");
    let output = run_with(&["pair"], &[("CROFFLE_NODE_STATE", state.as_path())], &link);
    // Check the node first: if it failed before connecting, the mock engine
    // is still waiting in `accept` and joining it would never return.
    assert_eq!(text(output.stderr), "");
    assert_eq!(output.status.code(), Some(0));
    engine.join().expect("engine");
    let stdout = text(output.stdout);
    assert_eq!(
        stdout,
        format!("paired node 12 with {origin}; approve it in the app before it can act\n")
    );
    assert!(!stdout.contains(KEY), "the key is never printed");
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&state).expect("state")).expect("json");
    assert_eq!(saved["engine"], origin.as_str());
    assert_eq!(saved["id"], 12);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&state)
            .expect("meta")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    // A second pairing refuses before reading the link or contacting anyone.
    let output = run_with(&["pair"], &[("CROFFLE_NODE_STATE", state.as_path())], &link);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(output.stderr),
        "croffle-node: the state file already exists; remove it to pair again\n"
    );
}

#[test]
fn pair_refuses_a_link_in_place_of_a_line() {
    let dir = private_dir();
    let state = dir.path().join("node.state");
    for input in ["", "not a link\n", "https://engine.example.com/#pair=x\n"] {
        let output = run_with(&["pair"], &[("CROFFLE_NODE_STATE", state.as_path())], input);
        assert_eq!(output.status.code(), Some(1), "{input:?}");
        assert!(!state.exists());
    }
}

#[cfg(unix)]
#[tokio::test]
async fn run_closes_the_link_and_exits_cleanly_on_sigterm() {
    use croffle_node::client::{Engine, State};
    use croffle_node::wire::{self, Frame};
    use futures_util::{SinkExt, StreamExt};
    use std::time::Duration;
    use tokio_tungstenite::tungstenite::Message;

    const WAIT: Duration = Duration::from_secs(10);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let dir = private_dir();
    let root = private_dir();
    let state = dir.path().join("node.state");
    State::new(Engine::parse(&origin).expect("engine"), 3, KEY.to_owned())
        .expect("state")
        .save(&state)
        .expect("save");

    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_croffle-node"))
        .arg("run")
        .env_clear()
        .env("CROFFLE_NODE_STATE", state.as_path())
        .env("CROFFLE_NODE_ROOT", root.path())
        .env("CROFFLE_NODE_SCOPES", "files")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("spawn");

    let (stream, _) = tokio::time::timeout(WAIT, listener.accept())
        .await
        .expect("node connects")
        .expect("accept");
    let mut socket = tokio_tungstenite::accept_async(stream)
        .await
        .expect("upgrade");
    let Some(Ok(Message::Binary(raw))) = socket.next().await else {
        panic!("expected the auth frame");
    };
    let auth = wire::decode(&raw).expect("frame");
    assert_eq!(
        (auth.kind.as_str(), auth.text.as_str(), auth.scopes),
        ("auth", KEY, wire::FILES)
    );
    let ready = Frame {
        kind: "ready".to_owned(),
        ..Frame::default()
    };
    socket
        .send(Message::Binary(
            wire::encode(&ready).expect("encode").into(),
        ))
        .await
        .expect("send");

    // Wait for the status line so the session is serving before the signal.
    let mut stderr = child.stderr.take().expect("stderr");
    let mut seen = Vec::new();
    let mut chunk = [0u8; 256];
    while !String::from_utf8_lossy(&seen).contains("waiting for approval") {
        let read =
            tokio::time::timeout(WAIT, tokio::io::AsyncReadExt::read(&mut stderr, &mut chunk))
                .await
                .expect("status")
                .expect("read");
        assert!(read > 0, "stderr ended early");
        seen.extend_from_slice(&chunk[..read]);
    }

    let pid = child.id().expect("pid").to_string();
    let killed = Command::new("kill")
        .args(["-TERM", &pid])
        .status()
        .expect("kill");
    assert!(killed.success());
    // Like a real engine, keep reading after the close frame: that sends the
    // close reply, and the stream must then end without a reset.
    let mut closed = false;
    loop {
        match tokio::time::timeout(WAIT, socket.next())
            .await
            .expect("node closes")
        {
            Some(Ok(Message::Close(_))) => closed = true,
            None => break,
            Some(Ok(_)) => {}
            Some(Err(error)) => panic!("{error}"),
        }
    }
    assert!(closed, "the node sends a close frame");
    // A real engine drops the connection once the handshake is done.
    drop(socket);
    let status = tokio::time::timeout(WAIT, child.wait())
        .await
        .expect("exits")
        .expect("wait");
    assert_eq!(status.code(), Some(0));
    let mut rest = Vec::new();
    tokio::io::AsyncReadExt::read_to_end(&mut stderr, &mut rest)
        .await
        .expect("stderr");
    seen.extend_from_slice(&rest);
    let log = String::from_utf8_lossy(&seen);
    assert!(log.contains("croffle-node: stopped"), "{log}");
    assert!(!log.contains(KEY), "the key is never logged");
}
