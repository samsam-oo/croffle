//! Runs the real `croffle` binary and checks its observable behavior.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output, Stdio};

const EXIT_USAGE: i32 = 64;
const TOKEN: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const KEY: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

fn croffle() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_croffle"));
    command.env_clear();
    // Windows checks access lists with the system's PowerShell.
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    command
}

fn run(args: &[&str]) -> Output {
    croffle()
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("failed to spawn croffle")
}

fn run_with(args: &[&str], envs: &[(&str, &Path)], stdin: &str) -> Output {
    let mut child = croffle()
        .args(args)
        .envs(envs.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn croffle");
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
        concat!("croffle ", env!("CARGO_PKG_VERSION"), "\n"),
    );
    assert!(output.stderr.is_empty());
}

fn help(args: &[&str]) -> String {
    let output = run(args);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let usage = text(output.stdout);
    assert!(!usage.contains("managed"));
    assert!(!usage.contains("croffle engine"));
    usage
}

#[test]
fn help_lists_public_commands_only() {
    let usage = help(&["--help"]);
    for command in ["pair", "run", "daemon", "channel"] {
        assert!(usage.contains(&format!("croffle {command} ")), "{command}");
    }
    assert!(!usage.contains("croffle node"));
    assert!(!usage.contains("daemon run"));
    assert_eq!(usage.contains("--computer-use"), cfg!(target_os = "macos"));
    let channel = help(&["channel", "--help"]);
    assert!(channel.contains("say"));
    assert!(channel.contains("react"));
    assert!(channel.contains("recent"));
}

