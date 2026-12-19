//! croffle node.
//!
//! The node has no capabilities yet: it does not connect anywhere, open any
//! port, or touch the screen, shell, or files. The only accepted invocation is
//! `croffle-node --version`; every other invocation is rejected.

use std::ffi::OsString;
use std::io::Write;
use std::process::ExitCode;

const VERSION_LINE: &str = concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION"));
const USAGE: &str = concat!("usage: ", env!("CARGO_PKG_NAME"), " --version");

/// Exit status for invalid command-line usage (BSD `EX_USAGE`).
const EXIT_USAGE: u8 = 64;

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Version,
    Usage,
}

/// Parses the arguments after the program name. Arguments are compared as raw
/// OS strings, so input that is not valid UTF-8 is rejected instead of panicking.
fn parse<I>(args: I) -> Command
where
    I: IntoIterator<Item = OsString>,
{
    let mut args = args.into_iter();
    match (args.next(), args.next()) {
        (Some(first), None) if first == "--version" => Command::Version,
        _ => Command::Usage,
    }
}

fn main() -> ExitCode {
    match parse(std::env::args_os().skip(1)) {
        Command::Version => match writeln!(std::io::stdout(), "{VERSION_LINE}") {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        },
        Command::Usage => {
            // Nothing useful can be done if stderr itself is unwritable.
            let _ = writeln!(std::io::stderr(), "{USAGE}");
            ExitCode::from(EXIT_USAGE)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, parse};
    use std::ffi::OsString;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn accepts_only_a_single_version_flag() {
        assert_eq!(parse(args(&["--version"])), Command::Version);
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
