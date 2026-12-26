//! croffle node command line.
//!
//! - `croffle-node --version` prints the name and version.
//! - `croffle-node pair` reads one pairing link `<origin>/#pair=<token>`
//!   (never from arguments, which other users can see, nor from the shell
//!   history): from a pipe, which must hold exactly that one line, or, when
//!   stdin is a terminal, from one line typed or pasted at a prompt. It
//!   redeems the link for a node key and writes a new state file (see
//!   [`croffle_node::paths`] for its default location and
//!   `CROFFLE_NODE_STATE`). The engine keeps the node pending until it is
//!   approved in the app.
//! - `croffle-node run` keeps the outbound engine link up, serving the
//!   capabilities in `CROFFLE_NODE_SCOPES` (default `shell,files,mcp`, plus
//!   `screen` on macOS; `none` or an explicit list always wins) that the
//!   engine granted, inside `CROFFLE_NODE_ROOT`. The root has no default on
//!   purpose: the operator picks what the node's tools may touch. The screen
//!   is the node's own on macOS, or the loopback VNC server named by
//!   `CROFFLE_VNC_PORT` on any platform (see [`croffle_node::screen`]).
//!   Once the state file and root are accepted, it prints one stderr line
//!   saying whether the AI's Computer Use is on (with the cua-driver path)
//!   or off and why (see [`croffle_node::mcp::Computer`]). Plain `run`
//!   takes the driver only from `CROFFLE_CUA_DRIVER`. When the scopes offer
//!   `browser`, which is never a default, a second line says whether the
//!   bots' browsers are on (see [`croffle_node::mcp::browser_summary`]).
//!   `mcp` lets the engine use MCP servers through this node: ones on
//!   loopback, the exact URLs in `CROFFLE_NODE_MCP_ENDPOINTS` (a comma
//!   list), the programs `CROFFLE_NODE_MCP_STDIO` (a JSON object by alias)
//!   names, and, only together with `shell`, the commands entered in the
//!   app. While the scopes offer `mcp`, a bad `CROFFLE_NODE_MCP_STDIO` fails
//!   the start.
//!   `SIGINT` or `SIGTERM` closes the link, then any open bot browsers, and
//!   exits with status 0.
//! - `croffle-node run --computer-use` (macOS only) is `run` with Computer
//!   Use through a Cua-signed app: the `CuaDriver.app` beside the real
//!   `croffle-node` executable, as in croffle's macOS bundle, or, only when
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
//! - `croffle-node managed` is not for people, so the usage leaves it out:
//!   croffle's desktop app runs its bundled node this way, over private pipes
//!   and without a state file, serving the capabilities the user chose there
//!   (see [`croffle_node::managed`], also for its exit statuses).
//!
//! Any other invocation prints the usage and exits with status 64; failures
//! print one line on stderr and exit with status 1. Arguments and
//! environment values are compared as raw OS strings, so input that is not
//! valid UTF-8 is rejected instead of panicking.

use std::ffi::OsString;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use croffle_node::client::{self, Config, State};
use croffle_node::managed;
use croffle_node::mcp::{self, Computer, NEEDS_PERMISSIONS, NOT_MACOS};
use croffle_node::paths::StatePath;
use croffle_node::shutdown;
use tokio::sync::watch;

const VERSION_LINE: &str = concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION"));
#[cfg(target_os = "macos")]
const USAGE: &str = concat!(
    "usage: ",
    env!("CARGO_PKG_NAME"),
    " [--version | pair | run [--computer-use]]"
);
#[cfg(not(target_os = "macos"))]
const USAGE: &str = concat!(
    "usage: ",
    env!("CARGO_PKG_NAME"),
    " [--version | pair | run]"
);

/// Exit status for invalid command-line usage (BSD `EX_USAGE`).
const EXIT_USAGE: u8 = 64;

const ROOT_ENV: &str = "CROFFLE_NODE_ROOT";
const SCOPES_ENV: &str = "CROFFLE_NODE_SCOPES";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Version,
    Pair,
    /// `run`, with `--computer-use` when `computer_use`.
    Run {
        computer_use: bool,
    },
    Managed,
    Usage,
}

