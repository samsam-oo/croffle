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
//!   capabilities in `CROFFLE_NODE_SCOPES` (default `shell,files`) that the
//!   engine granted, inside `CROFFLE_NODE_ROOT`. The root has no default on
//!   purpose: the operator picks what the node's tools may touch. `SIGINT`
//!   or `SIGTERM` closes the link and exits with status 0.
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
use croffle_node::paths::StatePath;
use tokio::sync::watch;

const VERSION_LINE: &str = concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION"));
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

fn run() -> Result<(), String> {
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
    let config = Config::new(path, &root, scopes).map_err(at(path))?;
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
        Ok::<(), String>(())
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
