//! The background service on Linux, with stand-ins for `systemctl` and
//! `loginctl`. Every `croffle` here gets an empty environment, a temporary
//! home, and a `PATH` with nothing but those, so that no test can reach the
//! real service manager.
#![cfg(target_os = "linux")]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};

use croffle_node::client::{Engine, State};
use serde_json::{Value, json};

#[path = "../provider/src/test_program.rs"]
mod test_program;

const TOKEN: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const KEY: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const SECRET: &str = "hush-hush";
const RUNNING: &str = "running in the background; it starts again when this computer starts \
                       (croffle daemon status)\n";
const RUNNING_SIGNED_IN: &str =
    "running in the background; it starts again when you sign in (croffle daemon status)\n";
const NOT_RUNNING: &str = "croffle node: not running yet; start it with `croffle run`, or in the \
                           background with `croffle daemon install`\n";

/// A home of its own, with stand-ins that append their name and arguments to
/// `calls` and then run the shell code in `<name>.then`.
struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let home = Self { dir };
        for name in ["bin", "run"] {
            fs::create_dir(home.path(name)).expect("directory");
        }
        private(home.dir.path());
        for name in ["systemctl", "loginctl"] {
            let program = home.path("bin").join(name);
            let root = home.dir.path().display();
            test_program::program(
                &program,
                &format!(
                    "#!/bin/sh\necho \"{name} $*\" >> '{root}/calls'\n. '{root}/{name}.then'\n"
                ),
            );
            home.then(name, "exit 0");
        }
        home
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn then(&self, name: &str, code: &str) {
        fs::write(self.path(&format!("{name}.then")), code).expect("stand-in");
    }

    fn state(&self) -> PathBuf {
        self.path(".config/croffle/node.state")
    }

    fn settings(&self) -> PathBuf {
        self.path(".config/croffle/node.state.daemon")
    }

    fn unit(&self) -> PathBuf {
        self.path(".config/systemd/user/croffle.service")
    }

    /// The recorded calls since the last time.
    fn calls(&self) -> Vec<String> {
        let calls = fs::read_to_string(self.path("calls")).unwrap_or_default();
        let _ = fs::remove_file(self.path("calls"));
        calls.lines().map(str::to_owned).collect()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_croffle"));
        command
            .args(args)
            .env_clear()
            .env("HOME", self.dir.path())
            .env("PATH", self.path("bin"))
            .env("XDG_RUNTIME_DIR", self.path("run"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn croffle(&self, args: &[&str], envs: &[(&str, &str)]) -> Output {
        self.command(args)
            .envs(envs.iter().copied())
            .output()
            .expect("croffle")
    }

    /// Pairs through a mock engine.
    fn pair(&self, flags: &[&str], envs: &[(&str, &str)]) -> (String, Output) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let origin = format!("http://{}", listener.local_addr().expect("addr"));
        let mut child = self
            .command(&[&["pair"], flags].concat())
            .envs(envs.iter().copied())
            .stdin(Stdio::piped())
            .spawn()
            .expect("croffle");
        writeln!(child.stdin.take().expect("stdin"), "{origin}/#pair={TOKEN}").expect("link");
        let (mut stream, _) = listener.accept().expect("accept");
        let mut request = Vec::new();
        let mut chunk = [0u8; 1024];
        while !request.ends_with(br#""kind":"node"}"#) {
            let read = stream.read(&mut chunk).expect("read");
            assert!(read > 0, "request ended early");
            request.extend_from_slice(&chunk[..read]);
        }
        let body = format!(r#"{{"id":7,"key":"{KEY}","kind":"node"}}"#);
        write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )
        .expect("respond");
        (origin, child.wait_with_output().expect("wait"))
    }

    /// Saves a pairing with an engine that is never contacted, in `state`.
    fn paired(&self, state: &Path) {
        fs::create_dir_all(state.parent().expect("directory")).expect("directory");
        private(state.parent().expect("directory"));
        let engine = Engine::parse("http://127.0.0.1:9").expect("engine");
        State::new(engine, 7, KEY.to_owned())
            .expect("state")
            .save(state)
            .expect("saved");
    }
}

fn private(path: &Path) {
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("chmod");
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).expect("meta").permissions().mode() & 0o777
}

