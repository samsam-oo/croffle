//! `croffle-engine` binary; see [`croffle_engine::cli`].

use std::process::ExitCode;

fn main() -> ExitCode {
    croffle_engine::cli::main()
}
