//! The command line of the `croffle` binary, which only calls [`main`].
//!
//! It is in the library because an optimized build compiles the `async fn`s a
//! crate awaits again in that crate: in the binary, that was half of the node.
//!
//! - `croffle --help` prints the usage, `croffle --version` the name and
//!   version.
//! - `croffle channel` delegates to the AI turn's channel client, including
//!   its help and exit statuses.
//! - `croffle pair` reads one pairing link `<origin>/#pair=<token>`
//!   (never from arguments, which other users can see, nor from the shell
//!   history): from a pipe, which must hold exactly that one line, or, when
//!   stdin is a terminal, from one line typed or pasted at a prompt. It
//!   redeems the link for a node key and writes a new state file (see
//!   [`crate::paths`] for its default location and
//!   `CROFFLE_NODE_STATE`). The engine keeps the node pending until it is
//!   approved in the app. With the default state file it then installs and
//!   starts the background service, unless `--no-daemon` says otherwise; on
//!   macOS, `--computer-use` is passed on to the service. A pairing counts
//!   even when the service cannot be installed.
//! - `croffle daemon install`, `restart`, `status`, and `uninstall` manage
//!   that service (see [`crate::daemon`]). `install` also takes
//!   `--computer-use` on macOS and saves the settings in its environment;
//!   `restart` keeps the saved ones. `status` exits with status 0 only while
//!   the service is running. `croffle daemon run <state file>` is what the
//!   service itself starts, so the usage leaves it out.
//! - `croffle run` keeps the outbound engine link up, serving the
//!   capabilities in `CROFFLE_NODE_SCOPES` (default `shell,files,mcp`, plus
//!   `screen` on macOS; `none` or an explicit list always wins) that the
//!   engine granted. Shell commands start in the user's home folder; file
//!   tools are confined there and leave keys and settings alone. The screen
//!   is the node's own on macOS and Windows, or the loopback VNC server named by
//!   `CROFFLE_VNC_PORT` on any platform (see [`crate::screen`]).
//!   Once the state file and home are accepted, it prints one stderr line
//!   saying whether the AI's Computer Use is on (with the cua-driver path)
//!   or off and why (see [`crate::mcp::Computer`]). Plain `run`
//!   takes the driver only from `CROFFLE_CUA_DRIVER`. When the scopes offer
//!   `browser`, which is never a default, a second line says whether the
//!   bots' browsers are on (see [`crate::mcp::browser_summary`]).
//!   `mcp` lets the engine use MCP servers through this node: ones on
//!   loopback, the exact URLs in `CROFFLE_NODE_MCP_ENDPOINTS` (a comma
//!   list), the programs `CROFFLE_NODE_MCP_STDIO` (a JSON object by alias)
//!   names, and, only together with `shell`, the commands entered in the
//!   app. While the scopes offer `mcp`, a bad `CROFFLE_NODE_MCP_STDIO` fails
//!   the start.
//!   `SIGINT` or `SIGTERM` closes the link, then any open bot browsers, and
//!   exits with status 0. Only one `run` at a time serves a state file.
//! - `croffle run --computer-use` (macOS only) is `run` with Computer
//!   Use through a Cua-signed app: the `CuaDriver.app` beside the real
//!   `croffle` executable, as in croffle's macOS bundle, or, only when
//!   nothing is there, `/Applications/CuaDriver.app`, which croffle's
//!   `install-macos.sh` installs. It is checked at start, before the state
//!   file, and any problem fails the start with the next step instead of
//!   running with Computer Use off or with another copy: the app missing,
//!   modified, or not signed by Cua (team `YCK386LBJ7`, identifier
//!   `com.trycua.driver`), a bundled app older than 0.78.0, or the screen
//!   scope left out of `CROFFLE_NODE_SCOPES`. The bundled app's service
//!   runs from before the link starts until the node ends, on a socket in a
//!   private directory of this run, and its own window asks for the macOS
//!   permissions it lacks. It ignores `CROFFLE_CUA_DRIVER` entirely.
//!   Elsewhere the flag is refused.
//! - `croffle managed` is not for people, so the usage leaves it out:
//!   croffle's desktop app runs its bundled node this way, over private pipes
//!   and without a state file, serving the capabilities the user chose there
//!   (see [`crate::managed`], also for its exit statuses).
//!
//! Invalid commands print the usage on stderr and exit with status 64. Read
//! arguments as OS strings so invalid UTF-8 can be rejected without panicking.

use std::ffi::OsString;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::client::{self, Config, State};
use crate::daemon;
use crate::managed;
use crate::mcp::{self, Computer, NEEDS_PERMISSIONS, NOT_MACOS};
use crate::paths::StatePath;
use crate::shutdown;
use tokio::sync::watch;