/// Parses the arguments after the program name.
fn parse<I>(args: I) -> Command
where
    I: IntoIterator<Item = OsString>,
{
    let mut args = args.into_iter();
    match (args.next(), args.next(), args.next()) {
        (Some(first), None, None) if first == "--version" => Command::Version,
        (Some(first), None, None) if first == "pair" => Command::Pair,
        (Some(first), None, None) if first == "managed" => Command::Managed,
        (Some(first), None, None) if first == "run" => Command::Run {
            computer_use: false,
        },
        (Some(first), Some(flag), None) if first == "run" && flag == "--computer-use" => {
            Command::Run { computer_use: true }
        }
        _ => Command::Usage,
    }
}

fn main() -> ExitCode {
    let result = match parse(std::env::args_os().skip(1)) {
        Command::Version => {
            return match writeln!(std::io::stdout(), "{VERSION_LINE}") {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::FAILURE,
            };
        }
        Command::Usage => {
            // Nothing useful can be done if stderr itself is unwritable.
            let _ = writeln!(std::io::stderr(), "{USAGE}");
            return ExitCode::from(EXIT_USAGE);
        }
        Command::Managed => {
            return match managed::run() {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    let _ = writeln!(std::io::stderr(), "croffle-node: {error}");
                    ExitCode::from(error.status())
                }
            };
        }
        Command::Pair => pair(),
        Command::Run { computer_use } => run(computer_use),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            let _ = writeln!(std::io::stderr(), "croffle-node: {message}");
            ExitCode::FAILURE
        }
    }
}

/// A path from the environment, or `None` when unset or empty.
fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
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

fn pair() -> Result<(), String> {
    let state_path = StatePath::from_env()?;
    state_path.prepare(true)?;
    let path = state_path.file();
    // Check the destination before spending the single-use link.
    State::check_new(path).map_err(at(path))?;
    if let Some(root) = env_path(ROOT_ENV) {
        client::check_root(&root, path)?;
    }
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
    writeln!(
        std::io::stdout(),
        "paired node {} with {}; approve it in the app before it can act\nstate saved in {}",
        state.id(),
        state.engine().origin(),
        path.display(),
    )
    .map_err(|_| "could not write to stdout".to_owned())
}

fn run(computer_use: bool) -> Result<(), String> {
    if computer_use && !cfg!(target_os = "macos") {
        return Err(NOT_MACOS.to_owned());
    }
    let state_path = StatePath::from_env()?;
    state_path.prepare(false)?;
    let path = state_path.file();
    let root = env_path(ROOT_ENV).ok_or(
        "CROFFLE_NODE_ROOT is not set: set it to the absolute path of an existing directory \
         the node may work in (its shell and file tools act there), for example a new empty \
         folder",
    )?;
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
    let config = Config::new(path, &root, scopes, computer).map_err(at(path))?;
    eprintln!("croffle-node: {}", config.computer());
    if let Some(summary) = mcp::browser_summary(scopes) {
        eprintln!("croffle-node: {summary}");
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
                eprintln!("croffle-node: {NEEDS_PERMISSIONS}");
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
        eprintln!("croffle-node: stopped");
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
    fn accepts_exactly_one_known_command() {
        assert_eq!(parse(args(&["--version"])), Command::Version);
        assert_eq!(parse(args(&["pair"])), Command::Pair);
        assert_eq!(parse(args(&["managed"])), Command::Managed);
        assert_eq!(
            parse(args(&["run"])),
            Command::Run {
                computer_use: false
            }
        );
        assert_eq!(
            parse(args(&["run", "--computer-use"])),
            Command::Run { computer_use: true }
        );
    }

    #[test]
    fn rejects_everything_else() {
        for case in [
            &[][..],
            &["-V"],
            &["--help"],
            &["version"],
            &["--version=1"],
            &["--version", "--version"],
            &["--version", "extra"],
            &["connect", "--version"],
            &["pair", "https://engine.example.com/#pair=x"],
            &["run", "--now"],
            &["run", "--computer-use", "--computer-use"],
            &["run", "--computer-use=1"],
            &["run", "--Computer-Use"],
            &["--computer-use", "run"],
            &["--computer-use"],
            &["pair", "--computer-use"],
            &["managed", "run"],
            &["--managed"],
            &["Run"],
        ] {
            assert_eq!(parse(args(case)), Command::Usage, "{case:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_non_utf8_argument() {
        use std::os::unix::ffi::OsStringExt;
        let invalid = OsString::from_vec(vec![b'-', b'-', 0xff]);
        assert_eq!(parse([invalid]), Command::Usage);
    }
}
