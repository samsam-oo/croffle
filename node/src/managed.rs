//! `croffle managed`: the node as a child of croffle's desktop app.
//!
//! The app starts it with private pipes for stdin and stdout and writes one
//! JSON line of at most 16 KiB:
//!
//! - `{"origin","token"}` pairs once and answers `{"id","key"}`. The app
//!   keeps the key; the node writes no file.
//! - `{"origin","key","root","scopes"}` keeps the engine link up and writes
//!   `{"state"}` lines: `connecting`, `ready`, `waiting` (nothing granted),
//!   `busy`, and, before a failing exit, `rejected` or `error`. Only the
//!   latest state counts; one the app was too slow to read may be left out.
//! - `{"screen_setup"}`, on macOS only, answers `{"driver"}` once: whether
//!   Cua Driver is there and fit for the AI's Computer Use. `status` only
//!   looks. `driver`, for a user who agreed to it, also opens the installed
//!   app's own guide to its macOS permissions, which outlives the node. It
//!   takes no secret, reaches no engine, and never runs what
//!   `CROFFLE_CUA_DRIVER` names.
//!
//! In every case the node ends as soon as stdin does, or anything more
//! arrives on it, so it does not outlive the app. That takes at most half a
//! second, even while it connects or the engine is silent, or two and a half
//! while bots' browsers may have to save their profiles. The service of a
//! Cua Driver that comes with croffle ends with it, also when it is killed.
//!
//! `scopes` are the bits of [`crate::wire`] that the user chose, at least
//! one: the node offers exactly those, and a wider grant changes nothing.
//! Without the field it offers `files` alone, as setups from before it did.
//! The capabilities are those of `croffle run` and need the same local
//! programs and settings: a browser needs `CROFFLE_AGENT_BROWSER` and
//! `CROFFLE_BROWSER_PROFILES`; without `CROFFLE_VNC_PORT`, screen sharing
//! is built in on macOS and Windows (local permission required).
//! The AI's Computer Use uses `CROFFLE_CUA_DRIVER` or else the Cua Driver
//! included in the app, which starts with the first tool call and on macOS
//! acts with croffle's own permissions. A macOS build without one uses the
//! Cua-signed app, also without being asked for.
//! Whatever is missing never keeps the rest from working. MCP reaches
//! servers on loopback and, together with `shell`, programs entered in the
//! app; the aliases in `CROFFLE_NODE_MCP_STDIO` do not count, and the app
//! does not pass on `CROFFLE_NODE_MCP_ENDPOINTS`.
//!
//! The folder must be the home folder or one that reaches no keys, settings,
//! or programs (see the `folder` module). In the home folder the file tools
//! stay away from those (see the `home` module). The shell, MCP programs, and
//! the screen are not limited to the folder. No setting changes folder or
//! scopes, and the node never touches the state file of one set up by hand.
//! Token and key are never logged, and it refuses to run with a terminal or,
//! on Unix, anything else but a pipe or socket.
//!
//! Exit statuses: 0 stopped or paired, and else those of [`Error::status`].

mod folder;
mod home;

use std::fmt;
use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::sync::watch;

use crate::client::{self, Config, Engine, Status};
use crate::{mcp, wire};

pub(crate) use folder::standalone_home;
pub(crate) use home::Home;

/// Longest accepted input line, with its line break.
const MAX_INPUT: usize = 16 * 1024;
/// Time to close the link and finish file writes once the app is gone.
const GRACE: Duration = Duration::from_millis(500);
/// The same with bots' browsers, less than the app waits for the node.
const BROWSER_GRACE: Duration = Duration::from_millis(2500);

