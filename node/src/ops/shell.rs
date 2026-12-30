//! Shell command execution: [`run`] waits for one short command, and
//! [`background`] keeps long ones running. Both start it with [`spawn`]. See
//! the parent module for the trust model.

pub(super) mod background;
mod masks;

use std::io;
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::sync::Arc;
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{ChildStderr, ChildStdout, Command};

type Pipes = (ChildStdout, ChildStderr);

use super::MAX_OUTPUT;
use masks::{Patterns, Streams};

/// Wall-clock limit for one command, including draining its output.
pub(super) const TIMEOUT: Duration = Duration::from_secs(10);

/// Longest accepted command line in bytes.
const MAX_COMMAND: usize = 8 * 1024;

/// Room kept free after the captured output for the status lines.
const TRAILER_ROOM: usize = 128;

/// Search path for commands; nothing else is inherited from the node.
#[cfg(unix)]
const PATH: &str = "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin";

pub(super) async fn run(root: &Path, line: &str, limit: Duration) -> Result<String, &'static str> {
    let (mut group, stdout, stderr) = spawn(root, line).await?;
    match tokio::time::timeout(limit, finish(&mut group, stdout, stderr, None)).await {
        Ok(Ok((status, output))) => Ok(report(status, &output)),
        Ok(Err(_)) => Err("command failed"),
        Err(_) => Err("command timed out after 10 s"),
    }
}

/// Runs an argv directly, scrubbing each pipe before bounded capture.
pub(super) async fn run_private(
    root: &Path,
    argv: &[&str],
    masks: &[&str],
    limit: Duration,
) -> Result<String, &'static str> {
    let patterns = Patterns::new(masks)?;
    let (mut group, stdout, stderr) = spawn_private(root, argv).await?;
    match tokio::time::timeout(limit, finish(&mut group, stdout, stderr, patterns)).await {
        Ok(Ok((status, output))) => Ok(report(status, &output)),
        Ok(Err(_)) => Err("command failed"),
        Err(_) => Err("command timed out after 10 s"),
    }
}

async fn spawn_private(
    root: &Path,
    argv: &[&str],
) -> Result<(Group, ChildStdout, ChildStderr), &'static str> {
    let Some((program, arguments)) = argv.split_first() else {
        return Err("argv must contain a program");
    };
    if program.is_empty() {
        return Err("argv must contain a program");
    }
    let mut bytes = 0_usize;
    for argument in argv {
        if argument.contains('\0') {
            return Err("argv contains a NUL character");
        }
        bytes = bytes.saturating_add(argument.len()).saturating_add(1);
        if bytes > MAX_COMMAND {
            return Err("argv is longer than 8 KiB");
        }
    }
    let mut command = direct(program)?;
    environment(&mut command);
    command.args(arguments);
    pipes(spawn_group(root, command).await?)
}

#[cfg(unix)]
fn direct(program: &str) -> Result<Command, &'static str> {
    Ok(Command::new(program))
}

#[cfg(windows)]
fn direct(program: &str) -> Result<Command, &'static str> {
    use std::path::PathBuf;

    // Command can implicitly launch .bat/.cmd through cmd.exe. Never allow
    // that path for private argv, including an extensionless PATH lookup.
    let mut program = PathBuf::from(program);
    match program.extension() {
        None => {
            program.set_extension("exe");
        }
        Some(extension) if extension.eq_ignore_ascii_case("exe") => {}
        _ => return Err("private commands require a native executable"),
    }
    Ok(Command::new(program))
}

/// Starts `line` through the platform shell in `root`, in a process group
/// (Unix) or job (Windows) of its own, with a cleared environment and closed
/// stdin; answers it with its stdout and stderr.
async fn spawn(root: &Path, line: &str) -> Result<(Group, ChildStdout, ChildStderr), &'static str> {
    if line.trim().is_empty() {
        return Err("command is empty");
    }
    if line.len() > MAX_COMMAND {
        return Err("command is longer than 8 KiB");
    }
    if line.contains('\0') {
        return Err("command contains a NUL character");
    }
    pipes(spawn_group(root, shell(line)).await?)
}

fn pipes(mut group: Group) -> Result<(Group, ChildStdout, ChildStderr), &'static str> {
    match (group.child.stdout().take(), group.child.stderr().take()) {
        (Some(stdout), Some(stderr)) => Ok((group, stdout, stderr)),
        _ => Err("command could not start"),
    }
}