fn text(bytes: &[u8]) -> &str {
    str::from_utf8(bytes).expect("UTF-8")
}

fn succeeded(output: &Output) -> &str {
    assert_eq!(text(&output.stderr), "");
    assert_eq!(output.status.code(), Some(0));
    text(&output.stdout)
}

fn failed(output: &Output) -> &str {
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "");
    text(&output.stderr)
}

fn saved(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).expect("settings")).expect("json")
}

fn install_calls() -> Vec<String> {
    let uid = {
        use std::os::unix::fs::MetadataExt;
        fs::metadata("/proc/self").expect("proc").uid()
    };
    vec![
        format!("loginctl --no-ask-password enable-linger {uid}"),
        "systemctl --user daemon-reload".to_owned(),
        "systemctl --user enable croffle.service".to_owned(),
        "systemctl --user restart croffle.service".to_owned(),
    ]
}

#[test]
fn pair_installs_and_starts_the_service_without_showing_secrets() {
    let home = Home::new();
    let programs = format!(r#"{{"a":{{"command":"/bin/a","args":["{SECRET}"]}}}}"#);
    let (origin, output) = home.pair(
        &[],
        &[
            ("CROFFLE_NODE_MCP_STDIO", &programs),
            ("CROFFLE_VNC_PORT", ""),
            ("CROFFLE_UNKNOWN", "x"),
            ("CROFFLE_NODE_STATE", ""),
            ("LANG", "C"),
        ],
    );
    let state = home.state();
    assert_eq!(
        succeeded(&output),
        format!(
            "paired node 7 with {origin}; approve it in the app before it can act\nstate saved \
             in {}\n{RUNNING}",
            state.display()
        )
    );
    assert_eq!(home.calls(), install_calls());
    assert_eq!(mode(&state), 0o600);
    assert_eq!(mode(&home.settings()), 0o600);
    assert_eq!(
        saved(&home.settings()),
        json!({
            "computer_use": false,
            "env": {
                "PATH": home.path("bin"),
                "CROFFLE_NODE_STATE": state,
                "CROFFLE_NODE_MCP_STDIO": programs,
                "CROFFLE_VNC_PORT": "",
            },
        })
    );
    let unit = fs::read_to_string(home.unit()).expect("unit");
    assert!(
        unit.contains(&format!(
            "\nExecStart=\"{}\" daemon run \"{}\"\n",
            env!("CARGO_BIN_EXE_croffle"),
            state.display()
        )),
        "{unit}"
    );
    assert!(!unit.contains(SECRET) && !unit.contains(KEY), "{unit}");
    // Nothing temporary stays behind.
    assert_eq!(
        fs::read_dir(state.parent().expect("dir"))
            .expect("dir")
            .count(),
        2
    );
}

#[test]
fn a_failed_installation_keeps_the_pairing_and_nothing_else() {
    let home = Home::new();
    home.then(
        "systemctl",
        "echo 'Failed to connect to bus: No medium found' >&2; echo more >&2; exit 1",
    );
    let (_, output) = home.pair(&[], &[]);
    assert_eq!(output.status.code(), Some(0));
    assert!(!text(&output.stdout).contains("background"));
    assert_eq!(
        text(&output.stderr),
        "croffle node: paired, but the background service could not be installed: the systemd \
         user manager is not available, only `croffle run` works without it (systemctl --user \
         daemon-reload failed: Failed to connect to bus: No medium found); run `croffle daemon \
         install` to try again or `croffle run` to run it here\n"
    );
    assert!(home.state().exists());
    assert!(!home.settings().exists());
    assert!(!home.unit().exists());

    // A failed replacement puts back what was there.
    home.then("systemctl", "exit 0");
    succeeded(&home.croffle(&["daemon", "install"], &[("CROFFLE_NODE_SCOPES", "files")]));
    let before = (
        saved(&home.settings()),
        fs::read(home.unit()).expect("unit"),
    );
    home.then("systemctl", "[ \"$2\" != restart ]");
    let output = home.croffle(&["daemon", "install"], &[]);
    assert!(
        failed(&output)
            .starts_with("croffle node: systemctl --user restart croffle.service failed"),
        "{output:?}"
    );
    assert_eq!(
        (
            saved(&home.settings()),
            fs::read(home.unit()).expect("unit")
        ),
        before
    );
}

#[test]
fn pair_without_the_service_calls_nothing() {
    let home = Home::new();
    let (_, output) = home.pair(&["--no-daemon"], &[]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stderr), NOT_RUNNING);

    let home = Home::new();
    let state = home.path("elsewhere.state");
    let (_, output) = home.pair(
        &[],
        &[("CROFFLE_NODE_STATE", state.to_str().expect("UTF-8"))],
    );
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stderr), NOT_RUNNING);
    assert!(state.exists());
    assert!(home.calls().is_empty());
    assert!(!home.path(".config").exists());
}

