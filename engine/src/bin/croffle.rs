//! `croffle` binary: the channel helper a CLI runs during an AI turn.
//!
//! - `croffle channel say <platform> <text>`: post `text` (one argument) to
//!   the platform's linked room;
//! - `croffle channel react <platform> <message-id> <emoji>`: react to a
//!   message there;
//! - `croffle channel recent <platform>`: the latest messages received
//!   there, as untrusted data.
//!
//! It works only inside a protocol run of the engine, which passes the
//! connection in the environment; see `croffle_engine::ai::helper`. The
//! answer is printed on stdout.
//!
//! Exit codes: 0 success, 1 failure, 2 usage error.

use std::process::ExitCode;

fn main() -> ExitCode {
    croffle_engine::ai::helper::main_cli()
}
