//! What the event log says of a `/run` the turn sent without an approval.
//!
//! A command line and its output may hold private text, and every active
//! device reads the event log. So the `ai_tool` event is one of the fixed
//! `/shell <op>` labels of [`label`], and the `result` event one of
//! [`COMMAND_SUCCEEDED`], [`COMMAND_FAILED`], or [`COMMAND_FINISHED`]. The
//! node still runs the exact command, and its output reaches the CLI alone.
//! `/shell` is only a label: no parser accepts it as an action.

/// Text of the `result` event of a command that exited with status 0.
pub const COMMAND_SUCCEEDED: &str = "Command succeeded";
/// Text of the `result` event of a command that exited with another status,
/// was terminated, or that the node's tool refused or failed.
pub const COMMAND_FAILED: &str = "Command failed";
/// Text of the `result` event of a command whose output ends with no status
/// the engine knows.
pub const COMMAND_FINISHED: &str = "Command finished";

const TESTS: &str = "/shell tests";
const BUILD: &str = "/shell build";
const LINT: &str = "/shell lint";
const STATUS: &str = "/shell status";
const DIFF: &str = "/shell diff";
const SEARCH: &str = "/shell search";
const LIST: &str = "/shell list";
const OTHER: &str = "/shell command";

/// Characters that can join, redirect, expand, or escape in `sh` or
/// `cmd.exe`. They count inside quotes too: nothing here reads quoting.
const SYNTAX: [char; 13] = [
    ';', '|', '&', '<', '>', '`', '$', '(', ')', '\\', '%', '^', '#',
];

/// The fixed label of `command`: a known one only for a single simple
/// command whose first words are listed here, [`OTHER`] for anything else.
pub(super) fn label(command: &str) -> &'static str {
    if command.contains(|c: char| c.is_control() || SYNTAX.contains(&c)) {
        return OTHER;
    }
    let mut words = command.split_ascii_whitespace();
    let head = [(); 3].map(|()| words.next().unwrap_or_default());
    let known = match head {
        ["cargo" | "go" | "npm" | "pnpm" | "yarn" | "bun", "test", _]
        | ["npm" | "pnpm" | "yarn" | "bun", "run", "test"]
        | ["cargo", "nextest", "run"]
        | ["python" | "python3", "-m", "pytest"]
        | ["pytest", ..]
        | ["vitest", "run", _]
        | ["make", "test", ""] => TESTS,
        ["cargo" | "go" | "pnpm" | "yarn", "build", _]
        | ["npm" | "pnpm" | "yarn" | "bun", "run", "build"]
        | ["make", "build", ""] => BUILD,
        ["cargo", "clippy", _]
        | ["go", "vet", _]
        | ["pnpm" | "yarn", "lint", _]
        | ["npm" | "pnpm" | "yarn" | "bun", "run", "lint"]
        | ["ruff", "check", _]
        | ["eslint", ..]
        | ["make", "lint", ""] => LINT,
        ["git", "status", _] | ["git", "--no-pager", "status"] => STATUS,
        ["git", "diff", _] | ["git", "--no-pager", "diff"] => DIFF,
        ["rg", "--files", _] | ["ls", ..] => LIST,
        ["rg" | "grep", ..] | ["git", "grep", _] => SEARCH,
        _ => return OTHER,
    };
    let differs = command
        .split_ascii_whitespace()
        .map(|word| word.trim_matches(['"', '\'']))
        .any(|word| differs(known, head[0], word));
    if differs { OTHER } else { known }
}

/// Whether `word` makes `program` do something else than `label` says:
/// print its help or version, only list or compile the tests, or change
/// the files it checks.
fn differs(label: &str, program: &str, word: &str) -> bool {
    match word {
        "--help" | "--version" => true,
        // Human-readable sizes and hidden file names there.
        "-h" => !matches!(program, "ls" | "grep"),
        "-V" => matches!(label, TESTS | BUILD | LINT),
        "--no-run" | "--list" | "--collect-only" | "--co" | "--fixtures" | "--markers" => {
            label == TESTS
        }
        _ => label == LINT && (word.starts_with("--fix") || word.starts_with("--write")),
    }
}

