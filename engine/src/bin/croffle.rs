//! `croffle-channel`, exposed as `croffle` during an AI turn.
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

use std::ffi::OsStr;
use std::io::Write as _;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new("channel")) {
        let _ = writeln!(std::io::stderr(), "{}", croffle_channel::USAGE);
        return ExitCode::from(2);
    }
    croffle_channel::run(args)
}