/// Why the managed node ended by itself. Never holds input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Stdin or stdout is not private.
    Pipes,
    /// Not one valid input line.
    Input,
    /// The folder must not be shared, or cannot be.
    Folder(&'static str),
    /// macOS is older than the node supports.
    Unsupported,
    /// Pairing or the link failed.
    Failed(&'static str),
}

impl Error {
    /// The exit status, named as in BSD `sysexits.h`.
    pub fn status(self) -> u8 {
        match self {
            Self::Failed(_) => 1,
            Self::Pipes => 64,       // EX_USAGE
            Self::Input => 65,       // EX_DATAERR
            Self::Folder(_) => 66,   // EX_NOINPUT
            Self::Unsupported => 69, // EX_UNAVAILABLE
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Pipes => "managed is only for Croffle's desktop app, over private pipes",
            Self::Input => "invalid input from the desktop app",
            Self::Unsupported => "the node needs macOS 14 or later",
            Self::Folder(reason) | Self::Failed(reason) => reason,
        })
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Request {
    Pair(Pair),
    Run(Run),
    Setup(Setup),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    origin: String,
    token: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    origin: String,
    key: String,
    root: PathBuf,
    #[serde(default = "files_only")]
    scopes: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Setup {
    screen_setup: mcp::Step,
}

/// The scopes of a setup from before they could be chosen.
fn files_only() -> u32 {
    wire::FILES
}

#[derive(Serialize)]
struct Paired<'a> {
    id: i64,
    key: &'a str,
}

#[derive(Serialize)]
struct State {
    state: Status,
}

#[derive(Serialize)]
struct Found {
    driver: mcp::DriverState,
}

/// Runs the managed node until it paired, was stopped, or failed.
pub fn run() -> Result<(), Error> {
    if !private() {
        return Err(Error::Pipes);
    }
    if !supported() {
        return Err(Error::Unsupported);
    }
    let request = read()?;
    let grace = match &request {
        Request::Run(run) if run.scopes & wire::BROWSER != 0 => BROWSER_GRACE,
        _ => GRACE,
    };
    let (stop, stopped) = watch::channel(false);
    watch_parent(stop.clone(), grace)?;
    match request {
        Request::Pair(request) => pair(request, stopped),
        Request::Run(request) => serve(request, stop, stopped),
        Request::Setup(request) => setup(&request, stopped),
    }
}

/// Whether nobody but the parent reads stdout or types into stdin.
fn private() -> bool {
    let terminal = io::stdin().is_terminal() || io::stdout().is_terminal();
    #[cfg(unix)]
    let pipes = is_pipe(io::stdin()) && is_pipe(io::stdout());
    // Safe Rust cannot tell a pipe from a file on Windows.
    #[cfg(not(unix))]
    let pipes = true;
    pipes && !terminal
}

#[cfg(unix)]
fn is_pipe(stream: impl std::os::fd::AsFd) -> bool {
    use rustix::fs::{FileType, fstat};
    fstat(stream).is_ok_and(|stat| {
        matches!(
            FileType::from_raw_mode(stat.st_mode),
            FileType::Fifo | FileType::Socket
        )
    })
}

#[cfg(target_os = "macos")]
fn supported() -> bool {
    let system = rustix::system::uname();
    system.release().to_str().is_ok_and(is_macos_14)
}

#[cfg(not(target_os = "macos"))]
fn supported() -> bool {
    true
}

/// Whether the Darwin kernel `release` is that of macOS 14 or later.
#[cfg(any(target_os = "macos", test))]
fn is_macos_14(release: &str) -> bool {
    release
        .split('.')
        .next()
        .and_then(|major| major.parse::<u32>().ok())
        .is_some_and(|major| major >= 23)
}

/// The app's one input line.
fn read() -> Result<Request, Error> {
    let mut raw = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_INPUT as u64)
        .read_until(b'\n', &mut raw)
        .map_err(|_| Error::Input)?;
    parse(&raw)
}

/// Parses a whole line; one cut short by the bound or the end of input is
/// refused, as are no scopes and unknown ones.
fn parse(raw: &[u8]) -> Result<Request, Error> {
    let line = raw.strip_suffix(b"\n").ok_or(Error::Input)?;
    let request: Request = serde_json::from_slice(line).map_err(|_| Error::Input)?;
    let (secret, scopes) = match &request {
        Request::Pair(pair) => (&pair.token, wire::ALL),
        Request::Run(run) => (&run.key, run.scopes),
        Request::Setup(_) => return Ok(request),
    };
    if client::is_secret(secret) && scopes != 0 && scopes & !wire::ALL == 0 {
        Ok(request)
    } else {
        Err(Error::Input)
    }
}

/// Stops the node when stdin ends, whatever else it is doing: first through
/// `stop`, then, after `grace`, by ending the process.
fn watch_parent(stop: watch::Sender<bool>, grace: Duration) -> Result<(), Error> {
    thread::Builder::new()
        .spawn(move || {
            // The end of input, an error, and unexpected input all stop it.
            let _ = io::stdin().lock().read_exact(&mut [0]);
            stop.send_replace(true);
            thread::sleep(grace);
            process::exit(0);
        })
        .map(|_| ())
        .map_err(|_| Error::Failed("could not watch the desktop app"))
}

fn runtime() -> Result<tokio::runtime::Runtime, Error> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|_| Error::Failed("could not start the async runtime"))
}

/// `value` as one line for the app.
fn line(value: &impl Serialize) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    Ok(line)
}

fn print(value: &impl Serialize) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    stdout.write_all(&line(value)?)?;
    stdout.flush()
}

fn pair(request: Pair, mut stopped: watch::Receiver<bool>) -> Result<(), Error> {
    let engine = Engine::parse(&request.origin).map_err(|_| Error::Input)?;
    let paired = runtime()?
        .block_on(async {
            tokio::select! {
                paired = client::pair_token(engine, &request.token) => paired,
                () = client::stopped(&mut stopped) => Err("the desktop app stopped the pairing"),
            }
        })
        .map_err(Error::Failed)?;
    print(&Paired {
        id: paired.id(),
        key: paired.key(),
    })
    .map_err(|_| Error::Failed("could not answer the desktop app"))
}

