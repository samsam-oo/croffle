//! The engine's default browser service, built only with the feature
//! `browser-service` and only for Unix.
//!
//! - `croffle-browser` serves the bots' browsers on the Unix socket
//!   [`SOCKET`], whose directory must exist (see
//!   [`croffle_node::browser_service`]). `CROFFLE_AGENT_BROWSER` and
//!   `CROFFLE_BROWSER_PROFILES` name the agent-browser executable and the
//!   profile directory. `SIGINT` or `SIGTERM` removes the socket, closes the
//!   browsers so that they save their profiles, and exits with status 0.
//! - `croffle-browser --version` prints the name and version.
//!
//! Any other invocation prints the usage and exits with status 64; failures
//! print one line on stderr and exit with status 1.

#[cfg(not(unix))]
compile_error!("croffle-browser serves a Unix socket and builds only for Unix");

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use croffle_node::browser_service::{self, Endpoint, SOCKET};
use croffle_node::{mcp, shutdown};

const VERSION_LINE: &str = concat!(env!("CARGO_BIN_NAME"), " ", env!("CARGO_PKG_VERSION"));
const USAGE: &str = concat!("usage: ", env!("CARGO_BIN_NAME"), " [--version]");

/// Exit status for invalid command-line usage (BSD `EX_USAGE`).
const EXIT_USAGE: u8 = 64;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    match (args.next(), args.next()) {
        (None, _) => {}
        (Some(flag), None) if flag == "--version" => {
            return match writeln!(std::io::stdout(), "{VERSION_LINE}") {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::FAILURE,
            };
        }
        _ => {
            // Nothing useful can be done if stderr itself is unwritable.
            let _ = writeln!(std::io::stderr(), "{USAGE}");
            return ExitCode::from(EXIT_USAGE);
        }
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            let _ = writeln!(std::io::stderr(), "croffle-browser: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), &'static str> {
    if !mcp::browser_configured() {
        return Err(
            "set CROFFLE_AGENT_BROWSER and CROFFLE_BROWSER_PROFILES to the absolute paths of the \
             agent-browser executable and the profile directory",
        );
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|_| "could not start the async runtime")?;
    runtime.block_on(async {
        let stop = shutdown::signal()?;
        let endpoint = Endpoint::bind(Path::new(SOCKET))?;
        eprintln!("croffle-browser: ready");
        browser_service::serve(endpoint, stop).await;
        eprintln!("croffle-browser: stopped");
        Ok(())
    })
}
