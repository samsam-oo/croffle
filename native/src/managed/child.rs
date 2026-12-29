//! The bundled `croffle-node` as a child process.
//!
//! Secrets go through its standard input and output only, never through
//! arguments, the environment, or a file. The child takes the end of its
//! input as the end of this app, so closing it stops the child, also after a
//! crash.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt as _, AsyncRead, AsyncWriteExt as _, BufReader};
use tokio::process::{ChildStdin, ChildStdout, Command};
use tokio::time::timeout;
use zeroize::{Zeroize as _, Zeroizing};

use super::{FOLDER, UNSUPPORTED};
use crate::UNAVAILABLE;
use crate::keystore::well_formed;

/// Longer than any line the child writes.
const MAX_LINE_BYTES: usize = 1024;
/// More than the child's own limits for one pairing.
const PAIR_TIMEOUT: Duration = Duration::from_secs(60);
/// More than the child's own limits for looking at or opening Cua Driver.
#[cfg(any(target_os = "macos", all(unix, test)))]
const DRIVER_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the child may take to end after its input was closed. Longer than
/// the child itself takes to close the bots' browsers.
const GRACE: Duration = Duration::from_secs(3);

/// The settings of a node set up by hand that the child gets as well: where
/// its browser and screen control are, for the scopes that need them, and
/// which file it must not share. Not those that add programs or addresses,
/// or that choose the scopes.
const SETTINGS: [&str; 5] = [
    "CROFFLE_AGENT_BROWSER",
    "CROFFLE_BROWSER_PROFILES",
    "CROFFLE_CUA_DRIVER",
    "CROFFLE_NODE_STATE",
    "CROFFLE_VNC_PORT",
];

/// The child's exit status for a folder it refuses.
const EXIT_FOLDER: i32 = 66;
/// The child's exit status on a system it does not run on.
const EXIT_UNSUPPORTED: i32 = 69;

/// Where the app's own `croffle-node` is: beside the app's executable. It is
/// not looked for anywhere else.
pub(super) fn bundled() -> Option<PathBuf> {
    let name = format!("croffle-node{}", std::env::consts::EXE_SUFFIX);
    Some(std::env::current_exe().ok()?.parent()?.join(name))
}

/// Whether the child must not get the variable `name`. In any letter case,
/// as Windows reads them.
fn is_withheld(name: &OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_uppercase();
    name.starts_with("CROFFLE_") && !SETTINGS.contains(&name.as_str())
}

/// A node that the engine has just added.
#[derive(Deserialize)]
pub(super) struct Paired {
    pub id: i64,
    pub key: String,
}

impl Drop for Paired {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

/// What a running child says about its link to the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Report {
    Connecting,
    Ready,
    Busy,
    /// Connected, but without any scope that it offers.
    Waiting,
    /// The engine does not accept the node's key. The last report.
    Rejected,
    /// The child cannot go on. The last report.
    Error,
}

/// Why a child that ended by itself did.
pub(super) fn problem(code: Option<i32>) -> &'static str {
    match code {
        Some(EXIT_FOLDER) => FOLDER,
        Some(EXIT_UNSUPPORTED) => UNSUPPORTED,
        _ => UNAVAILABLE,
    }
}

/// Exchanges `token` for a node key. Dropping the future kills the child.
pub(super) async fn pair(
    program: &Path,
    origin: &str,
    token: &str,
) -> Result<Paired, &'static str> {
    #[derive(Serialize)]
    struct Input<'a> {
        origin: &'a str,
        token: &'a str,
    }

    let mut child = Child::spawn(program)?;
    let pairing = async {
        child.send(&Input { origin, token }).await?;
        let line = child.lines.next().await?;
        serde_json::from_slice::<Paired>(&line).ok()
    };
    let paired = timeout(PAIR_TIMEOUT, pairing).await.ok().flatten();
    let code = child.end().await;
    paired
        .filter(|paired| paired.id > 0 && well_formed(&paired.key))
        .ok_or_else(|| problem(code))
}

