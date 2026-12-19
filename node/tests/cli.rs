//! Runs the real `croffle-node` binary and checks its observable behavior.

use std::process::{Command, Output};

const EXIT_USAGE: i32 = 64;

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croffle-node"))
        .args(args)
        .env_clear()
        .output()
        .expect("failed to spawn croffle-node")
}

#[test]
fn version_prints_name_and_version_and_succeeds() {
    let output = run(&["--version"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(output.stdout).expect("stdout is UTF-8"),
        concat!("croffle-node ", env!("CARGO_PKG_VERSION"), "\n"),
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn other_invocations_fail_with_usage_and_no_stdout() {
    for args in [&[][..], &["--help"], &["serve"], &["--version", "extra"]] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(EXIT_USAGE), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(
            String::from_utf8(output.stderr).expect("stderr is UTF-8"),
            "usage: croffle-node --version\n",
            "{args:?}",
        );
    }
}
