//! MCP over stdio: one process of a program per session.
//!
//! [`locate`] finds the program a request names. [`open`] starts a program
//! directly, never through a shell, in the node's root directory with only a
//! search path in its environment, and completes the handshake.
//! [`Session::request`] sends the one operation. Messages are JSON, one per
//! line. While an answer is awaited, the server's `ping` is answered, its
//! other requests get "method not found" (no capabilities are offered), and
//! its notifications and answers to anything else are ignored.
//!
//! A line of more than [`MAX_LINE`] bytes, more than [`MAX_READ`] bytes
//! before the answer, anything but JSON, and an early exit are
//! [`Error::Unavailable`]. The program's stderr is discarded.
//!
//! Nothing here has a time limit but the [`GRACE`] after an operation: the
//! caller limits [`open`] and [`Session::request`] by dropping them. That, or
//! dropping an unused session, kills the program with its process group
//! (Unix) or job (Windows) at once.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout, Command};
use tokio::time::timeout;

use super::{Error, VERSIONS, initialize, initialized, operation, result};

/// Longest accepted line, its newline included.
const MAX_LINE: usize = 1024 * 1024 + 1;
/// Most bytes read while waiting for one answer.
const MAX_READ: usize = 4 * 1024 * 1024;
/// Time for the program to end by itself once its input is closed.
const GRACE: Duration = Duration::from_secs(2);

/// The request ids of `initialize` and `operation`.
const INITIALIZE_ID: i64 = 1;
const OPERATION_ID: i64 = 2;

/// Search path of the program, and for it; nothing else is inherited from
/// the node. Homebrew's directory on Apple silicon is part of it, as `npx`
/// and the like look for `node` there.
#[cfg(unix)]
const PATH: &str = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin";

/// The program a request means by `command`: an absolute path, or a bare
/// name in the fixed search path, whatever the node's own is. Any other
/// form is [`Error::Invalid`]; a name not found is [`Error::Unavailable`].
///
/// On Windows it is always an `.exe`, as the system runs batch files, such
/// as `npx.cmd`, through its shell.
pub(super) fn locate(command: &str) -> Result<PathBuf, Error> {
    if is_full_path(command) {
        return Ok(PathBuf::from(command));
    }
    if !is_name(command) {
        return Err(Error::Invalid);
    }
    let file = file_name(command);
    let file = Path::new(&file);
    std::env::split_paths(&search_path())
        .map(|directory| directory.join(file))
        .find(|path| is_program(path))
        .ok_or(Error::Unavailable)
}

/// Whether `text` matches `[a-zA-Z0-9_][a-zA-Z0-9_.+-]*`.
fn is_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-'))
}

/// Starts `command`, an absolute path, with exactly `args` in `root` and
/// completes the MCP handshake with it.
pub(super) async fn open(root: &Path, command: &Path, args: &[String]) -> Result<Session, Error> {
    let mut session = Session::spawn(root, command, args)?;
    session.queue(&initialize())?;
    let answer = session.answer(INITIALIZE_ID).await?;
    let version = answer["protocolVersion"].as_str();
    if !version.is_some_and(|version| VERSIONS.contains(&version)) {
        return Err(Error::Unavailable);
    }
    session.queue(&initialized())?;
    let Session { stdin, pending, .. } = &mut session;
    stdin
        .write_all(pending)
        .await
        .map_err(|_| Error::Unavailable)?;
    pending.clear();
    Ok(session)
}

/// A server that completed the handshake. Dropping it kills the program.
#[derive(Debug)]
pub(super) struct Session {
    // First, so that the group is killed before its pipes close.
    group: Group,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    /// Lines not yet written to the program.
    pending: Vec<u8>,
}

impl Session {
    fn spawn(root: &Path, program: &Path, args: &[String]) -> Result<Self, Error> {
        if !program.is_absolute() {
            return Err(Error::Invalid);
        }
        let mut command = Command::new(program);
        command.args(args).current_dir(root).env_clear();
        environment(&mut command);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut wrap = CommandWrap::from(command);
        #[cfg(unix)]
        wrap.wrap(process_wrap::tokio::ProcessGroup::leader());
        #[cfg(windows)]
        wrap.wrap(process_wrap::tokio::JobObject);
        wrap.wrap(KillOnDrop);
        let mut group = Group(wrap.spawn().map_err(|_| Error::Unavailable)?);
        let (Some(stdin), Some(stdout)) = (group.0.stdin().take(), group.0.stdout().take()) else {
            return Err(Error::Unavailable);
        };
        Ok(Self {
            group,
            stdin,
            stdout: BufReader::new(stdout),
            pending: Vec::new(),
        })
    }