/// What the child does about Cua Driver.
#[cfg(any(target_os = "macos", all(unix, test)))]
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DriverStep {
    /// Looks at it; nothing starts and nobody is asked.
    Status,
    /// Opens the checked app so that the user can allow its permissions.
    Driver,
}

/// Cua Driver, through which bots see and control the screen, as the child
/// found it.
#[cfg(any(target_os = "macos", all(unix, test)))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Driver {
    Missing,
    /// There, but not the unmodified app that Cua AI signed.
    Invalid,
    /// Signed by Cua AI, but too old for the child. It is not opened.
    Outdated,
    /// Another program that the user configured. It is not looked at.
    Custom,
    /// Checked; what macOS allows it is not known.
    Available,
    NeedsPermissions,
    /// Both permissions are on, but no successful test capture was reported.
    Granted,
    Ready,
    /// The one inside this app, checked. It uses the app's own permissions.
    Included,
    /// The one inside this app fails the check; croffle has to be reinstalled.
    Damaged,
    /// Could not be checked.
    Unknown,
}

/// Has the child do `step` and returns what it found.
#[cfg(any(target_os = "macos", all(unix, test)))]
pub(super) async fn driver(program: &Path, step: DriverStep) -> Driver {
    #[derive(Serialize)]
    struct Input {
        screen_setup: DriverStep,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Output {
        driver: Driver,
    }

    let Ok(mut child) = Child::spawn(program) else {
        return Driver::Unknown;
    };
    let asking = async {
        child.send(&Input { screen_setup: step }).await?;
        let line = child.lines.next().await?;
        serde_json::from_slice::<Output>(&line).ok()
    };
    let output = timeout(DRIVER_TIMEOUT, asking).await.ok().flatten();
    child.end().await;
    output.map_or(Driver::Unknown, |output| output.driver)
}

/// Starts serving the folder `root` with the node key `key`. The child offers
/// no more than `scopes`.
pub(super) async fn run(
    program: &Path,
    origin: &str,
    key: &str,
    root: &str,
    scopes: u32,
) -> Result<Child, &'static str> {
    #[derive(Serialize)]
    struct Input<'a> {
        origin: &'a str,
        key: &'a str,
        root: &'a str,
        scopes: u32,
    }

    let mut child = Child::spawn(program)?;
    let input = Input {
        origin,
        key,
        root,
        scopes,
    };
    match child.send(&input).await {
        Some(()) => Ok(child),
        None => Err(problem(child.end().await)),
    }
}

/// A running child, which is killed when dropped.
pub(super) struct Child {
    process: tokio::process::Child,
    input: ChildStdin,
    lines: Lines<ChildStdout>,
}

impl Child {
    fn spawn(program: &Path) -> Result<Self, &'static str> {
        let directory = program.parent().ok_or(UNSUPPORTED)?;
        // A build without the node.
        if !program.is_file() {
            return Err(UNSUPPORTED);
        }
        let mut command = Command::new(program);
        command
            .arg("managed")
            .current_dir(directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        for (name, _) in std::env::vars_os() {
            if is_withheld(&name) {
                command.env_remove(name);
            }
        }
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut process = command.spawn().map_err(|_| UNAVAILABLE)?;
        let input = process.stdin.take().ok_or(UNAVAILABLE)?;
        let output = process.stdout.take().ok_or(UNAVAILABLE)?;
        Ok(Self {
            process,
            input,
            lines: Lines::new(output),
        })
    }

    /// `None` when the child does not take it.
    async fn send(&mut self, input: &impl Serialize) -> Option<()> {
        let mut line = Zeroizing::new(serde_json::to_vec(input).ok()?);
        line.push(b'\n');
        self.input.write_all(&line).await.ok()?;
        self.input.flush().await.ok()
    }