/// Shared process containment and environment-independent I/O policy.
async fn spawn_group(root: &Path, mut command: Command) -> Result<Group, &'static str> {
    match tokio::fs::metadata(root).await {
        Ok(meta) if meta.is_dir() => {}
        _ => return Err("root directory is unavailable"),
    }
    command
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut wrap = CommandWrap::from(command);
    #[cfg(unix)]
    wrap.wrap(process_wrap::tokio::ProcessGroup::leader());
    #[cfg(windows)]
    wrap.wrap(process_wrap::tokio::JobObject);
    wrap.wrap(KillOnDrop);
    Ok(Group {
        child: wrap.spawn().map_err(|_| "command could not start")?,
        live: true,
    })
}

#[cfg(unix)]
fn shell(line: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    environment(&mut command);
    command.arg("-c").arg(line);
    command
}

#[cfg(unix)]
fn environment(command: &mut Command) {
    command.env_clear().env("PATH", PATH);
}

#[cfg(windows)]
fn shell(line: &str) -> Command {
    let mut command = Command::new(system_root().join("System32").join("cmd.exe"));
    environment(&mut command);
    command
        .args(["/D", "/S", "/C"])
        .raw_arg(format!("\"{line}\""));
    command
}

#[cfg(windows)]
fn system_root() -> std::path::PathBuf {
    std::env::var_os("SystemRoot").map_or_else(
        || std::path::PathBuf::from(r"C:\Windows"),
        std::path::PathBuf::from,
    )
}

#[cfg(windows)]
fn environment(command: &mut Command) {
    use std::ffi::OsString;
    let system_root = system_root();
    let system32 = system_root.join("System32");
    let mut path = OsString::from(system32.as_os_str());
    path.push(";");
    path.push(system_root.as_os_str());
    command
        .env_clear()
        .env("SystemRoot", &system_root)
        .env("PATH", path);
}

/// The spawned process group (Unix) or job (Windows). Everything still in it
/// is killed once the command has exited, timed out, or been abandoned.
struct Group {
    child: Box<dyn ChildWrapper>,
    live: bool,
}