const VERSION_LINE: &str = concat!("croffle ", env!("CARGO_PKG_VERSION"));
#[cfg(target_os = "macos")]
const USAGE: &str = "usage: croffle [--help | --version]
       croffle pair [--no-daemon | --computer-use]
                                   Pair this computer and run it in the background
       croffle run [--computer-use]
                                   Run the paired node in this terminal
       croffle daemon <install [--computer-use] | restart | status | uninstall>
                                   Control the background service
       croffle channel <command>   Use a linked channel during an AI turn";
#[cfg(not(target_os = "macos"))]
const USAGE: &str = "usage: croffle [--help | --version]
       croffle pair [--no-daemon]  Pair this computer and run it in the background
       croffle run                 Run the paired node in this terminal
       croffle daemon <install | restart | status | uninstall>
                                   Control the background service
       croffle channel <command>   Use a linked channel during an AI turn";

/// Exit status for invalid command-line usage (BSD `EX_USAGE`).
const EXIT_USAGE: u8 = 64;

const SCOPES_ENV: &str = "CROFFLE_NODE_SCOPES";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Help,
    Version,
    Pair {
        no_daemon: bool,
        computer_use: bool,
    },
    Run {
        computer_use: bool,
    },
    Install {
        computer_use: bool,
    },
    Restart,
    Status,
    Uninstall,
    /// What the background service starts, for this state file.
    Service(PathBuf),
    Managed,
    Usage,
}

/// Parses the arguments after `croffle`, except those of `channel`.
fn parse(args: &[OsString]) -> Command {
    const COMPUTER_USE: &str = "--computer-use";
    // A state file path need not be UTF-8; everything else is.
    if let [daemon, run, state] = args
        && daemon == "daemon"
        && run == "run"
    {
        return Command::Service(state.into());
    }
    let Some(args) = args
        .iter()
        .map(|arg| arg.to_str())
        .collect::<Option<Vec<_>>>()
    else {
        return Command::Usage;
    };
    match args.as_slice() {
        ["--help"] => Command::Help,
        ["--version"] => Command::Version,
        ["pair"] => Command::Pair {
            no_daemon: false,
            computer_use: false,
        },
        // Computer Use is a setting of the service, so the two exclude each
        // other.
        ["pair", "--no-daemon"] => Command::Pair {
            no_daemon: true,
            computer_use: false,
        },
        ["pair", COMPUTER_USE] => Command::Pair {
            no_daemon: false,
            computer_use: true,
        },
        ["run"] => Command::Run {
            computer_use: false,
        },
        ["run", COMPUTER_USE] => Command::Run { computer_use: true },
        ["daemon", "install"] => Command::Install {
            computer_use: false,
        },
        ["daemon", "install", COMPUTER_USE] => Command::Install { computer_use: true },
        ["daemon", "restart"] => Command::Restart,
        ["daemon", "status"] => Command::Status,
        ["daemon", "uninstall"] => Command::Uninstall,
        ["managed"] => Command::Managed,
        _ => Command::Usage,
    }
}