/// The fixed `result` text for `output`, the node's answer to a command.
/// The node ends every command that ran with a status line of its own, so
/// that last line decides: a command may itself print `error: ` first, or
/// a status earlier. Without one, `error: ` marks a failed node tool.
pub(super) fn outcome(output: &str) -> &'static str {
    let last = output.rsplit('\n').next().unwrap_or_default();
    let within = |start: &str| last.strip_prefix(start)?.strip_suffix(']');
    let failed = |code: &str| code.parse::<i64>().is_ok_and(|code| code != 0);
    match within("[exit status ") {
        Some("0") => COMMAND_SUCCEEDED,
        Some(code) if failed(code) => COMMAND_FAILED,
        _ if last == "[terminated]"
            || within("[terminated by signal ").is_some_and(failed)
            || output.starts_with("error: ") =>
        {
            COMMAND_FAILED
        }
        _ => COMMAND_FINISHED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_known_commands_get_their_label() {
        for (command, expected) in [
            ("cargo test", TESTS),
            ("cargo test -p croffle-engine shell -- --nocapture", TESTS),
            ("cargo nextest run", TESTS),
            ("go test ./...", TESTS),
            ("npm test", TESTS),
            ("pnpm  test", TESTS),
            ("yarn run test", TESTS),
            ("pytest", TESTS),
            ("pytest -k 'login and not slow'", TESTS),
            ("python3 -m pytest tests", TESTS),
            ("make test", TESTS),
            ("cargo build --release", BUILD),
            ("npm run build", BUILD),
            ("pnpm build", BUILD),
            ("cargo clippy --all-targets", LINT),
            ("npm run lint", LINT),
            ("eslint src", LINT),
            ("ruff check .", LINT),
            ("git status --short", STATUS),
            ("git --no-pager diff HEAD~1", DIFF),
            ("git diff", DIFF),
            ("rg \"fn main\" src", SEARCH),
            ("rg --fixed-strings TODO", SEARCH),
            ("grep -rh TODO src", SEARCH),
            ("grep -h TODO notes.txt", SEARCH),
            ("rg --files src", LIST),
            ("ls", LIST),
            ("ls -l -h *.rs", LIST),
        ] {
            assert_eq!(label(command), expected, "{command:?}");
        }
    }

    #[test]
    fn anything_else_gets_the_general_label() {
        for command in [
            // More than one command, or shell syntax.
            "cargo test && rm -rf build",
            "cargo test; true",
            "cargo test || true",
            "cargo test &",
            "cargo test\nrm -rf build",
            "cargo test\r\nls",
            "git diff | cat",
            "git diff > /tmp/patch",
            "ls $(cat ~/.token)",
            "ls `pwd`",
            "ls $HOME",
            "ls %USERPROFILE%",
            "rg 'a|b'",
            "cargo test # quick",
            // Prefixes, wrappers, and paths.
            "TOKEN=abc npm test",
            "sudo ls",
            "cd web",
            "sh -c 'cargo test'",
            "./ls",
            "git -C /srv/private status",
            // Near misses.
            "",
            "cargo",
            "cargo tests",
            "Cargo test",
            "npm run test:watch",
            "npm run",
            "npm build",
            "make test clean",
            "git stash",
            "lsof",
            "git\u{a0}status",
            "git status\u{200b}",
            // Known words that do something else.
            "cargo test --help",
            "cargo test \"--help\"",
            "cargo test --no-run",
            "cargo test -- --list",
            "pytest --collect-only",
            "pytest --version",
            "git diff -h",
            "rg --version",
            "cargo clippy --fix",
            "eslint --fix-type problem src",
            "ruff check --fix .",
        ] {
            assert_eq!(label(command), OTHER, "{command:?}");
        }
    }

    #[test]
    fn labels_are_no_actions() {
        for text in [TESTS, BUILD, LINT, STATUS, DIFF, SEARCH, LIST, OTHER] {
            assert_eq!(crate::risk::parse(text), Ok(None), "{text}");
        }
    }

    #[test]
    fn the_last_line_decides_the_outcome() {
        for (output, expected) in [
            ("[exit status 0]", COMMAND_SUCCEEDED),
            ("ok\n[output truncated]\n[exit status 0]", COMMAND_SUCCEEDED),
            // Printed by the command, which then succeeded.
            ("error: old log line\n[exit status 0]", COMMAND_SUCCEEDED),
            ("[exit status 1]\n[exit status 0]", COMMAND_SUCCEEDED),
            ("[exit status 1]", COMMAND_FAILED),
            ("[exit status 0]\n[exit status 101]", COMMAND_FAILED),
            ("[exit status -1073741510]", COMMAND_FAILED),
            ("[exit status 0]\n[terminated by signal 9]", COMMAND_FAILED),
            ("partial\n[terminated]", COMMAND_FAILED),
            ("error: command timed out after 10 s", COMMAND_FAILED),
            ("error: [exit status 0]", COMMAND_FAILED),
            ("", COMMAND_FINISHED),
            ("hi\n", COMMAND_FINISHED),
            ("done [exit status 0]", COMMAND_FINISHED),
            ("[exit status 0]\n", COMMAND_FINISHED),
            ("[exit status 0] ", COMMAND_FINISHED),
            ("[exit status 00]", COMMAND_FINISHED),
            ("[exit status ]", COMMAND_FINISHED),
            ("[exit status secret]", COMMAND_FINISHED),
        ] {
            assert_eq!(outcome(output), expected, "{output:?}");
        }
    }
}