#[test]
fn channel_outside_a_turn_fails_without_echoing_the_message() {
    let output = run(&["channel", "say", "telegram", TOKEN]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let error = text(output.stderr);
    assert!(!error.contains(TOKEN));
    #[cfg(unix)]
    assert!(error.contains("not inside a Croffle AI turn"));
}

#[test]
fn channel_usage_errors_keep_the_channel_exit_code_and_hide_arguments() {
    let output = run(&["channel", "recent", "telegram", TOKEN]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let error = text(output.stderr);
    assert!(error.contains("croffle channel"));
    assert!(!error.contains(TOKEN));
}

#[test]
fn other_invocations_fail_with_usage_and_no_stdout() {
    let usage = help(&["--help"]);
    for args in [
        &[][..],
        &["serve"],
        &["engine", "pair", "node"],
        &["--help", "extra"],
        &["--version", "extra"],
        &["node"],
        &["node", "--help"],
        &["node", "pair"],
        &["node", "run"],
        &["node", "managed"],
        &["pair", "https://engine.example.com/#pair=x"],
        &["pair", "--no-daemon", "--computer-use"],
        &["run", "--computer-use", "extra"],
        &["run", "--computer-use=/opt/cua-driver"],
        &["managed", "extra"],
        &["daemon"],
        &["daemon", "run"],
        &["daemon", "stop"],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(EXIT_USAGE), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(text(output.stderr), usage, "{args:?}");
    }
}

/// The variable that locates the default state file on this platform.
const BASE_ENV: &str = if cfg!(windows) {
    "LOCALAPPDATA"
} else {
    "HOME"
};

#[test]
fn commands_need_their_environment() {
    let output = run(&["pair"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        text(output.stderr),
        format!(
            "croffle node: {BASE_ENV} is not set to an absolute path, so there is no default \
             state file; set CROFFLE_NODE_STATE to an absolute file path\n"
        )
    );

    let output = run_with(
        &["pair"],
        &[("CROFFLE_NODE_STATE", Path::new("node.state"))],
        "",
    );
    assert_eq!(
        text(output.stderr),
        "croffle node: CROFFLE_NODE_STATE must be an absolute file path\n"
    );

    let dir = private_dir();
    let state = dir.path().join("node.state");
    let output = run_with(
        &["run"],
        &[
            ("HOME", dir.path()),
            ("USERPROFILE", dir.path()),
            ("CROFFLE_NODE_STATE", state.as_path()),
        ],
        "",
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(output.stderr),
        format!(
            "croffle node: no state file; pair first with `croffle pair` (state file {})\n",
            state.display()
        )
    );
}

/// `--computer-use` is macOS only; elsewhere it is refused before any other
/// check, with the plain `run` way to configure a driver.
#[cfg(not(target_os = "macos"))]
#[test]
fn computer_use_flag_is_refused_off_macos() {
    for args in [
        &["run", "--computer-use"][..],
        &["pair", "--computer-use"],
        &["daemon", "install", "--computer-use"],
    ] {
        let dir = private_dir();
        let state = dir.path().join("node.state");
        let output = run_with(args, &[("CROFFLE_NODE_STATE", state.as_path())], "");
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(
            text(output.stderr),
            "croffle node: --computer-use is only available on macOS; elsewhere set \
             CROFFLE_CUA_DRIVER to the absolute path of cua-driver and start with \
             `croffle run`\n",
            "{args:?}"
        );
    }
}

/// On macOS, `run --computer-use` fails the start, before the state file
/// and the app are looked at, when the screen scope is left out. An
/// exported `CROFFLE_CUA_DRIVER` neither enables it nor is mentioned.
#[cfg(target_os = "macos")]
#[test]
fn computer_use_flag_needs_the_screen_scope_whatever_the_driver_setting() {
    let dir = private_dir();
    let state = dir.path().join("node.state");
    let driver = dir.path().join("cua-driver");
    std::fs::write(&driver, "#!/bin/sh\n").expect("driver");
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&driver, std::fs::Permissions::from_mode(0o700)).expect("chmod");
    }
    let output = run_with(
        &["run", "--computer-use"],
        &[
            ("CROFFLE_NODE_STATE", state.as_path()),
            ("HOME", dir.path()),
            ("CROFFLE_NODE_SCOPES", Path::new("shell,files")),
            ("CROFFLE_CUA_DRIVER", driver.as_path()),
        ],
        "",
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        text(output.stderr),
        "croffle node: --computer-use needs the screen scope; leave CROFFLE_NODE_SCOPES unset \
         or add screen to it\n"
    );
}

/// On macOS, whatever is named `CuaDriver.app` beside the real executable is
/// the app used, also through a link and from another directory; a broken
/// one fails the start instead of falling back to `/Applications`.
#[cfg(target_os = "macos")]
#[test]
fn a_broken_app_beside_the_node_fails_the_start() {
    let bundle = private_dir();
    let elsewhere = private_dir();
    let executable = bundle.path().join("croffle");
    std::fs::copy(env!("CARGO_BIN_EXE_croffle"), &executable).expect("copy");
    std::fs::create_dir(bundle.path().join("CuaDriver.app")).expect("app");
    let link = elsewhere.path().join("croffle");
    std::os::unix::fs::symlink(&executable, &link).expect("symlink");
    for program in [&executable, &link] {
        let output = Command::new(program)
            .args(["run", "--computer-use"])
            .env_clear()
            .env("CROFFLE_NODE_STATE", elsewhere.path().join("node.state"))
            .env("HOME", elsewhere.path())
            .current_dir(elsewhere.path())
            .stdin(Stdio::null())
            .output()
            .expect("failed to spawn croffle");
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(
            text(output.stderr),
            "croffle node: --computer-use needs the CuaDriver.app beside croffle \
             unmodified and signed by Cua (com.trycua.driver, team YCK386LBJ7); unpack \
             Croffle's macOS bundle again\n"
        );
    }
}

/// A one-shot engine that pairs node `id` and returns the request it got.
fn mock_engine(id: i64) -> (String, std::thread::JoinHandle<()>) {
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
        let body = format!(r#"{{"id":{id},"key":"{KEY}","kind":"node"}}"#);
        write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )
        .expect("respond");
    });
    (origin, engine)
}

/// What `pair` says when it leaves the start to the user.
const NOT_RUNNING: &str = "croffle node: not running yet; start it with `croffle run`, or in the \
                           background with `croffle daemon install`\n";