impl Group {
    fn kill(&mut self) {
        if self.live {
            self.live = false;
            // Fails only when nothing is left to kill.
            let _ = self.child.start_kill();
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.kill();
    }
}

/// The first bytes of an output, up to [`MAX_OUTPUT`] with room for the
/// status lines.
#[derive(Default)]
struct Output {
    bytes: Vec<u8>,
    truncated: bool,
}

impl Output {
    fn keep(&mut self, chunk: &[u8]) {
        let room = MAX_OUTPUT - TRAILER_ROOM - self.bytes.len();
        if chunk.len() > room {
            self.truncated = true;
        }
        self.bytes
            .extend_from_slice(&chunk[..chunk.len().min(room)]);
    }
}

async fn finish(
    group: &mut Group,
    stdout: impl AsyncRead + Unpin,
    stderr: impl AsyncRead + Unpin,
    patterns: Option<Arc<Patterns>>,
) -> io::Result<(ExitStatus, Output)> {
    let mut output = Output::default();
    let status = {
        let drain = drain(stdout, stderr, patterns, |chunk| output.keep(chunk));
        tokio::pin!(drain);
        let mut open = true;
        let status = loop {
            tokio::select! {
                drained = &mut drain, if open => {
                    drained?;
                    open = false;
                }
                status = group.child.wait() => break status?,
            }
        };
        // Background processes left behind would keep the pipes open.
        group.kill();
        if open {
            drain.await?;
        }
        status
    };
    Ok((status, output))
}

/// Reads stdout and stderr concurrently and hands every chunk to `keep` in
/// arrival order, to their end, so the command never blocks on a full pipe.
async fn drain(
    mut stdout: impl AsyncRead + Unpin,
    mut stderr: impl AsyncRead + Unpin,
    patterns: Option<Arc<Patterns>>,
    mut keep: impl FnMut(&[u8]),
) -> io::Result<()> {
    let mut streams = patterns.map(Streams::new);
    let mut accept = |pipe, chunk: &[u8]| {
        if let Some(streams) = &mut streams {
            streams.push(pipe, chunk, &mut keep);
        } else {
            keep(chunk);
        }
    };
    let mut out_buf = [0_u8; 4096];
    let mut err_buf = [0_u8; 4096];
    let (mut out_open, mut err_open) = (true, true);
    while out_open || err_open {
        tokio::select! {
            read = stdout.read(&mut out_buf), if out_open => match read? {
                0 => {
                    out_open = false;
                    accept(0, &[]);
                }
                n => accept(0, &out_buf[..n]),
            },
            read = stderr.read(&mut err_buf), if err_open => match read? {
                0 => {
                    err_open = false;
                    accept(1, &[]);
                }
                n => accept(1, &err_buf[..n]),
            },
        }
    }
    if let Some(streams) = &mut streams {
        streams.finish(&mut keep);
    }
    Ok(())
}

fn report(status: ExitStatus, output: &Output) -> String {
    let mut text = String::from_utf8_lossy(&output.bytes).into_owned();
    let mut truncated = output.truncated;
    // Replacement characters can make lossy text longer than the input.
    let cap = MAX_OUTPUT - TRAILER_ROOM;
    if text.len() > cap {
        text.truncate(text.floor_char_boundary(cap));
        truncated = true;
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    if truncated {
        text.push_str("[output truncated]\n");
    }
    match status.code() {
        Some(code) => text.push_str(&format!("[exit status {code}]")),
        None => text.push_str(&terminated(status)),
    }
    text
}

#[cfg(unix)]
fn terminated(status: ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    match status.signal() {
        Some(signal) => format!("[terminated by signal {signal}]"),
        None => "[terminated]".to_owned(),
    }
}

#[cfg(not(unix))]
fn terminated(_: ExitStatus) -> String {
    "[terminated]".to_owned()
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use super::{MAX_OUTPUT, PATH, run, run_private};

    const QUICK: Duration = Duration::from_secs(5);

    pub(super) fn root() -> tempfile::TempDir {
        tempfile::tempdir().expect("temporary root")
    }

    async fn ok(root: &Path, line: &str) -> String {
        run(root, line, QUICK).await.expect("command runs")
    }

    /// True once the process from `root/pid` is gone; killed processes may
    /// stay visible briefly until they are reaped.
    pub(super) async fn gone(root: &Path) -> bool {
        let pid = std::fs::read_to_string(root.join("pid")).expect("pid file");
        let probe = format!(
            "kill -0 {} 2>/dev/null && echo alive || echo gone",
            pid.trim()
        );
        for _ in 0..60 {
            if ok(root, &probe).await.starts_with("gone") {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    }

    #[tokio::test]
    async fn private_argv_preserves_literal_arguments_without_shell_interpolation() {
        let dir = root();
        let output = run_private(
            dir.path(),
            &[
                "/usr/bin/printf",
                "<%s>\n",
                "synthetic-private-echo",
                "$HOME",
                "$(touch marker)",
                ";touch marker",
                "two words",
                "",
                "'quoted'",
            ],
            &["synthetic-private-echo"],
            QUICK,
        )
        .await
        .expect("private argv runs");
        assert_eq!(
            output,
            "<[redacted]>\n<$HOME>\n<$(touch marker)>\n<;touch marker>\n<two words>\n<>\n<'quoted'>\n[exit status 0]"
        );
        assert!(!dir.path().join("marker").exists());
    }

    #[tokio::test]
    async fn private_output_masks_raw_joined_and_transformed_echoes() {
        let dir = root();
        let masks = [
            "test-pass",
            "user:test-pass",
            "dXNlcjp0ZXN0LXBhc3M=",
            "Basic dXNlcjp0ZXN0LXBhc3M=",
            "Bearer test-pass",
            "user%3Atest-pass",
        ];
        let mut argv = vec!["/usr/bin/printf", "accepted <%s>\n"];
        argv.extend_from_slice(&masks);
        let output = run_private(dir.path(), &argv, &masks, QUICK)
            .await
            .expect("runs");
        assert_eq!(
            output,
            format!(
                "{}[exit status 0]",
                "accepted <[redacted]>\n".repeat(masks.len())
            )
        );
        for mask in masks {
            assert!(!output.contains(mask), "{output}");
        }
    }

    #[tokio::test]
    async fn private_masking_precedes_foreground_truncation() {
        let dir = root();
        let output = run_private(
            dir.path(),
            &[
                "/bin/sh",
                "-c",
                "head -c 12155 /dev/zero | tr '\\0' x; printf '%s suffix' \"$1\"",
                "test",
                "synthetic-private-echo",
            ],
            &["synthetic-private-echo"],
            QUICK,
        )
        .await
        .expect("runs");
        assert!(output.starts_with(&"x".repeat(12155)));
        assert!(!output.contains("synth"));
        assert!(output.ends_with("[output truncated]\n[exit status 0]"));
        assert!(output.len() <= MAX_OUTPUT);
    }

    #[tokio::test]
    async fn private_argv_rejects_invalid_input_without_echoing_it() {
        let dir = root();
        for argv in [
            vec![],
            vec![""],
            vec!["fake-private-program\0value"],
            vec!["/usr/bin/printf", "fake-private-value\0"],
        ] {
            assert!(run_private(dir.path(), &argv, &[], QUICK).await.is_err());
        }
        let oversized = "x".repeat(8 * 1024);
        assert_eq!(
            run_private(dir.path(), &["/usr/bin/printf", &oversized], &[], QUICK).await,
            Err("argv is longer than 8 KiB")
        );
        assert_eq!(
            run_private(
                dir.path(),
                &["no-such-synthetic-private-program"],
                &[],
                QUICK
            )
            .await,
            Err("command could not start")
        );
        assert_eq!(
            run_private(dir.path(), &["/usr/bin/printf", "x"], &[""], QUICK).await,
            Err("masks must contain nonempty strings")
        );
    }

    #[tokio::test]
    async fn private_timeout_still_kills_the_process_group() {
        let dir = root();
        let result = run_private(
            dir.path(),
            &["/bin/sh", "-c", "sleep 30 & echo $! > pid; wait"],
            &["synthetic-private-echo"],
            Duration::from_millis(300),
        )
        .await;
        assert_eq!(result, Err("command timed out after 10 s"));
        assert!(
            gone(dir.path()).await,
            "private background process survived"
        );
    }

    #[tokio::test]
    async fn combines_stdout_and_stderr_with_exit_status() {
        let dir = root();
        let text = ok(dir.path(), "echo out; echo err >&2; exit 3").await;
        assert!(text.contains("out\n"), "{text}");
        assert!(text.contains("err\n"), "{text}");
        assert!(text.ends_with("[exit status 3]"), "{text}");
    }

    #[tokio::test]
    async fn reports_success_without_output() {
        let dir = root();
        assert_eq!(ok(dir.path(), "true").await, "[exit status 0]");
    }

    #[tokio::test]
    async fn reports_termination_by_signal() {
        let dir = root();
        let text = ok(dir.path(), "kill -9 $$").await;
        assert_eq!(text, "[terminated by signal 9]");
    }

    #[tokio::test]
    async fn runs_in_root_with_a_minimal_environment_and_closed_stdin() {
        let dir = root();
        let canonical = dir.path().canonicalize().expect("canonical root");
        let pwd = ok(dir.path(), "pwd -P").await;
        assert_eq!(pwd, format!("{}\n[exit status 0]", canonical.display()));

        let env = ok(dir.path(), "env").await;
        let names: Vec<&str> = env
            .lines()
            .filter(|line| !line.starts_with('['))
            .filter_map(|line| line.split_once('=').map(|(name, _)| name))
            .collect();
        assert!(names.contains(&"PATH"), "{env}");
        for name in names {
            assert!(
                matches!(name, "PATH" | "PWD" | "OLDPWD" | "SHLVL" | "_"),
                "unexpected variable {name} in {env}"
            );
        }
        assert!(env.contains(&format!("PATH={PATH}\n")), "{env}");

        let stdin = ok(dir.path(), "read line; echo \"read=$?\"").await;
        assert!(stdin.starts_with("read=1\n"), "{stdin}");
    }

    #[tokio::test]
    async fn bounds_combined_output_and_keeps_running_to_exit() {
        let dir = root();
        let text = ok(
            dir.path(),
            "head -c 100000 /dev/zero | tr '\\0' a; head -c 100000 /dev/zero | tr '\\0' b >&2; echo done > marker",
        )
        .await;
        assert!(text.len() <= MAX_OUTPUT, "{}", text.len());
        assert!(
            text.ends_with("\n[output truncated]\n[exit status 0]"),
            "{text}"
        );
        assert!(dir.path().join("marker").exists());
    }

    #[tokio::test]
    async fn replaces_invalid_utf8_within_the_bound() {
        let dir = root();
        let text = ok(dir.path(), "printf 'ok\\377'").await;
        assert_eq!(text, "ok\u{fffd}\n[exit status 0]");

        let flood = ok(dir.path(), "head -c 50000 /dev/zero | tr '\\0' '\\377'").await;
        assert!(flood.len() <= MAX_OUTPUT, "{}", flood.len());
        assert!(flood.ends_with("[output truncated]\n[exit status 0]"));
    }

    #[tokio::test]
    async fn times_out_and_kills_the_process_group() {
        let dir = root();
        let started = Instant::now();
        let result = run(
            dir.path(),
            "sleep 30 & echo $! > pid; wait",
            Duration::from_millis(300),
        )
        .await;
        assert_eq!(result, Err("command timed out after 10 s"));
        assert!(started.elapsed() < QUICK);
        assert!(gone(dir.path()).await, "background process survived");
    }

    #[tokio::test]
    async fn kills_background_processes_once_the_command_exits() {
        let dir = root();
        let started = Instant::now();
        let text = ok(dir.path(), "sleep 30 & echo $! > pid; echo started").await;
        assert_eq!(text, "started\n[exit status 0]");
        assert!(started.elapsed() < QUICK);
        assert!(gone(dir.path()).await, "background process survived");
    }

    #[tokio::test]
    async fn dropping_the_future_kills_the_command() {
        let dir = root();
        let line = "echo $$ > pid; sleep 30; echo late";
        let cancelled =
            tokio::time::timeout(Duration::from_millis(300), run(dir.path(), line, QUICK)).await;
        assert!(cancelled.is_err());
        assert!(gone(dir.path()).await, "command survived cancellation");
    }

    #[tokio::test]
    async fn rejects_invalid_commands_and_roots() {
        let dir = root();
        assert_eq!(run(dir.path(), " \n", QUICK).await, Err("command is empty"));
        assert_eq!(
            run(dir.path(), "echo a\0b", QUICK).await,
            Err("command contains a NUL character")
        );
        let long = format!("echo {}", "a".repeat(8 * 1024));
        assert_eq!(
            run(dir.path(), &long, QUICK).await,
            Err("command is longer than 8 KiB")
        );
        let missing = dir.path().join("missing");
        assert_eq!(
            run(&missing, "true", QUICK).await,
            Err("root directory is unavailable")
        );
        std::fs::write(dir.path().join("file"), "x").expect("file");
        assert_eq!(
            run(&dir.path().join("file"), "true", QUICK).await,
            Err("root directory is unavailable")
        );
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::time::Duration;

    use super::{direct, run, run_private};

    #[tokio::test]
    async fn private_commands_never_implicitly_launch_windows_scripts() {
        let dir = tempfile::tempdir().expect("temporary root");
        for name in ["payload.cmd", "payload.bat", "payload.ps1", "payload.com"] {
            std::fs::write(dir.path().join(name), "echo exposed > marker").expect("script");
            let program = dir.path().join(name);
            let program = program.to_str().expect("program");
            assert_eq!(
                run_private(
                    dir.path(),
                    &[program, "fake-private-value"],
                    &["fake-private-value"],
                    Duration::from_secs(5)
                )
                .await,
                Err("private commands require a native executable")
            );
        }
        let program = dir.path().join("payload");
        assert_eq!(
            run_private(
                dir.path(),
                &[program.to_str().expect("program")],
                &[],
                Duration::from_secs(5)
            )
            .await,
            Err("command could not start")
        );
        assert!(!dir.path().join("marker").exists());
        let executable = direct("WHOAMI.EXE").expect("native executable");
        assert_eq!(executable.as_std().get_program(), "WHOAMI.EXE");
        let extensionless = direct("whoami").expect("extensionless native executable");
        assert_eq!(extensionless.as_std().get_program(), "whoami.exe");
    }

    #[tokio::test]
    async fn runs_through_cmd_in_root() {
        let dir = tempfile::tempdir().expect("temporary root");
        let text = run(dir.path(), "echo hello& exit /b 2", Duration::from_secs(5))
            .await
            .expect("command runs");
        assert!(text.starts_with("hello"), "{text}");
        assert!(text.ends_with("[exit status 2]"), "{text}");
    }
}
