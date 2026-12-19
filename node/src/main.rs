//! croffle node command line.
//!
//! - `croffle-node --version` prints the name and version.
//! - `croffle-node pair` reads one pairing link `<origin>/#pair=<token>`
//!   from stdin (never from arguments, which other users can see), redeems
//!   it for a node key, and writes the new state file named by
//!   `CROFFLE_NODE_STATE`. The engine keeps the node pending until it is
//!   approved in the app.
//! - `croffle-node run` keeps the outbound engine link up, serving the
//!   capabilities in `CROFFLE_NODE_SCOPES` (default `shell,files`) that the
//!   engine granted, inside `CROFFLE_NODE_ROOT`. `SIGINT` or `SIGTERM`
//!   closes the link and exits with status 0.
//!
//! Any other invocation prints the usage and exits with status 64; failures
//! print one line on stderr and exit with status 1. Arguments and
//! environment values are compared as raw OS strings, so input that is not
//! valid UTF-8 is rejected instead of panicking.

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use croffle_node::client::{self, Config, State};
use tokio::sync::watch;

const VERSION_LINE: &str = concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION"));
const USAGE: &str = concat!(
    "usage: ",
    env!("CARGO_PKG_NAME"),
    " [--version | pair | run]"
);

/// Exit status for invalid command-line usage (BSD `EX_USAGE`).
const EXIT_USAGE: u8 = 64;

const STATE_ENV: &str = "CROFFLE_NODE_STATE";
const ROOT_ENV: &str = "CROFFLE_NODE_ROOT";
const SCOPES_ENV: &str = "CROFFLE_NODE_SCOPES";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Version,
    Pair,
    Run,
    Usage,
}

/// Parses the arguments after the program name.
fn parse<I>(args: I) -> Command
where
    I: IntoIterator<Item = OsString>,
{
    let mut args = args.into_iter();
    match (args.next(), args.next()) {
        (Some(first), None) if first == "--version" => Command::Version,
        (Some(first), None) if first == "pair" => Command::Pair,
        (Some(first), None) if first == "run" => Command::Run,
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
        Command::Pair => pair(),
        Command::Run => run(),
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

fn state_path() -> Result<PathBuf, &'static str> {
    env_path(STATE_ENV).ok_or("CROFFLE_NODE_STATE must name the node state file")
}

fn runtime() -> Result<tokio::runtime::Runtime, &'static str> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|_| "could not start the async runtime")
}

fn pair() -> Result<(), &'static str> {
    let path = state_path()?;
    // Check the destination before spending the single-use link.
    State::check_new(&path)?;
    if let Some(root) = env_path(ROOT_ENV) {
        client::check_root(&root, &path)?;
    }
    let link = client::read_link(std::io::stdin().lock())?;
    let state = runtime()?.block_on(client::pair(&link))?;
    state.save(&path)?;
    writeln!(
        std::io::stdout(),
        "paired node {} with {}; approve it in the app before it can act",
        state.id(),
        state.engine().origin(),
    )
    .map_err(|_| "could not write to stdout")
}

fn run() -> Result<(), &'static str> {
    let path = state_path()?;
    let root =
        env_path(ROOT_ENV).ok_or("CROFFLE_NODE_ROOT must name the node working directory")?;
    let scopes = match std::env::var_os(SCOPES_ENV) {
        None => client::parse_scopes(None)?,
        Some(value) => client::parse_scopes(Some(
            value.to_str().ok_or("CROFFLE_NODE_SCOPES must be UTF-8")?,
        ))?,
    };
    let config = Config::new(&path, &root, scopes)?;
    runtime()?.block_on(async {
        let (stop, stopped) = watch::channel(false);
        let signal = shutdown_signal()?;
        tokio::spawn(async move {
            signal.await;
            // `run` holds the receiver until it returns.
            let _ = stop.send(true);
        });
        client::run(config, stopped).await?;
        eprintln!("croffle-node: stopped");
        Ok::<(), &'static str>(())
    })
}

/// Resolves on `SIGINT` or (on Unix) `SIGTERM`. Handlers are installed
/// before the link starts, so an early signal is not lost.
#[cfg(unix)]
fn shutdown_signal() -> Result<impl Future<Output = ()>, &'static str> {
    use tokio::signal::unix::{SignalKind, signal};
    const SIGNALS: &str = "could not install signal handlers";
    let mut interrupt = signal(SignalKind::interrupt()).map_err(|_| SIGNALS)?;
    let mut terminate = signal(SignalKind::terminate()).map_err(|_| SIGNALS)?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
    })
}

#[cfg(not(unix))]
fn shutdown_signal() -> Result<impl Future<Output = ()>, &'static str> {
    use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close};
    const SIGNALS: &str = "could not install signal handlers";
    let mut interrupt = ctrl_c().map_err(|_| SIGNALS)?;
    let mut brk = ctrl_break().map_err(|_| SIGNALS)?;
    let mut close = ctrl_close().map_err(|_| SIGNALS)?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = brk.recv() => {}
            _ = close.recv() => {}
        }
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
        assert_eq!(parse(args(&["run"])), Command::Run);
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