    /// The result of `method` with `params`, the only operation of this
    /// session.
    pub(super) async fn request(mut self, method: &str, params: Value) -> Result<Value, Error> {
        self.queue(&operation(method, params))?;
        let answer = self.answer(OPERATION_ID).await;
        // The answer need not wait for the program to end.
        tokio::spawn(self.close());
        answer
    }

    /// Closes the program's input, lets it end, and kills what is left.
    async fn close(self) {
        let Self {
            group,
            stdin,
            mut stdout,
            ..
        } = self;
        drop(stdin);
        // The end of the output stands for the exit: waiting for the process
        // itself would free its ID, by which the group is killed below.
        let mut sink = tokio::io::sink();
        let _ended = timeout(GRACE, tokio::io::copy(&mut stdout, &mut sink)).await;
        drop(group);
    }

    /// Adds `message` to the lines to write, which [`Session::answer`] does.
    fn queue(&mut self, message: &Value) -> Result<(), Error> {
        serde_json::to_writer(&mut self.pending, message).map_err(|_| Error::Unavailable)?;
        self.pending.push(b'\n');
        Ok(())
    }

    /// Writes the queued lines and reads until the answer to request `id`.
    async fn answer(&mut self, id: i64) -> Result<Value, Error> {
        let mut line = Vec::new();
        let mut total = 0;
        loop {
            line.clear();
            self.read_line(&mut line).await?;
            total += line.len();
            if total > MAX_READ {
                return Err(Error::Unavailable);
            }
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            let message: Value = serde_json::from_slice(&line).map_err(|_| Error::Unavailable)?;
            // Protocol version 2025-03-26 has batches.
            let messages = match message {
                Value::Array(messages) => messages,
                message => vec![message],
            };
            for message in messages {
                if message.get("method").is_some() {
                    self.serve(&message)?;
                } else if message["id"] == id {
                    return result(message, id);
                }
            }
        }
    }

    /// Queues the reply to `message` if it is a request of the server.
    fn serve(&mut self, message: &Value) -> Result<(), Error> {
        let id = &message["id"];
        if id.is_null() {
            return Ok(());
        }
        let reply = if message["method"] == "ping" {
            json!({"jsonrpc": "2.0", "id": id, "result": {}})
        } else {
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32601, "message": "Method not found"},
            })
        };
        self.queue(&reply)
    }

    /// Reads one line into the empty `line`. Queued lines are written
    /// meanwhile, so that a program that writes before it reads cannot block
    /// both sides on full pipes.
    async fn read_line(&mut self, line: &mut Vec<u8>) -> Result<(), Error> {
        loop {
            // A read interrupted by a write leaves its part in `line`.
            let room = (MAX_LINE - line.len()) as u64;
            let mut input = (&mut self.stdout).take(room);
            tokio::select! {
                read = input.read_until(b'\n', line) => {
                    return match read {
                        Ok(_) if line.last() == Some(&b'\n') => Ok(()),
                        // Too long, or the program closed its output.
                        _ => Err(Error::Unavailable),
                    };
                }
                written = self.stdin.write(&self.pending), if !self.pending.is_empty() => {
                    match written {
                        Ok(count) if count > 0 => drop(self.pending.drain(..count)),
                        _ => return Err(Error::Unavailable),
                    }
                }
            }
        }
    }
}

#[cfg(unix)]
use unix::{environment, file_name, is_full_path, is_program, search_path};
#[cfg(windows)]
use windows::{environment, file_name, is_full_path, is_program, search_path};

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use tokio::process::Command;

    pub(super) fn is_full_path(command: &str) -> bool {
        command.starts_with('/')
    }

    pub(super) fn file_name(name: &str) -> &str {
        name
    }

    pub(super) fn search_path() -> &'static str {
        super::PATH
    }

    pub(super) fn is_program(path: &Path) -> bool {
        path.metadata()
            .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
    }

    pub(super) fn environment(command: &mut Command) {
        command.env("PATH", search_path());
    }
}

#[cfg(windows)]
mod windows {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use tokio::process::Command;