#[test]
fn settings_that_run_would_refuse_are_not_installed() {
    let home = Home::new();
    let output = home.croffle(&["daemon", "install"], &[]);
    assert_eq!(
        failed(&output),
        format!(
            "croffle node: no state file; pair first with `croffle pair` (state file {})\n",
            home.state().display()
        )
    );
    let (_, output) = home.pair(&[], &[("CROFFLE_NODE_SCOPES", "everything")]);
    assert_eq!(output.status.code(), Some(0));
    assert!(
        text(&output.stderr).starts_with(
            "croffle node: paired, but the background service could not be installed: invalid \
             CROFFLE_NODE_SCOPES: "
        ),
        "{output:?}"
    );
    let output = home.croffle(
        &["daemon", "install"],
        &[("CROFFLE_NODE_MCP_STDIO", SECRET)],
    );
    let error = failed(&output);
    assert!(error.contains("invalid CROFFLE_NODE_MCP_STDIO"), "{error}");
    assert!(!error.contains(SECRET), "{error}");
    assert!(home.calls().is_empty());
    assert!(!home.settings().exists());
}

#[test]
fn restart_keeps_the_saved_settings_and_install_takes_new_ones() {
    let home = Home::new();
    home.paired(&home.state());
    let output = home.croffle(&["daemon", "restart"], &[]);
    assert!(failed(&output).contains("not installed"), "{output:?}");

    let output = home.croffle(&["daemon", "install"], &[("CROFFLE_NODE_SCOPES", "files")]);
    assert_eq!(succeeded(&output), RUNNING);
    let before = fs::read(home.settings()).expect("settings");
    home.calls();

    succeeded(&home.croffle(&["daemon", "restart"], &[("CROFFLE_NODE_SCOPES", "shell")]));
    assert_eq!(home.calls(), ["systemctl --user restart croffle.service"]);
    assert_eq!(fs::read(home.settings()).expect("settings"), before);

    home.then("loginctl", "echo 'Access denied' >&2; exit 1");
    let output = home.croffle(&["daemon", "install"], &[("CROFFLE_NODE_SCOPES", "shell")]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stdout), RUNNING_SIGNED_IN);
    assert_eq!(
        text(&output.stderr),
        "croffle node: it runs only while you are signed in, because `loginctl enable-linger` \
         failed: Access denied\n"
    );
    assert_eq!(
        saved(&home.settings())["env"]["CROFFLE_NODE_SCOPES"],
        "shell"
    );
}