/// Pairs through a mock engine with `envs`, without a background service,
/// and returns the output.
fn pair_with(envs: &[(&str, &Path)], id: i64) -> (String, Output) {
    let (origin, engine) = mock_engine(id);
    // Clipboard tools and PowerShell may add surrounding line breaks.
    let link = format!("{origin}/#pair={TOKEN}\r\n\r\n");
    let output = run_with(&["pair", "--no-daemon"], envs, &link);
    // Check the node first: if it failed before connecting, the mock engine
    // is still waiting in `accept` and joining it would never return.
    assert_eq!(text(output.stderr.clone()), NOT_RUNNING);
    assert_eq!(output.status.code(), Some(0));
    engine.join().expect("engine");
    (origin, output)
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).expect("meta").permissions().mode() & 0o777
}

#[test]
fn pair_reads_the_link_from_stdin_and_writes_a_private_state_file() {
    let dir = private_dir();
    let state = dir.path().join("node.state");
    let envs = [("CROFFLE_NODE_STATE", state.as_path())];
    let (origin, output) = pair_with(&envs, 12);
    let stdout = text(output.stdout);
    assert_eq!(
        stdout,
        format!(
            "paired node 12 with {origin}; approve it in the app before it can act\nstate saved \
             in {}\n",
            state.display()
        )
    );
    assert!(!stdout.contains(KEY), "the key is never printed");
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&state).expect("state")).expect("json");
    assert_eq!(saved["engine"], origin.as_str());
    assert_eq!(saved["id"], 12);
    #[cfg(unix)]
    assert_eq!(mode(&state), 0o600);

    // A second pairing refuses before reading the link or contacting anyone.
    let link = format!("{origin}/#pair={TOKEN}\n");
    let output = run_with(&["pair"], &envs, &link);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(output.stderr),
        format!(
            "croffle node: this node is already paired; run it in the background with `croffle \
             daemon install`, or, to pair it again, remove the node in the app, delete the state \
             file, and run `croffle pair` (state file {})\n",
            state.display()
        )
    );
}

/// A bad program list is refused at the start and never shown, as it may hold
/// secrets.
#[test]
fn run_refuses_bad_mcp_programs() {
    let dir = private_dir();
    let state = dir.path().join("node.state");
    let (_, output) = pair_with(&[("CROFFLE_NODE_STATE", state.as_path())], 13);
    assert!(output.status.success());
    let programs = r#"{"files": {"command": "relative", "args": ["hush"]}}"#;
    let output = run_with(
        &["run"],
        &[
            ("CROFFLE_NODE_STATE", state.as_path()),
            ("HOME", dir.path()),
            ("USERPROFILE", dir.path()),
            ("CROFFLE_NODE_SCOPES", Path::new("mcp")),
            ("CROFFLE_NODE_MCP_STDIO", Path::new(programs)),
        ],
        "",
    );
    assert_eq!(output.status.code(), Some(1));
    let stderr = text(output.stderr);
    assert!(
        stderr.starts_with("croffle node: invalid CROFFLE_NODE_MCP_STDIO: "),
        "{stderr}"
    );
    assert!(!stderr.contains("hush"), "{stderr}");
}

/// The default state file below a home directory on this Unix platform.
#[cfg(unix)]
fn default_state(home: &Path) -> std::path::PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/croffle/node.state")
    } else {
        home.join(".config/croffle/node.state")
    }
}