    /// Whether `command` is an `.exe` on a drive, not on another computer.
    pub(super) fn is_full_path(command: &str) -> bool {
        let start = command.as_bytes();
        matches!(start, [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic())
            && is_exe(command)
    }

    pub(super) fn file_name(name: &str) -> String {
        if is_exe(name) {
            name.to_owned()
        } else {
            format!("{name}.exe")
        }
    }

    fn is_exe(path: &str) -> bool {
        Path::new(path)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
    }

    /// The system's directories and that of the Node.js installer.
    pub(super) fn search_path() -> OsString {
        let system_root = system_root();
        let mut path = system_root.join("System32").into_os_string();
        path.push(";");
        path.push(system_root);
        path.push(r";C:\Program Files\nodejs");
        path
    }

    pub(super) fn is_program(path: &Path) -> bool {
        path.is_file()
    }

    /// Programs also need `SystemRoot` to load system libraries.
    pub(super) fn environment(command: &mut Command) {
        command
            .env("SystemRoot", system_root())
            .env("PATH", search_path());
    }

    fn system_root() -> PathBuf {
        std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from)
    }
}

/// The program's process group (Unix) or job (Windows), killed on drop.
#[derive(Debug)]
struct Group(Box<dyn ChildWrapper>);

impl Drop for Group {
    fn drop(&mut self) {
        // Fails only when nothing is left to kill.
        let _ = self.0.start_kill();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use tempfile::TempDir;

    use super::*;

    /// Longer than any step takes, even on a busy machine.
    const PATIENCE: Duration = Duration::from_secs(20);

    /// Start of every server script: `take` logs one received line, `hello`
    /// answers the handshake with `$version`, and `fill` prints that many
    /// letters.
    const PRELUDE: &str = r#"#!/bin/sh
dir="$(dirname "$0")"
version=2025-06-18
take() { IFS= read -r line && printf '%s\n' "$line" >> "$dir/log"; }
fill() { head -c "$1" /dev/zero | tr '\0' a; }
hello() {
  take
  printf '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"%s","capabilities":{}}}\n' "$version"
  take
}
"#;

    /// Leaves a process in the background, its ID in `pid`.
    const BACKGROUND: &str = "sleep 60 > /dev/null &\necho $! > \"$dir/pid\"\n";

    /// A throwaway stdio server: an executable script, its root directory,
    /// and the files it writes.
    struct Server(TempDir);

    impl Server {
        fn new(body: &str) -> Self {
            let dir = tempfile::tempdir().expect("temporary directory");
            let source = dir.path().join("source");
            std::fs::write(&source, format!("{PRELUDE}{body}\n")).expect("server script");
            // Written by another process: a file this one had open for
            // writing may still be open in a child another test just forked,
            // and could then not be executed.
            let installed = std::process::Command::new("install")
                .args(["-m", "700"])
                .args([&source, &dir.path().join("server")])
                .status()
                .expect("install runs");
            assert!(installed.success());
            Self(dir)
        }

        async fn try_open(&self, args: &[String]) -> Result<Session, Error> {
            let program = self.0.path().join("server");
            timeout(PATIENCE, open(self.0.path(), &program, args))
                .await
                .expect("handshake ends")
        }

        async fn open(&self) -> Session {
            let Ok(session) = self.try_open(&[]).await else {
                panic!("handshake failed");
            };
            session
        }

        /// Opens a session and runs one operation in it.
        async fn run(&self, method: &str, params: Value) -> Result<Value, Error> {
            let session = self.open().await;
            timeout(PATIENCE, session.request(method, params))
                .await
                .expect("operation ends")
        }

        /// What the server wrote to its file `name` so far.
        fn read(&self, name: &str) -> String {
            std::fs::read_to_string(self.0.path().join(name)).unwrap_or_default()
        }

        /// The messages the server received.
        fn log(&self) -> Vec<Value> {
            self.read("log")
                .lines()
                .map(|line| serde_json::from_str(line).expect("one message per line"))
                .collect()
        }

        /// Whether the process named in `pid` is gone.
        fn gone(&self) -> bool {
            let pid = self.read("pid");
            let probe = std::process::Command::new("/bin/sh")
                .args(["-c", "kill -0 \"$1\" 2> /dev/null", "sh", pid.trim()])
                .status()
                .expect("probe runs");
            !pid.is_empty() && !probe.success()
        }
    }

    /// Waits until `condition` holds.
    async fn until(condition: impl Fn() -> bool) {
        let poll = async {
            while !condition() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        timeout(PATIENCE, poll).await.expect("condition holds");
    }

    #[tokio::test]
    async fn lists_tools_and_answers_the_server_meanwhile() {
        let server = Server::new(
            r#"printf '%s\n' '{"jsonrpc":"2.0","method":"notifications/message","params":{}}'
hello
take
printf '%s\n' '{"jsonrpc":"2.0","id":"p","method":"ping"}' '' \
  '{"jsonrpc":"2.0","id":2,"method":"roots/list"}'
take
take
printf '%s\n' '{"jsonrpc":"2.0","id":7,"result":{"tools":"other"}}' \
  '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"look"}]}}'"#,
        );
        let answer = server.run("tools/list", Value::Null).await;
        assert!(matches!(answer, Ok(list) if list == json!({"tools": [{"name": "look"}]})));

        let log = server.log();
        let methods: Vec<_> = log.iter().map(|line| line["method"].as_str()).collect();
        assert_eq!(
            methods,
            [
                Some("initialize"),
                Some("notifications/initialized"),
                Some("tools/list"),
                None,
                None
            ]
        );
        assert_eq!(log[3], json!({"jsonrpc": "2.0", "id": "p", "result": {}}));
        assert_eq!(log[4]["id"], 2);
        assert_eq!(log[4]["error"]["code"], -32601);
    }

    #[tokio::test]
    async fn calls_a_tool_and_accepts_a_batch() {
        let server = Server::new(
            r#"hello
take
printf '%s\n' '[{"jsonrpc":"2.0","method":"notifications/message"},{"jsonrpc":"2.0","id":2,"result":{"content":[],"isError":true}}]'"#,
        );
        let params = json!({"name": "look", "arguments": {"text": "two\nlines \u{1f950}"}});
        let answer = server.run("tools/call", params.clone()).await;
        assert!(matches!(answer, Ok(call) if call == json!({"content": [], "isError": true})));
        assert_eq!(server.log()[2]["params"], params);
    }

    #[tokio::test]
    async fn starts_in_root_without_a_shell_or_the_nodes_environment() {
        let server = Server::new(
            r#"pwd -P > "$dir/pwd"
env > "$dir/env"
printf '%s\n' "$@" > "$dir/args"
echo "secret detail" >&2
hello"#,
        );
        let args = ["$(touch made)", "a b", "*", "; touch made", "\"'"].map(str::to_owned);
        assert!(server.try_open(&args).await.is_ok());

        assert_eq!(server.read("args"), format!("{}\n", args.join("\n")));
        assert!(!server.0.path().join("made").exists());
        let root = server.0.path().canonicalize().expect("canonical root");
        assert_eq!(server.read("pwd"), format!("{}\n", root.display()));
        let env = server.read("env");
        assert!(env.contains(&format!("PATH={PATH}\n")), "{env}");
        for line in env.lines() {
            let name = line.split('=').next().unwrap_or_default();
            // The script's own shell sets the others.
            assert!(
                matches!(name, "PATH" | "PWD" | "OLDPWD" | "SHLVL" | "_"),
                "unexpected variable {name}"
            );
        }
    }

    #[tokio::test]
    async fn a_server_that_writes_before_it_reads_does_not_stall() {
        let server = Server::new(
            r#"hello
printf '{"jsonrpc":"2.0","method":"notifications/message","params":"'
fill 300000
printf '"}\n'
take
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{}}'"#,
        );
        let params = json!({"name": "look", "arguments": {"text": "b".repeat(300_000)}});
        let answer = server.run("tools/call", params.clone()).await;
        assert!(matches!(answer, Ok(call) if call == json!({})));
        assert_eq!(server.log()[2]["params"], params);
    }

    #[tokio::test]
    async fn answers_are_limited_to_one_mebibyte() {
        let answer = |letters: usize| {
            format!(
                r#"hello
take
printf '{{"jsonrpc":"2.0","id":2,"result":{{"text":"'
fill {letters}
printf '"}}}}\n'"#
            )
        };
        let around = r#"{"jsonrpc":"2.0","id":2,"result":{"text":""}}"#.len();
        let most = 1024 * 1024 - around;
        let server = Server::new(&answer(most));
        let largest = server.run("tools/list", Value::Null).await;
        assert!(
            matches!(largest, Ok(list) if list["text"].as_str().is_some_and(|t| t.len() == most))
        );
        let server = Server::new(&answer(most + 1));
        let larger = server.run("tools/list", Value::Null).await;
        assert!(matches!(larger, Err(Error::Unavailable)));
    }

    #[tokio::test]
    async fn endless_notifications_are_cut_off() {
        let server = Server::new(
            r#"hello
take
while printf '{"jsonrpc":"2.0","method":"notifications/message","params":"' &&
  fill 500000 && printf '"}\n'; do :; done"#,
        );
        let answer = server.run("tools/list", Value::Null).await;
        assert!(matches!(answer, Err(Error::Unavailable)));
    }

    #[tokio::test]
    async fn failed_operations_are_told_apart() {
        let server = Server::new(
            r#"hello
take
printf '%s\n' '{"jsonrpc":"2.0","id":2,"error":{"code":-32602,"message":"no such tool"}}'"#,
        );
        let refused = server.run("tools/call", json!({"name": "none"})).await;
        assert!(matches!(refused, Err(Error::Invalid)));

        for body in ["hello\ntake", "hello\ntake\necho 'Listening...'\ncat"] {
            let answer = Server::new(body).run("tools/list", Value::Null).await;
            assert!(matches!(answer, Err(Error::Unavailable)), "{body}");
        }
    }

    #[tokio::test]
    async fn failed_starts_are_told_apart() {
        for body in ["exit 0", "version=2024-11-05\nhello"] {
            let opened = Server::new(body).try_open(&[]).await;
            assert!(matches!(opened, Err(Error::Unavailable)), "{body}");
        }
        let root = tempfile::tempdir().expect("temporary root");
        let missing = root.path().join("missing");
        let opened = open(root.path(), &missing, &[]).await;
        assert!(matches!(opened, Err(Error::Unavailable)));
        let opened = open(root.path(), Path::new("sh"), &[]).await;
        assert!(matches!(opened, Err(Error::Invalid)));
    }

    #[test]
    fn commands_are_absolute_or_in_the_fixed_search_path() {
        assert_eq!(locate("/a b/x"), Ok(PathBuf::from("/a b/x")));
        assert!(locate("sh").is_ok_and(|path| path.is_absolute() && path.ends_with("sh")));
        assert_eq!(locate("croffle-no-such.program+1"), Err(Error::Unavailable));
        for bad in [
            "",
            ".",
            "..",
            "./sh",
            "../sh",
            "bin/sh",
            "~/sh",
            "-sh",
            "+sh",
            "sh -c",
            "sh;ls",
            "$SHELL",
            r"bin\sh",
            r"C:\x.exe",
            "é",
        ] {
            assert_eq!(locate(bad), Err(Error::Invalid), "{bad:?}");
        }
    }

    #[tokio::test]
    async fn after_the_answer_the_server_may_finish_but_leaves_nothing_behind() {
        let server = Server::new(&format!(
            r#"{BACKGROUND}hello
take
printf '%s\n' '{{"jsonrpc":"2.0","id":2,"result":{{}}}}'
cat > /dev/null
echo done > "$dir/finished""#
        ));
        let answer = server.run("tools/list", Value::Null).await;
        assert!(answer.is_ok());
        until(|| server.gone()).await;
        assert_eq!(server.read("finished"), "done\n");
    }

    #[tokio::test]
    async fn cancelling_or_dropping_kills_the_process_group() {
        // During the handshake.
        let server = Server::new(&format!("{BACKGROUND}take\ncat"));
        tokio::select! {
            _ = server.try_open(&[]) => panic!("nothing answered"),
            () = until(|| server.read("log").ends_with('\n')) => {}
        }
        until(|| server.gone()).await;

        // Before the operation.
        let server = Server::new(&format!("{BACKGROUND}hello\ncat"));
        drop(server.open().await);
        until(|| server.gone()).await;

        // During the operation.
        let server = Server::new(&format!("{BACKGROUND}hello\ntake\ncat"));
        let session = server.open().await;
        tokio::select! {
            _ = session.request("tools/list", Value::Null) => panic!("nothing answered"),
            () = until(|| server.read("log").lines().count() == 3) => {}
        }
        until(|| server.gone()).await;
    }
}
