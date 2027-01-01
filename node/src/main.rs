//! `croffle` binary; see [`croffle_node::cli`].

use std::process::ExitCode;

fn main() -> ExitCode {
    croffle_node::cli::main()
}