#[cfg(unix)]
#[test]
fn pair_and_run_use_the_private_default_state_file() {
    let home = private_dir();
    let state = default_state(home.path());
    let dir = state.parent().expect("dir");

    // `run` before pairing points at `pair` and creates nothing.
    let output = run_with(&["run"], &[("HOME", home.path())], "");
    assert_eq!(
        text(output.stderr),
        format!(
            "croffle node: no state file; pair first with `croffle pair` (state file {})\n",
            state.display()
        )
    );
    assert_eq!(
        std::fs::read_dir(home.path()).expect("home").count(),
        0,
        "nothing created"
    );

    let (origin, output) = pair_with(&[("HOME", home.path())], 7);
    assert_eq!(
        text(output.stdout),
        format!(
            "paired node 7 with {origin}; approve it in the app before it can act\nstate saved \
             in {}\n",
            state.display()
        )
    );
    assert_eq!(mode(&state), 0o600);
    // Every directory the node created is private.
    let mut created = dir.to_owned();
    while created != home.path() {
        assert_eq!(mode(&created), 0o700, "{}", created.display());
        created.pop();
    }

    let output = run_with(&["pair"], &[("HOME", home.path())], "");
    assert_eq!(
        text(output.stderr),
        format!(
            "croffle node: this node is already paired; run it in the background with `croffle \
             daemon install`, or, to pair it again, remove the node in the app, delete the state \
             file, and run `croffle pair` (state file {})\n",
            state.display()
        )
    );

    // A loosened directory or file is refused, naming the file.
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o644)).expect("chmod");
    let output = run_with(&["run"], &[("HOME", home.path())], "");
    assert_eq!(
        text(output.stderr),
        format!(
            "croffle node: the state file must be accessible only by its owner (chmod 600) \
             (state file {})\n",
            state.display()
        )
    );
    std::fs::remove_file(&state).expect("remove");
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o777)).expect("chmod");
    let output = run_with(&["pair"], &[("HOME", home.path())], "");
    assert_eq!(
        text(output.stderr),
        format!(
            "croffle node: the state file's directory must not be writable by group or others \
             (state file {})\n",
            state.display()
        )
    );
    assert!(!state.exists());
}

#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn pair_prefers_an_absolute_xdg_config_home() {
    let home = private_dir();
    let config = private_dir();
    let (_, output) = pair_with(
        &[("HOME", home.path()), ("XDG_CONFIG_HOME", config.path())],
        8,
    );
    let state = config.path().join("croffle/node.state");
    assert!(text(output.stdout).ends_with(&format!("state saved in {}\n", state.display())));
    assert_eq!(mode(&state), 0o600);
    assert_eq!(mode(state.parent().expect("dir")), 0o700);
    assert_eq!(std::fs::read_dir(home.path()).expect("home").count(), 0);
}

#[test]
fn pair_refuses_a_link_in_place_of_a_line() {
    let dir = private_dir();
    let state = dir.path().join("node.state");
    for input in [
        "",
        "not a link\n",
        "https://engine.example.com/#pair=x\n",
        "https://engine.example.com/#pair=x\nsecond line\n",
    ] {
        let output = run_with(&["pair"], &[("CROFFLE_NODE_STATE", state.as_path())], input);
        assert_eq!(output.status.code(), Some(1), "{input:?}");
        assert!(!state.exists());
    }
}

#[cfg(unix)]
#[tokio::test]
async fn run_closes_the_link_and_exits_cleanly_on_sigterm() {
    use croffle_node::client::{Engine, State};
    use croffle_node::paths::{Platform, StatePath};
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
    let state = StatePath::resolve(Platform::CURRENT, |name| {
        (name == "HOME").then(|| dir.path().as_os_str().to_owned())
    })
    .expect("state path");
    state.prepare(true).expect("directory");
    State::new(Engine::parse(&origin).expect("engine"), 3, KEY.to_owned())
        .expect("state")
        .save(state.file())
        .expect("save");

    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_croffle"))
        .arg("run")
        .env_clear()
        .env("HOME", dir.path())
        .env("CROFFLE_NODE_SCOPES", "files,screen")
        .env("CROFFLE_CUA_DRIVER", "relative-secret/cua-driver")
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
        ("auth", KEY, wire::FILES | wire::SCREEN)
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
    assert!(log.contains("croffle node: stopped"), "{log}");
    // One Computer Use summary that never echoes a relative driver value.
    assert_eq!(
        log.matches(
            "croffle node: computer use off: CROFFLE_CUA_DRIVER is not an absolute path; set it \
             to the absolute path of the cua-driver executable\n"
        )
        .count(),
        1,
        "{log}"
    );
    assert_eq!(log.matches("computer use").count(), 1, "{log}");
    assert!(!log.contains("relative-secret"), "{log}");
    assert!(!log.contains(KEY), "the key is never logged");
}