    /// The next report, `None` once the child has ended or says something
    /// else. Nothing is lost when the future is dropped.
    pub async fn report(&mut self) -> Option<Report> {
        #[derive(Deserialize)]
        struct Line {
            state: Report,
        }

        let line = self.lines.next().await?;
        serde_json::from_slice::<Line>(&line)
            .ok()
            .map(|line| line.state)
    }

    /// Ends the child and waits until it is gone. Returns its exit status if
    /// it ended by itself.
    pub async fn end(self) -> Option<i32> {
        let Self {
            mut process,
            input,
            lines,
        } = self;
        drop((input, lines));
        if let Ok(ended) = timeout(GRACE, process.wait()).await {
            return ended.ok()?.code();
        }
        let _ = process.kill().await;
        None
    }
}

/// Lines of bounded length.
struct Lines<R> {
    reader: BufReader<R>,
    line: Zeroizing<Vec<u8>>,
}

impl<R: AsyncRead + Unpin> Lines<R> {
    fn new(reader: R) -> Self {
        Self {
            reader: BufReader::with_capacity(MAX_LINE_BYTES, reader),
            line: Zeroizing::new(Vec::with_capacity(MAX_LINE_BYTES)),
        }
    }

    /// `None` at the end, or when a line is too long. A line that was read in
    /// part is continued by the next call.
    async fn next(&mut self) -> Option<Zeroizing<Vec<u8>>> {
        loop {
            let read = self.reader.fill_buf().await.ok()?;
            if read.is_empty() {
                return None;
            }
            let end = read.iter().position(|byte| *byte == b'\n');
            let used = end.map_or(read.len(), |end| end + 1);
            if self.line.len() + used > MAX_LINE_BYTES {
                return None;
            }
            self.line.extend_from_slice(&read[..used]);
            self.reader.consume(used);
            if end.is_some() {
                let next = Zeroizing::new(Vec::with_capacity(MAX_LINE_BYTES));
                return Some(std::mem::replace(&mut self.line, next));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tauri::async_runtime::block_on;
    use tokio::io::duplex;

    use super::*;

    #[test]
    fn lines_survive_being_interrupted_and_stay_bounded() {
        block_on(async {
            let (mut child, app) = duplex(4096);
            let mut lines = Lines::new(app);
            child.write_all(b"{\"sta").await.expect("write");
            let interrupted = timeout(Duration::from_millis(20), lines.next()).await;
            assert!(interrupted.is_err());
            child.write_all(b"te\":1}\nnext\n").await.expect("write");
            let line = lines.next().await.expect("line");
            assert_eq!(line.as_slice(), b"{\"state\":1}\n");
            let line = lines.next().await.expect("line");
            assert_eq!(line.as_slice(), b"next\n");

            let endless = vec![b'x'; MAX_LINE_BYTES + 1];
            child.write_all(&endless).await.expect("write");
            assert!(lines.next().await.is_none());
        });
    }

    #[test]
    fn settings_that_widen_a_node_are_withheld() {
        for name in [
            "CROFFLE_NODE_SCOPES",
            "CROFFLE_NODE_MCP_STDIO",
            "CROFFLE_NODE_MCP_ENDPOINTS",
            "croffle_node_mcp_stdio",
            "CROFFLE_ADDED_LATER",
        ] {
            assert!(is_withheld(OsStr::new(name)), "{name}");
        }
        for name in ["HOME", "CROFFLE_VNC_PORT", "Croffle_Agent_Browser"] {
            assert!(!is_withheld(OsStr::new(name)), "{name}");
        }
    }

    #[test]
    fn a_child_that_ended_by_itself_says_why_only_through_its_exit_status() {
        assert_eq!(problem(Some(66)), FOLDER);
        assert_eq!(problem(Some(69)), UNSUPPORTED);
        for code in [None, Some(0), Some(1), Some(101)] {
            assert_eq!(problem(code), UNAVAILABLE);
        }
    }
}
