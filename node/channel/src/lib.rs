//! Client for the engine's per-turn channel socket. Only the engine can
//! authorize a command, choose its room, and request approval.

use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;

#[cfg(unix)]
mod unix;

pub const SOCKET: &str = "CROFFLE_HELPER_SOCKET";
pub const TOKEN: &str = "CROFFLE_HELPER_TOKEN";
pub const BOT: &str = "CROFFLE_HELPER_BOT";
pub const SESSION: &str = "CROFFLE_HELPER_SESSION";

/// Maximum bytes on the wire, including the terminating newline.
pub const MAX_REQUEST: usize = 32 * 1024;
pub const MAX_ANSWER: usize = 1024 * 1024;

pub const USAGE: &str = concat!(
    "usage: croffle channel say <platform> <text> | ",
    "croffle channel react <platform> <message-id> <emoji> | ",
    "croffle channel recent <platform>"
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Usage,
    Outside,
    Ended,
    Refused(&'static str),
}

impl Failure {
    fn report(self) -> ExitCode {
        let mut err = io::stderr().lock();
        let _ = match self {
            Self::Usage => writeln!(err, "{USAGE}"),
            Self::Outside => writeln!(err, "croffle: not inside a croffle AI turn"),
            Self::Ended => writeln!(
                err,
                "croffle: the AI turn has ended or the engine is unreachable"
            ),
            Self::Refused("runaway") => writeln!(
                err,
                "croffle: refused: runaway: too many tool calls, so this one did not run. \
                 Stop every loop or script that calls this tool, do not try again, and finish \
                 your reply now with what you have. The reply is ended if the calls go on."
            ),
            Self::Refused(code) => writeln!(err, "croffle: refused: {code}"),
        };
        if self == Self::Usage {
            ExitCode::from(2)
        } else {
            ExitCode::FAILURE
        }
    }
}

fn output(text: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(text.as_bytes())?;
    if !text.ends_with('\n') {
        out.write_all(b"\n")?;
    }
    out.flush()
}

/// Run `croffle channel` with the arguments following `channel`.
pub fn run(args: impl Iterator<Item = OsString>) -> ExitCode {
    let mut argv = Vec::with_capacity(5);
    argv.push(String::from("channel"));
    for arg in args {
        if argv.len() == 5 {
            return Failure::Usage.report();
        }
        let Ok(arg) = arg.into_string() else {
            return Failure::Usage.report();
        };
        argv.push(arg);
    }
    let written = match argv.as_slice() {
        [_, flag] if matches!(flag.as_str(), "-h" | "--help") => output(USAGE),
        _ => match call(&argv, |name| std::env::var_os(name)) {
            Ok(text) => output(&text),
            Err(err) => return err.report(),
        },
    };
    if written.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Send one command, including the `channel` argument, to this AI turn.
/// Reject malformed input before looking up the turn's credential.
pub fn call(args: &[String], env: impl Fn(&str) -> Option<OsString>) -> Result<String, Failure> {
    if !valid(args) {
        return Err(Failure::Usage);
    }
    #[cfg(unix)]
    {
        unix::exchange(args, env)
    }
    #[cfg(not(unix))]
    {
        let _ = env;
        Err(Failure::Outside)
    }
}

fn valid(args: &[String]) -> bool {
    let [group, verb, platform, fields @ ..] = args else {
        return false;
    };
    if group != "channel" || !matches!(platform.as_str(), "slack" | "discord" | "telegram") {
        return false;
    }
    match (verb.as_str(), fields) {
        ("recent", []) => true,
        ("say", [body]) => {
            let text = body.trim();
            !text.is_empty() && text.chars().nth(2000).is_none()
        }
        ("react", [id, emoji]) => {
            (1..=128).contains(&id.len())
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
                && (1..=64).contains(&emoji.len())
                && !emoji.contains(|c: char| c.is_whitespace() || c.is_control())
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outside(args: &[&str]) -> Failure {
        let args: Vec<_> = args.iter().map(|s| s.to_string()).collect();
        call(&args, |_| None).expect_err("no AI turn")
    }

    #[test]
    fn text_limits_count_characters_but_reactions_count_bytes() {
        let say = |text: &str| outside(&["channel", "say", "telegram", text]);
        assert_eq!(say(&"한".repeat(2000)), Failure::Outside);
        assert_eq!(say(&"한".repeat(2001)), Failure::Usage);
        assert_eq!(say(" \n\t"), Failure::Usage);
        let react = |id: &str, emoji: &str| outside(&["channel", "react", "slack", id, emoji]);
        assert_eq!(react("1.2", &"é".repeat(32)), Failure::Outside);
        assert_eq!(react("1.2", &"é".repeat(33)), Failure::Usage);
        assert_eq!(react("1/2", "ok"), Failure::Usage);
        assert_eq!(react("1", "ok\u{7}"), Failure::Usage);
    }
}