fn setup(request: &Setup, mut stopped: watch::Receiver<bool>) -> Result<(), Error> {
    if !cfg!(target_os = "macos") {
        return Err(Error::Unsupported);
    }
    let driver = runtime()?.block_on(async {
        tokio::select! {
            driver = mcp::setup(request.screen_setup) => Ok(driver),
            () = client::stopped(&mut stopped) => {
                Err(Error::Failed("the desktop app stopped the check"))
            }
        }
    })?;
    print(&Found { driver }).map_err(|_| Error::Failed("could not answer the desktop app"))
}

fn serve(
    request: Run,
    stop: watch::Sender<bool>,
    stopped: watch::Receiver<bool>,
) -> Result<(), Error> {
    let (status, states) = watch::channel(Status::Connecting);
    let browsers = request.scopes & wire::BROWSER != 0;
    let (config, runtime) = prepare(request, status).inspect_err(|_| {
        // The exit status says the same to an app that no longer reads.
        let _ = print(&State {
            state: Status::Error,
        });
    })?;
    // Its service starts with the first tool call.
    let driver = config.computer().app();
    let link = async {
        let ended = client::run(config, stopped).await;
        tokio::join!(
            async {
                if browsers {
                    mcp::close_browsers().await;
                }
            },
            async {
                if let Some(driver) = driver {
                    driver.stop().await;
                }
            },
        );
        ended
    };
    let (ended, ()) = runtime.block_on(async { tokio::join!(link, report(states, stop)) });
    ended.map_err(Error::Failed)
}

fn prepare(
    request: Run,
    status: watch::Sender<Status>,
) -> Result<(Config, tokio::runtime::Runtime), Error> {
    let engine = Engine::parse(&request.origin).map_err(|_| Error::Input)?;
    let root = folder::check(&request.root).map_err(Error::Folder)?;
    let config = Config::managed(engine, request.key, root, request.scopes, status);
    Ok((config, runtime()?))
}

/// Writes every new state until the link's side is gone, the last one
/// included. An app that stopped reading them stops the node.
async fn report(mut states: watch::Receiver<Status>, stop: watch::Sender<bool>) {
    let mut stdout = tokio::io::stdout();
    loop {
        let state = *states.borrow_and_update();
        let written = async {
            stdout.write_all(&line(&State { state })?).await?;
            stdout.flush().await
        };
        if written.await.is_err() {
            stop.send_replace(true);
            return;
        }
        if states.changed().await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Error, MAX_INPUT, Request, is_macos_14, parse};
    use crate::mcp::Step;
    use crate::wire::{ALL, FILES};

    const SECRET: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const ORIGIN: &str = "https://engine.example.com";

    #[test]
    fn input_is_one_whole_line_of_one_known_shape() {
        let pair = format!(r#"{{"origin":"{ORIGIN}","token":"{SECRET}"}}"#);
        let run = format!(r#"{{"origin":"{ORIGIN}","key":"{SECRET}","root":"/work"}}"#);
        assert!(matches!(
            parse(format!("{pair}\n").as_bytes()),
            Ok(Request::Pair(_))
        ));
        let with = |scopes: &str| run.replace("\"root\"", &format!("\"scopes\":{scopes},\"root\""));
        for (run, scopes) in [(run.clone(), FILES), (with("1"), 1), (with("31"), ALL)] {
            assert!(
                matches!(
                    parse(format!("{run}\r\n").as_bytes()),
                    Ok(Request::Run(request)) if request.scopes == scopes
                ),
                "{run}"
            );
        }
        for (step, expected) in [("status", Step::Status), ("driver", Step::Driver)] {
            let setup = format!("{{\"screen_setup\":\"{step}\"}}\n");
            assert!(matches!(
                parse(setup.as_bytes()),
                Ok(Request::Setup(request)) if request.screen_setup == expected
            ));
        }
        for bad in [
            "{\"screen_setup\":\"grant\"}\n".to_owned(),
            format!("{{\"screen_setup\":\"status\",\"key\":\"{SECRET}\"}}\n"),
            String::new(),
            "\n".to_owned(),
            pair.clone(),
            " ".repeat(MAX_INPUT),
            format!("{pair}{pair}\n"),
            format!("{}\n", pair.replace(SECRET, "short")),
            format!("{}\n", run.replace(SECRET, &SECRET.to_uppercase())),
            format!("{}\n", run.replace(r#","root":"/work""#, "")),
            format!("{}\n", with("0")),
            format!("{}\n", with("32")),
            format!("{}\n", with("-1")),
            format!("{}\n", with("null")),
            format!("{}\n", with("\"all\"")),
            format!("{}\n", run.replace("\"root\"", "\"token\":\"x\",\"root\"")),
        ] {
            assert_eq!(parse(bad.as_bytes()).err(), Some(Error::Input), "{bad:?}");
        }
    }

    #[test]
    fn macos_needs_the_kernel_of_version_14() {
        for (release, supported) in [
            ("21.6.0", false),
            ("22.6.0", false),
            ("23.0.0", true),
            ("25.1.0", true),
            ("", false),
            ("unknown", false),
        ] {
            assert_eq!(is_macos_14(release), supported, "{release}");
        }
    }
}