#[test]
fn status_tells_what_is_registered() {
    let home = Home::new();
    let status = |envs: &[(&str, &str)]| home.croffle(&["daemon", "status"], envs);
    let output = status(&[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stdout).contains("not installed"));
    assert!(home.calls().is_empty());

    // Installed for another state file, asked about without naming it.
    let state = home.path("private/other.state");
    home.paired(&state);
    let name = state.to_str().expect("UTF-8");
    succeeded(&home.croffle(&["daemon", "install"], &[("CROFFLE_NODE_STATE", name)]));
    home.calls();
    let output = status(&[]);
    assert_eq!(
        succeeded(&output),
        format!(
            "the background service is running\nstate file: {name}\nlog: journalctl --user -u \
             croffle\n"
        )
    );
    assert_eq!(home.calls(), ["systemctl --user is-active croffle.service"]);

    home.then("systemctl", "echo activating; exit 3");
    let output = status(&[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        text(&output.stdout).starts_with("the background service is installed but not running\n")
    );

    home.then("systemctl", "echo 'no bus' >&2; exit 1");
    assert!(failed(&status(&[])).ends_with("does not answer: no bus\n"));
}

#[test]
fn only_an_explicit_install_takes_over_from_another_node() {
    let home = Home::new();
    let other = home.path("private/other.state");
    home.paired(&other);
    let name = other.to_str().expect("UTF-8");
    succeeded(&home.croffle(&["daemon", "install"], &[("CROFFLE_NODE_STATE", name)]));
    let unit = fs::read(home.unit()).expect("unit");
    home.calls();

    let (_, output) = home.pair(&[], &[]);
    assert_eq!(output.status.code(), Some(0));
    assert!(
        text(&output.stderr).contains(&format!("it already runs another node (state file {name})")),
        "{output:?}"
    );
    assert_eq!(fs::read(home.unit()).expect("unit"), unit);
    assert!(home.calls().is_empty());

    let output = home.croffle(&["daemon", "install"], &[]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        text(&output.stderr),
        format!("croffle node: the service no longer runs the node of {name}\n")
    );
    assert!(home.settings().exists());
    assert!(!home.path("private/other.state.daemon").exists());
    assert!(other.exists());
}

#[test]
fn a_unit_of_the_user_is_left_alone() {
    let home = Home::new();
    home.paired(&home.state());
    fs::create_dir_all(home.unit().parent().expect("dir")).expect("directory");
    let mine = "[Service]\nExecStart=/usr/bin/croffle run\n";
    fs::write(home.unit(), mine).expect("unit");
    for command in ["install", "restart", "status", "uninstall"] {
        let output = home.croffle(&["daemon", command], &[]);
        assert!(
            failed(&output).contains("was not written by Croffle"),
            "{command}: {output:?}"
        );
    }
    assert_eq!(fs::read_to_string(home.unit()).expect("unit"), mine);
    assert!(home.calls().is_empty());
}

#[test]
fn uninstall_keeps_the_pairing_and_can_be_repeated() {
    let home = Home::new();
    home.paired(&home.state());
    succeeded(&home.croffle(&["daemon", "install"], &[]));
    home.calls();

    // A service that could not be stopped is still there.
    home.then("systemctl", "exit 1");
    failed(&home.croffle(&["daemon", "uninstall"], &[]));
    assert!(home.unit().exists() && home.settings().exists());
    home.then("systemctl", "exit 0");
    home.calls();

    let output = home.croffle(&["daemon", "uninstall"], &[]);
    assert!(succeeded(&output).contains("removed"), "{output:?}");
    assert_eq!(
        home.calls(),
        [
            "systemctl --user disable --now croffle.service",
            "systemctl --user daemon-reload"
        ]
    );
    assert!(!home.unit().exists() && !home.settings().exists());
    assert!(home.state().exists());

    let output = home.croffle(&["daemon", "uninstall"], &[]);
    assert!(succeeded(&output).contains("not installed"), "{output:?}");
    assert!(home.calls().is_empty());
}

/// The lines a running node writes, up to the one that shows it holds its
/// lock and tries to connect.
fn started(node: &mut Child) -> String {
    let mut log = String::new();
    let mut stderr = BufReader::new(node.stderr.take().expect("stderr"));
    while !log.contains("retrying in") {
        assert!(stderr.read_line(&mut log).expect("read") > 0, "{log}");
    }
    log
}

#[test]
fn the_service_supervises_run_with_exactly_the_saved_settings() {
    let home = Home::new();
    home.paired(&home.state());
    let output = home.croffle(
        &["daemon", "install"],
        &[
            ("CROFFLE_NODE_SCOPES", "files,screen"),
            ("CROFFLE_VNC_PORT", ""),
        ],
    );
    succeeded(&output);
    let state = home.state();
    let mut node = home
        .command(&["daemon", "run", state.to_str().expect("UTF-8")])
        .env("PATH", "/leaked")
        .env("CROFFLE_NODE_SCOPES", "shell")
        .env("CROFFLE_NODE_MCP_STDIO", "leaked")
        .env("CROFFLE_CUA_DRIVER", "/leaked")
        .env("KEPT", "yes")
        .spawn()
        .expect("croffle");
    let log = started(&mut node);
    let children = fs::read_to_string(format!("/proc/{0}/task/{0}/children", node.id()))
        .expect("supervised child");
    let child: u32 = children
        .split_whitespace()
        .next()
        .expect("one node child")
        .parse()
        .expect("child pid");
    let proc = PathBuf::from(format!("/proc/{child}"));
    let words = |name: &str| -> Vec<String> {
        fs::read_to_string(proc.join(name))
            .expect("proc")
            .split_terminator('\0')
            .map(str::to_owned)
            .collect()
    };
    let (arguments, mut environment) = (words("cmdline"), words("environ"));
    let foreground = home.croffle(&["run"], &[]);
    let install = home.croffle(&["daemon", "install"], &[("CROFFLE_NODE_SCOPES", "files")]);
    home.then("systemctl", "echo inactive; exit 3");
    let blocked = home.croffle(&["daemon", "install"], &[]);
    let pid = rustix::process::Pid::from_raw(i32::try_from(node.id()).expect("pid"))
        .expect("nonzero pid");
    rustix::process::kill_process(pid, rustix::process::Signal::TERM)
        .expect("stop our service parent");
    assert!(node.wait().expect("wait").success());

    assert_eq!(arguments[1..], ["run"]);
    // Only the private supervisor descriptor is new; no saved node setting
    // may be replaced by the manager parent's environment.
    environment.retain(|entry| !entry.starts_with("CROFFLE_NODE_SUPERVISOR="));
    environment.sort();
    let mut expected = vec![
        "CROFFLE_NODE_SCOPES=files,screen".to_owned(),
        format!("CROFFLE_NODE_STATE={}", state.display()),
        "CROFFLE_VNC_PORT=".to_owned(),
        format!("HOME={}", home.dir.path().display()),
        "KEPT=yes".to_owned(),
        format!("PATH={}", home.path("bin").display()),
        format!("XDG_RUNTIME_DIR={}", home.path("run").display()),
    ];
    expected.sort();
    assert_eq!(environment, expected);
    assert!(
        log.contains("computer use off: CROFFLE_CUA_DRIVER is not set"),
        "{log}"
    );

    // While it runs, no second process may serve the same node.
    assert_eq!(
        failed(&foreground),
        "croffle node: this node is already running; see `croffle daemon status`\n"
    );
    assert_eq!(mode(&home.path(".config/croffle/node.state.lock")), 0o600);
    // The service itself can be replaced, one in the foreground cannot.
    assert_eq!(succeeded(&install), RUNNING);
    assert!(
        failed(&blocked).starts_with("croffle node: this node is running with `croffle run`"),
        "{blocked:?}"
    );
}

#[test]
fn the_service_refuses_settings_others_can_reach() {
    let home = Home::new();
    home.paired(&home.state());
    let state = home.state();
    let state = state.to_str().expect("UTF-8");
    let run = || home.croffle(&["daemon", "run", state], &[]);
    assert!(failed(&run()).contains("missing"));
    succeeded(&home.croffle(&["daemon", "install"], &[]));
    let settings = home.settings();
    fs::set_permissions(&settings, fs::Permissions::from_mode(0o640)).expect("chmod");
    assert!(failed(&run()).contains("accessible by others"));
    let elsewhere = home.path("elsewhere");
    fs::rename(&settings, &elsewhere).expect("rename");
    private(&elsewhere);
    std::os::unix::fs::symlink(&elsewhere, &settings).expect("symlink");
    assert!(failed(&run()).contains("not a regular file"));
    assert!(failed(&home.croffle(&["daemon", "run", "node.state"], &[])).contains("absolute"));
}