fn print_line(line: &str) -> ExitCode {
    match writeln!(std::io::stdout(), "{line}") {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// [`print_line`] for a command that can also fail otherwise.
fn say(line: &str) -> Result<(), String> {
    writeln!(std::io::stdout(), "{line}").map_err(|_| "could not write to stdout".to_owned())
}

/// Runs the `croffle` binary.
pub fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match args.first().and_then(|arg| arg.to_str()) {
        Some(croffle_provider::WORKER) if args.len() == 1 => croffle_provider::run_worker(true),
        Some("channel") => croffle_channel::run(args.into_iter().skip(1)),
        _ => node(parse(&args)),
    }
}

fn node(command: Command) -> ExitCode {
    let result = match command {
        Command::Help => return print_line(USAGE),
        Command::Version => return print_line(VERSION_LINE),
        Command::Usage => {
            let _ = writeln!(std::io::stderr(), "{USAGE}");
            return ExitCode::from(EXIT_USAGE);
        }
        Command::Managed => {
            return match managed::run() {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    let _ = writeln!(std::io::stderr(), "croffle node: {error}");
                    ExitCode::from(error.status())
                }
            };
        }
        Command::Pair {
            no_daemon,
            computer_use,
        } => pair(no_daemon, computer_use),
        Command::Run { computer_use } => run(computer_use),
        Command::Install { computer_use } => install(computer_use),
        Command::Restart => daemon::restart().and_then(|started| {
            say(if started {
                "restarted with the settings saved at installation"
            } else {
                STARTS_LATER
            })
        }),
        Command::Status => match daemon::status() {
            Ok((text, running)) => {
                let printed = print_line(&text);
                return if running { printed } else { ExitCode::FAILURE };
            }
            Err(message) => Err(message),
        },
        Command::Uninstall => uninstall(),
        Command::Service(state) => daemon::run(&state),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            let _ = writeln!(std::io::stderr(), "croffle node: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Adds the state file path to a state file error, so the operator knows
/// which file to fix or remove.
fn at(path: &Path) -> impl Fn(&str) -> String {
    move |message: &str| format!("{message} (state file {})", path.display())
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|_| "could not start the async runtime".to_owned())
}

const STARTED: &str =
    "running in the background; it starts again when you sign in (croffle daemon status)";
const STARTED_AT_BOOT: &str =
    "running in the background; it starts again when this computer starts (croffle daemon status)";
const STARTS_LATER: &str = "installed; it starts when you sign in (croffle daemon status)";

fn pair(no_daemon: bool, computer_use: bool) -> Result<(), String> {
    if computer_use && !cfg!(target_os = "macos") {
        return Err(NOT_MACOS.to_owned());
    }
    let state_path = StatePath::from_env()?;
    state_path.prepare(true)?;
    let path = state_path.file();
    // Check the destination before spending the single-use link.
    State::check_new(path).map_err(at(path))?;
    let stdin = std::io::stdin();
    let link = if stdin.is_terminal() {
        let mut stderr = std::io::stderr();
        write!(
            stderr,
            "Paste the node pairing link from the app and press Enter: "
        )
        .and_then(|()| stderr.flush())
        .map_err(|_| "could not write to stderr")?;
        client::read_link_line(stdin.lock())?
    } else {
        client::read_link(stdin.lock())?
    };
    let state = runtime()?.block_on(client::pair(&link))?;
    state.save(path).map_err(at(path))?;
    say(&format!(
        "paired node {} with {}; approve it in the app before it can act\nstate saved in {}",
        state.id(),
        state.engine().origin(),
        path.display(),
    ))?;
    // Another place for the state file is the choice of someone who starts
    // the node another way, such as in a container.
    if no_daemon || !state_path.is_default() {
        let flag = if computer_use { " --computer-use" } else { "" };
        eprintln!(
            "croffle node: not running yet; start it with `croffle run{flag}`, or in the \
             background with `croffle daemon install{flag}`"
        );
        return Ok(());
    }
    match install_service(path, computer_use, false) {
        Ok(line) => say(line),
        Err(reason) => {
            eprintln!(
                "croffle node: paired, but the background service could not be installed: \
                 {reason}; run `croffle daemon install` to try again or `croffle run` to run it \
                 here"
            );
            Ok(())
        }
    }
}

fn install(computer_use: bool) -> Result<(), String> {
    let state_path = StatePath::from_env()?;
    state_path.prepare(false)?;
    say(install_service(state_path.file(), computer_use, true)?)
}

/// Installs the service for the paired node of `path` and returns the line
/// that says so. Settings that `croffle run` would refuse fail here, rather
/// than again and again in the background.
fn install_service(path: &Path, computer_use: bool, replace: bool) -> Result<&'static str, String> {
    configure(path, computer_use)?;
    let installed = daemon::install(path, computer_use, replace)?;
    for note in &installed.notes {
        eprintln!("croffle node: {note}");
    }
    Ok(match (installed.started, installed.at_boot) {
        (true, true) => STARTED_AT_BOOT,
        (true, false) => STARTED,
        (false, _) => STARTS_LATER,
    })
}

fn uninstall() -> Result<(), String> {
    // The service knows its state file; this one matters only without it.
    let state_path = StatePath::from_env().ok();
    let removed = daemon::uninstall(state_path.as_ref().map(StatePath::file))?;
    say(if removed {
        "the background service is removed; this computer stays paired"
    } else {
        "the background service is not installed"
    })
}

/// Checks the settings in the environment and the state file of `path`.
/// Returns the scopes to offer and what the node needs to run.
fn configure(path: &Path, computer_use: bool) -> Result<(u32, Config), String> {
    if computer_use && !cfg!(target_os = "macos") {
        return Err(NOT_MACOS.to_owned());
    }
    let scopes = match std::env::var_os(SCOPES_ENV) {
        None => client::parse_scopes(None)?,
        Some(value) => client::parse_scopes(Some(
            value.to_str().ok_or("CROFFLE_NODE_SCOPES must be UTF-8")?,
        ))?,
    };
    let computer = if computer_use {
        Computer::signed_app(scopes)?
    } else {
        Computer::from_env(scopes)
    };
    let config = Config::new(path, scopes, computer).map_err(at(path))?;
    Ok((scopes, config))
}

fn run(computer_use: bool) -> Result<(), String> {
    if computer_use && !cfg!(target_os = "macos") {
        return Err(NOT_MACOS.to_owned());
    }
    let state_path = StatePath::from_env()?;
    state_path.prepare(false)?;
    let path = state_path.file();
    let (scopes, config) = configure(path, computer_use)?;
    // Held until this process ends.
    let _lock = daemon::lock(path)?;
    eprintln!("croffle node: {}", config.computer());
    if let Some(summary) = mcp::browser_summary(scopes) {
        eprintln!("croffle node: {summary}");
    }
    let app = config.computer().app();
    runtime()?.block_on(async {
        let (stop, stopped) = watch::channel(false);
        let signal = shutdown::signal()?;
        tokio::spawn(async move {
            signal.await;
            // `run` holds the receiver until it returns.
            let _ = stop.send(true);
        });
        let ended = async {
            if let Some(app) = &app
                && !app.start().await?
            {
                eprintln!("croffle node: {NEEDS_PERMISSIONS}");
            }
            client::run(config, stopped).await
        }
        .await;
        // However the link ended, browsers must save their profiles first.
        mcp::close_browsers().await;
        if let Some(app) = &app {
            app.stop().await;
        }
        ended?;
        eprintln!("croffle node: stopped");
        Ok::<(), String>(())
    })
}

#[cfg(test)]
mod tests {
    use super::{Command, parse};
    use std::ffi::OsString;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn accepts_exactly_the_known_commands() {
        let pair = |no_daemon, computer_use| Command::Pair {
            no_daemon,
            computer_use,
        };
        for (list, command) in [
            (&["--help"][..], Command::Help),
            (&["--version"], Command::Version),
            (&["pair"], pair(false, false)),
            (&["pair", "--no-daemon"], pair(true, false)),
            (&["pair", "--computer-use"], pair(false, true)),
            (
                &["run"],
                Command::Run {
                    computer_use: false,
                },
            ),
            (
                &["run", "--computer-use"],
                Command::Run { computer_use: true },
            ),
            (
                &["daemon", "install"],
                Command::Install {
                    computer_use: false,
                },
            ),
            (
                &["daemon", "install", "--computer-use"],
                Command::Install { computer_use: true },
            ),
            (&["daemon", "restart"], Command::Restart),
            (&["daemon", "status"], Command::Status),
            (&["daemon", "uninstall"], Command::Uninstall),
            (
                &["daemon", "run", "/s/node.state"],
                Command::Service("/s/node.state".into()),
            ),
            (&["managed"], Command::Managed),
        ] {
            assert_eq!(parse(&args(list)), command, "{list:?}");
        }
    }

    #[test]
    fn rejects_everything_else() {
        for case in [
            &[][..],
            &["-V"],
            &["--help", "extra"],
            &["version"],
            &["--version=1"],
            &["--version", "--version"],
            &["--version", "extra"],
            &["connect", "--version"],
            &["node"],
            &["node", "pair"],
            &["node", "run"],
            &["node", "managed"],
            &["node", "--help"],
            &["pair", "https://engine.example.com/#pair=x"],
            &["pair", "--no-daemon", "--no-daemon"],
            &["pair", "--no-daemon", "--computer-use"],
            &["pair", "--computer-use", "--no-daemon"],
            &["pair", "--computer-use", "--computer-use"],
            &["--no-daemon", "pair"],
            &["run", "--now"],
            &["run", "--no-daemon"],
            &["run", "--computer-use", "--computer-use"],
            &["run", "--computer-use=1"],
            &["run", "--Computer-Use"],
            &["--computer-use", "run"],
            &["--computer-use"],
            &["daemon"],
            &["daemon", "run"],
            &["daemon", "run", "/s", "extra"],
            &["daemon", "start"],
            &["daemon", "install", "extra"],
            &["daemon", "restart", "--computer-use"],
            &["daemon", "status", "extra"],
            &["daemon", "uninstall", "extra"],
            &["managed", "run"],
            &["--managed"],
            &["Run"],
        ] {
            assert_eq!(parse(&args(case)), Command::Usage, "{case:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_non_utf8_argument() {
        use std::os::unix::ffi::OsStringExt;
        let invalid = OsString::from_vec(vec![b'-', b'-', 0xff]);
        assert_eq!(parse(&[invalid]), Command::Usage);
    }
}
