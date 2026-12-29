//! What the event log says of a `/run` the turn sent without an approval.
//!
//! A command line and its output may hold private text, and every active
//! device reads the event log. So the `ai_tool` event is one of the fixed
//! `/shell <op>` names of [`kind`], followed by a JSON object of [`Detail`]
//! where the bot gave a purpose or a program is known, as in
//! `/shell command {"purpose":"Install the packages","programs":["pnpm install"]}`:
//! see [`label`]. Program names come from [`PROGRAMS`], never from the
//! command. The `result` event is one of [`COMMAND_SUCCEEDED`],
//! [`COMMAND_FAILED`], or [`COMMAND_FINISHED`]. The node still runs the exact
//! command, and its output reaches the CLI alone. `/shell` is only a label:
//! no parser accepts it as an action.

use std::borrow::Cow;

use serde::Serialize;

use crate::ai::catalog::invisible;
use crate::risk;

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

/// Most bytes of a purpose in a label.
const MAX_PURPOSE: usize = 240;
/// Most programs a label names.
const MAX_PROGRAMS: usize = 4;

/// Characters that can join, redirect, expand, or escape in `sh` or
/// `cmd.exe`. They count inside quotes too: nothing here reads quoting.
const SYNTAX: [char; 13] = [
    ';', '|', '&', '<', '>', '`', '$', '(', ')', '\\', '%', '^', '#',
];

/// How the options of `git diff`, `git grep`, and `rg` start that write a
/// file or run a program: `--output`, `--ext-diff`, `--textconv`, and
/// `--open-files-in-pager` as short as git takes them, `--pre`, and
/// `--hostname-bin`.
const WRITING: [&str; 7] = ["--ou", "--op", "-O", "--ext", "--textc", "--pre", "--host"];

/// Builds [`PROGRAMS`]: each program with its subcommands, spelled out as
/// `<program> <subcommand>`.
macro_rules! programs {
    ($($name:literal $(: $($sub:literal)+)?;)+) => {
        &[$(($name, &[$($(concat!($name, " ", $sub)),+)?])),+]
    };
}

/// Everything a label may name: well-known programs, in lower case, and
/// their well-known subcommands.
const PROGRAMS: &[(&str, &[&str])] = programs! {
    // Version control and code hosting.
    "git": "add" "am" "apply" "bisect" "blame" "branch" "checkout" "cherry-pick" "clean" "clone"
        "commit" "config" "describe" "diff" "fetch" "grep" "init" "log" "ls-files" "merge" "mv"
        "pull" "push" "rebase" "reflog" "remote" "reset" "restore" "rev-parse" "revert" "rm"
        "show" "stash" "status" "submodule" "switch" "tag" "worktree";
    "gh": "api" "auth" "browse" "gist" "issue" "issue close" "issue comment" "issue create"
        "issue edit" "issue list" "issue view" "pr" "pr checkout" "pr checks" "pr close"
        "pr comment" "pr create" "pr diff" "pr edit" "pr list" "pr merge" "pr review" "pr status"
        "pr view" "release" "release create" "release list" "release view" "repo" "repo clone"
        "repo create" "repo view" "run" "run list" "run rerun" "run view" "run watch" "search"
        "workflow" "workflow list" "workflow run";
    "svn";
    // Languages, packages, and builds.
    "cargo": "add" "bench" "build" "check" "clean" "clippy" "doc" "fetch" "fix" "fmt" "init"
        "install" "metadata" "new" "nextest" "nextest run" "publish" "remove" "run" "search"
        "test" "tree" "uninstall" "update";
    "rustc"; "rustup": "component" "default" "show" "target" "toolchain" "update"; "rustfmt";
    "npm": "audit" "ci" "exec" "i" "init" "install" "link" "list" "ls" "outdated" "pack"
        "publish" "run" "run build" "run check" "run clean" "run deploy" "run dev" "run e2e"
        "run format" "run generate" "run lint" "run preview" "run serve" "run start" "run test"
        "run typecheck" "run type-check" "run watch" "start" "test" "uninstall" "update" "view";
    "pnpm": "add" "audit" "build" "check" "dev" "dlx" "exec" "format" "i" "init" "install"
        "lint" "list" "outdated" "preview" "publish" "remove" "run" "run build" "run check"
        "run clean" "run deploy" "run dev" "run e2e" "run format" "run generate" "run lint"
        "run preview" "run serve" "run start" "run test" "run typecheck" "run type-check"
        "run watch" "start" "store" "test" "typecheck" "update" "why";
    "yarn": "add" "audit" "build" "check" "dev" "dlx" "exec" "format" "init" "install" "lint"
        "list" "outdated" "preview" "publish" "remove" "run" "run build" "run check" "run clean"
        "run deploy" "run dev" "run e2e" "run format" "run generate" "run lint" "run preview"
        "run serve" "run start" "run test" "run typecheck" "run type-check" "run watch" "start"
        "test" "typecheck" "upgrade" "why";
    "bun": "add" "build" "i" "init" "install" "link" "outdated" "pm" "publish" "remove" "run"
        "run build" "run check" "run clean" "run deploy" "run dev" "run e2e" "run format"
        "run generate" "run lint" "run preview" "run serve" "run start" "run test"
        "run typecheck" "run type-check" "run watch" "test" "update";
    "npx"; "pnpx"; "bunx"; "node"; "nodejs"; "deno": "check" "fmt" "install" "lint" "run" "task"
        "test"; "corepack"; "nvm"; "fnm"; "tsc"; "tsx"; "vite": "build" "dev" "preview";
    "vitest": "run"; "jest"; "playwright": "install" "test"; "eslint"; "prettier"; "biome";
    "next": "build" "dev" "start"; "turbo": "run"; "webpack"; "esbuild";
    "python"; "python3"; "pip": "check" "download" "freeze" "install" "list" "show" "uninstall";
    "pip3": "check" "download" "freeze" "install" "list" "show" "uninstall"; "pipx"; "pytest";
    "uv": "add" "build" "init" "lock" "pip" "pip install" "pip list" "python" "remove" "run"
        "sync" "tool" "tool install" "tool run" "venv";
    "uvx"; "poetry": "add" "build" "install" "lock" "remove" "run" "show" "update"; "conda";
    "ruff": "check" "format"; "black"; "mypy"; "pyright";
    "go": "build" "clean" "env" "fmt" "generate" "get" "install" "list" "mod" "mod download"
        "mod init" "mod tidy" "mod vendor" "run" "test" "tool" "vet" "version";
    "gofmt"; "java"; "javac"; "mvn"; "gradle"; "gradlew"; "kotlinc"; "ruby"; "gem"; "bundle";
    "rake"; "rails"; "php"; "composer"; "perl"; "lua"; "swift": "build" "package" "run" "test";
    "swiftc"; "xcodebuild"; "xcrun"; "dotnet": "add" "build" "clean" "publish" "restore" "run"
        "test"; "flutter"; "dart"; "zig"; "gcc"; "g++"; "clang"; "clang++"; "cmake"; "ninja";
    "make": "all" "build" "check" "clean" "install" "lint" "run" "test"; "just"; "task"; "bazel";
    "buf"; "protoc"; "shellcheck"; "shfmt"; "pre-commit";
    // Containers, clouds, and services.
    "docker": "build" "compose" "compose build" "compose config" "compose down" "compose exec"
        "compose images" "compose logs" "compose ps" "compose pull" "compose restart"
        "compose rm" "compose run" "compose start" "compose stop" "compose up" "container" "cp"
        "exec" "image" "images" "info" "inspect" "kill" "login" "logs" "network" "ps" "pull"
        "push" "restart" "rm" "rmi" "run" "start" "stats" "stop" "system" "tag" "top" "version"
        "volume";
    "docker-compose": "build" "config" "down" "exec" "logs" "ps" "pull" "restart" "run" "start"
        "stop" "up";
    "podman": "build" "exec" "images" "logs" "ps" "pull" "rm" "run" "start" "stop";
    "kubectl": "apply" "config" "cp" "create" "delete" "describe" "diff" "edit" "exec" "explain"
        "get" "label" "logs" "patch" "port-forward" "rollout" "rollout restart" "rollout status"
        "rollout undo" "run" "scale" "set" "top" "version" "wait";
    "helm": "install" "list" "repo" "status" "template" "uninstall" "upgrade"; "kustomize"; "k9s";
    "terraform": "apply" "destroy" "fmt" "init" "plan" "validate"; "ansible"; "aws"; "gcloud";
    "az"; "vercel"; "netlify"; "wrangler"; "flyctl"; "heroku"; "systemctl": "cat"
        "daemon-reload" "disable" "enable" "is-active" "is-enabled" "list-timers" "list-units"
        "reload" "restart" "show" "start" "status" "stop";
    "journalctl"; "service"; "launchctl"; "crontab"; "nginx"; "caddy"; "psql"; "pg_dump";
    "pg_isready"; "mysql"; "sqlite3"; "redis-cli"; "mongosh"; "tmux"; "screen"; "pm2";
    // System packages.
    "brew": "cleanup" "doctor" "info" "install" "list" "outdated" "reinstall" "search" "services"
        "services list" "services restart" "services start" "services stop" "tap" "uninstall"
        "update" "upgrade";
    "apt": "autoremove" "install" "list" "purge" "remove" "search" "show" "update" "upgrade";
    "apt-get": "autoremove" "clean" "install" "purge" "remove" "update" "upgrade"; "apt-cache";
    "dpkg"; "dnf": "check-update" "info" "install" "list" "remove" "search" "update" "upgrade";
    "yum": "info" "install" "list" "remove" "search" "update"; "rpm"; "pacman"; "apk"; "snap";
    "flatpak"; "mas"; "port"; "nix"; "winget": "install" "list" "search" "uninstall" "upgrade";
    "choco": "install" "list" "search" "uninstall" "upgrade"; "scoop";
    // Network.
    "curl"; "wget"; "ssh"; "ssh-keygen"; "ssh-add"; "scp"; "sftp"; "rsync"; "rclone"; "ping";
    "dig"; "nslookup"; "host"; "whois"; "traceroute"; "nc"; "netstat"; "ss"; "ip"; "ifconfig";
    "networksetup"; "tailscale"; "cloudflared"; "ngrok"; "openssl"; "gpg";
    // Files and text.
    "rg"; "grep"; "egrep"; "fgrep"; "ag"; "find"; "fd"; "locate"; "mdfind"; "ls"; "eza"; "tree";
    "cat"; "bat"; "tac"; "less"; "more"; "head"; "tail"; "sed"; "awk"; "gawk"; "jq"; "yq"; "sort";
    "uniq"; "wc"; "cut"; "tr"; "paste"; "column"; "nl"; "tee"; "diff"; "cmp"; "comm"; "patch";
    "xxd"; "hexdump"; "strings"; "base64"; "md5"; "md5sum"; "shasum"; "sha256sum"; "cp"; "mv";
    "rm"; "rmdir"; "mkdir"; "mktemp"; "touch"; "chmod"; "chown"; "ln"; "readlink"; "realpath";
    "basename"; "dirname"; "stat"; "file"; "dd"; "truncate"; "split"; "tar"; "zip"; "unzip";
    "gzip"; "gunzip"; "xz"; "zstd"; "7z"; "ditto"; "xattr"; "trash"; "ffmpeg"; "ffprobe";
    "magick"; "convert"; "sips"; "pandoc"; "pdftotext"; "exiftool"; "yt-dlp"; "vim"; "nano";
    "code";
    // Processes and the system.
    "ps"; "kill"; "pkill"; "killall"; "pgrep"; "top"; "htop"; "lsof"; "fuser"; "df"; "du"; "free";
    "vmstat"; "iostat"; "uptime"; "uname"; "hostname"; "hostnamectl"; "sw_vers";
    "system_profiler"; "sysctl"; "lscpu"; "lsblk"; "lsusb"; "nproc"; "nvidia-smi"; "dmesg";
    "mount"; "umount"; "diskutil"; "hdiutil"; "whoami"; "id"; "who"; "groups"; "pwd"; "date";
    "cal"; "echo"; "printf"; "which"; "whereis"; "type"; "command"; "man"; "sleep"; "seq"; "yes";
    "watch"; "env"; "printenv"; "sudo"; "su"; "time"; "timeout"; "xargs"; "sh"; "bash"; "zsh";
    "fish"; "eval"; "source"; "bc"; "expr"; "open"; "xdg-open"; "osascript"; "defaults"; "plutil";
    "pbcopy"; "pbpaste"; "say"; "screencapture"; "caffeinate"; "pmset"; "security"; "codesign";
    "softwareupdate"; "shutdown"; "reboot"; "claude"; "codex";
    // Windows.
    "dir"; "copy"; "xcopy"; "robocopy"; "move"; "del"; "erase"; "ren"; "md"; "rd"; "where";
    "findstr"; "tasklist"; "taskkill"; "ipconfig"; "systeminfo"; "ver"; "reg"; "sc"; "net";
    "netsh"; "schtasks"; "start"; "cmd"; "powershell"; "pwsh"; "wsl"; "wmic";
    "add-content"; "clear-content"; "compress-archive"; "convertfrom-json"; "convertto-json";
    "copy-item"; "expand-archive"; "foreach-object"; "format-list"; "format-table";
    "get-childitem"; "get-ciminstance"; "get-command"; "get-computerinfo"; "get-content";
    "get-date"; "get-item"; "get-itemproperty"; "get-location"; "get-netipaddress"; "get-process";
    "get-service"; "invoke-restmethod"; "invoke-webrequest"; "measure-object"; "move-item";
    "new-item"; "out-file"; "remove-item"; "rename-item"; "restart-service"; "select-object";
    "select-string"; "set-content"; "sort-object"; "start-process"; "start-service";
    "start-sleep"; "stop-process"; "stop-service"; "test-netconnection"; "test-path";
    "where-object"; "write-host"; "write-output";
};

/// Commands that only set up others: named when nothing else is.
const SETUP: [&str; 11] = [
    "cd",
    "chdir",
    "pushd",
    "popd",
    "set-location",
    "export",
    "set",
    "unset",
    "true",
    "false",
    "exit",
];

/// What a label tells beside its operation. Every paired device reads it,
/// so only what is known to be safe is given.
#[derive(Serialize)]
struct Detail<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    purpose: Option<Cow<'a, str>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    programs: Vec<&'static str>,
    /// Whether the command has parts that `programs` does not name.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    more: bool,
}

/// Splits the purpose line off `command`, trimmed as [`risk::parse`] gives
/// it: the text after a leading `# `, and the command on the lines below.
/// `None` without such a line or without anything below it.
pub(super) fn split(command: &str) -> Option<(&str, &str)> {
    let (purpose, command) = command.strip_prefix("# ")?.split_once('\n')?;
    let command = command.trim();
    (!command.is_empty()).then_some((purpose, command))
}

/// The label of `command`, without its purpose line, whose text is
/// `purpose`: the operation, and the details that are known and safe.
pub(super) fn label(command: &str, purpose: Option<&str>) -> Cow<'static, str> {
    let base = kind(command);
    let (programs, more) = programs(command);
    let detail = Detail {
        purpose: purpose.and_then(safe_purpose),
        programs,
        more,
    };
    if detail.purpose.is_none() && detail.programs.is_empty() {
        return base.into();
    }
    serde_json::to_string(&detail)
        .map_or_else(|_| base.into(), |detail| format!("{base} {detail}").into())
}

/// `text` when it may be shown to every device as a purpose, cut to
/// [`MAX_PURPOSE`] with an ellipsis. `None` for one that is empty or holds
/// hidden characters or what looks like a URL, an email address, or a key.
fn safe_purpose(text: &str) -> Option<Cow<'_, str>> {
    let text = text.trim();
    let address = |word: &str| {
        word.match_indices('@')
            .any(|(at, _)| at > 0 && at + 1 < word.len())
    };
    if text.is_empty()
        || text.chars().any(|c| invisible(c) || format(c))
        || text.contains("://")
        || text.split_whitespace().any(address)
        || risk::key_shaped(text)
    {
        return None;
    }
    if text.len() <= MAX_PURPOSE {
        return Some(text.into());
    }
    let end = text.floor_char_boundary(MAX_PURPOSE - '…'.len_utf8());
    Some(format!("{}…", text[..end].trim_end()).into())
}

/// The Unicode format characters that [`invisible`] leaves out.
fn format(c: char) -> bool {
    matches!(
        c,
        '\u{600}'..='\u{605}'
            | '\u{6DD}'
            | '\u{70F}'
            | '\u{890}'..='\u{891}'
            | '\u{8E2}'
            | '\u{110BD}'
            | '\u{110CD}'
            | '\u{13430}'..='\u{1343F}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
    )
}

/// What one simple command of a command line is.
enum Part {
    Program(&'static str),
    /// One of [`SETUP`].
    Setup(&'static str),
    /// Shell syntax that runs nothing itself.
    Syntax,
    Unknown,
    /// Syntax that [`risk::commands`] does not split as the shell does.
    Unreadable,
}

/// The first [`MAX_PROGRAMS`] known programs of `command` in order, and
/// whether it runs others too. None at all when it cannot be read for
/// certain or no program is known.
fn programs(command: &str) -> (Vec<&'static str>, bool) {
    let mut programs = Vec::new();
    let mut setup = Vec::new();
    let mut more = false;
    for words in risk::commands(command).into_iter().flatten() {
        let (names, name) = match part(&words) {
            Part::Program(name) => (&mut programs, name),
            Part::Setup(name) => (&mut setup, name),
            Part::Syntax => continue,
            Part::Unknown => {
                more = true;
                continue;
            }
            Part::Unreadable => return (Vec::new(), false),
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let mut names = if programs.is_empty() { setup } else { programs };
    more |= names.len() > MAX_PROGRAMS;
    names.truncate(MAX_PROGRAMS);
    let more = more && !names.is_empty();
    (names, more)
}

/// Reads one simple command: past assignments, keywords, and wrappers to
/// the program it runs.
fn part(mut words: &[String]) -> Part {
    loop {
        let Some((first, rest)) = words.split_first() else {
            return Part::Syntax;
        };
        let last = rest.last().map(String::as_str);
        match first.as_str() {
            word if risk::is_assignment(word) => {
                words = rest;
                continue;
            }
            "if" | "then" | "else" | "elif" | "while" | "until" | "do" | "!" | "{" => {
                words = rest;
                continue;
            }
            // Their patterns and lists were split like commands.
            "case" => return Part::Unreadable,
            "[[" if last != Some("]]") => return Part::Unreadable,
            "for" if last == Some("in") => return Part::Unreadable,
            "for" | "select" | "done" | "fi" | "}" | "[[" | "[" | "test" | ":" | "read"
            | "shift" | "break" | "continue" | "return" | "wait" => return Part::Syntax,
            _ => {}
        }
        let name = risk::command_name(first);
        if let Some(valued) = wrapper(&name)
            // `command -v` only looks a program up.
            && !(name == "command" && rest.first().is_some_and(|word| word.starts_with('-')))
        {
            let Some(mut inner) = unwrapped(rest, valued) else {
                return Part::Unknown;
            };
            if name == "timeout" {
                // The duration; Windows has another `timeout`, with options.
                match inner.split_first() {
                    Some((limit, rest)) if limit.starts_with(|c: char| c.is_ascii_digit()) => {
                        inner = rest;
                    }
                    _ => inner = &[],
                }
            }
            if inner.is_empty() {
                return program(&name, &[]).map_or(Part::Syntax, Part::Program);
            }
            words = inner;
            continue;
        }
        if let Some(setup) = SETUP.into_iter().find(|known| *known == name) {
            return Part::Setup(setup);
        }
        return program(&name, rest).map_or(Part::Unknown, Part::Program);
    }
}

/// The one-letter options of a program that runs the command in its
/// arguments, as far as they take a value; `None` for any other program.
fn wrapper(name: &str) -> Option<&'static str> {
    Some(match name {
        "sudo" => "aCcDghpRrTtUu",
        "env" => "Cu",
        "time" => "fo",
        "exec" => "a",
        "nice" => "n",
        "timeout" => "ks",
        "stdbuf" => "eio",
        "xargs" => "adEILnPs",
        "nohup" | "setsid" | "command" => "",
        _ => return None,
    })
}

/// `words` after the options of a wrapper, of which `valued` take a value.
/// `None` when a long option does not tell whether it takes one.
fn unwrapped<'a>(mut words: &'a [String], valued: &str) -> Option<&'a [String]> {
    while let Some((first, rest)) = words.split_first() {
        let Some(option) = first.strip_prefix('-') else {
            break;
        };
        if option == "-" {
            return Some(rest);
        }
        if option.starts_with('-') {
            if !option.contains('=') {
                return None;
            }
            words = rest;
            continue;
        }
        // The value is the next word unless it follows in the same one.
        let next = option
            .find(|c| valued.contains(c))
            .is_some_and(|at| at + 1 == option.len());
        words = if next { rest.get(1..)? } else { rest };
    }
    Some(words)
}

/// The entry of [`PROGRAMS`] for `name` run with `args`, with its
/// subcommand if that is listed too.
fn program(name: &str, args: &[String]) -> Option<&'static str> {
    let name = match name.strip_prefix("python3.") {
        Some(minor) if minor.bytes().all(|b| b.is_ascii_digit()) => "python3",
        _ => name,
    };
    let &(program, labels) = PROGRAMS.iter().find(|(known, _)| *known == name)?;
    if let ("python" | "python3", [module, tool, args @ ..]) = (program, args)
        && module == "-m"
        && matches!(tool.as_str(), "pip" | "pytest")
    {
        return self::program(tool, args);
    }
    if labels.is_empty() {
        return Some(program);
    }
    let words = subcommand(program, args);
    let find = |words: &[&str]| {
        labels.iter().find(|label| {
            label[program.len() + 1..]
                .split(' ')
                .eq(words.iter().copied())
        })
    };
    Some(
        find(&words)
            .or_else(|| find(&words[..1]))
            .copied()
            .unwrap_or(program),
    )
}

/// The first two words of `args` that are no options of `program`, empty
/// where there are none. An option that is not listed ends the search: the
/// word after it may be its value.
fn subcommand<'a>(program: &str, args: &'a [String]) -> [&'a str; 2] {
    let (valued, plain) = options(program);
    let mut words = [""; 2];
    let mut found = 0;
    let mut args = args.iter().map(String::as_str);
    while found < words.len()
        && let Some(arg) = args.next()
    {
        if valued.contains(&arg) {
            args.next();
        } else if plain.contains(&arg)
            || (arg.starts_with("--") && arg.contains('='))
            || (program == "cargo" && arg.starts_with('+'))
        {
        } else if arg.starts_with('-') {
            break;
        } else {
            words[found] = arg;
            found += 1;
        }
    }
    words
}

/// The usual options of `program` before its subcommand: those that take the
/// next word as their value, and those that stand alone.
fn options(program: &str) -> (&'static [&'static str], &'static [&'static str]) {
    match program {
        "git" => (
            &["-C", "-c", "--git-dir", "--work-tree", "--namespace"],
            &[
                "-p",
                "-P",
                "--paginate",
                "--no-pager",
                "--bare",
                "--no-optional-locks",
            ],
        ),
        "gh" => (&["-R", "--repo"], &[]),
        "cargo" => (
            &["-C", "-Z", "--color", "--config"],
            &[
                "-q",
                "-v",
                "--quiet",
                "--verbose",
                "--frozen",
                "--locked",
                "--offline",
            ],
        ),
        "npm" => (
            &["-w", "--workspace", "--prefix", "--loglevel"],
            &["-s", "--silent", "--workspaces", "--if-present"],
        ),
        "pnpm" => (
            &["-C", "-F", "--dir", "--filter", "--reporter", "--loglevel"],
            &[
                "-r",
                "-s",
                "-w",
                "--recursive",
                "--silent",
                "--workspace-root",
                "--if-present",
            ],
        ),
        "yarn" => (&["--cwd"], &["-s", "--silent"]),
        "bun" => (&["--cwd", "--filter"], &["--bun", "--silent"]),
        "uv" => (
            &["--directory", "--project"],
            &[
                "-q",
                "-v",
                "--quiet",
                "--verbose",
                "--offline",
                "--no-progress",
            ],
        ),
        "go" | "make" => (&["-C"], &[]),
        "docker" | "docker-compose" | "podman" => (
            &[
                "-c",
                "-f",
                "-H",
                "-l",
                "-p",
                "--config",
                "--context",
                "--env-file",
                "--file",
                "--host",
                "--log-level",
                "--profile",
                "--progress",
                "--project-directory",
                "--project-name",
            ],
            &["-D", "--debug"],
        ),
        "kubectl" | "helm" => (
            &[
                "-n",
                "--namespace",
                "--context",
                "--kube-context",
                "--kubeconfig",
                "--cluster",
            ],
            &[],
        ),
        "systemctl" => (
            &["-H", "-M", "-n", "-p", "-t"],
            &["-q", "--user", "--system", "--no-pager", "--quiet", "--now"],
        ),
        "apt" | "apt-get" | "dnf" | "yum" => (
            &["-o"],
            &["-q", "-qq", "-y", "--quiet", "--yes", "--assumeyes"],
        ),
        _ => (&[], &[]),
    }
}

/// The operation of `command`: a known one only for a single simple
/// command whose first words are listed here, [`OTHER`] for anything else.
fn kind(command: &str) -> &'static str {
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

/// Whether `command` only reads, so that it may run beside other reads: a
/// known look at files or a repository, without an option that writes a file
/// or runs another program. Whatever this cannot tell does not.
pub(super) fn reads(command: &str) -> bool {
    let command = split(command).map_or(command, |(_, command)| command);
    matches!(kind(command), STATUS | DIFF | SEARCH | LIST)
        && !command
            .split_ascii_whitespace()
            .map(|word| word.trim_start_matches(['"', '\'']))
            .any(|word| WRITING.iter().any(|option| word.starts_with(option)))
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

/// Whether `output`, the node's answer to a command, shows a failure that the
/// same text again would repeat: the command or the node's tool failed, and
/// nothing is left out. A command that met the time limit was only stopped,
/// and a cut output may differ in the rest.
pub(super) fn proves_failure(output: &str) -> bool {
    let (printed, last) = output.rsplit_once('\n').unwrap_or(("", output));
    let timed_out = printed.is_empty() && last.starts_with("error: command timed out");
    let cut = printed.rsplit('\n').next() == Some("[output truncated]");
    outcome(output) == COMMAND_FAILED && !timed_out && !cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_failure_proves_one() {
        for (output, proven) in [
            ("[exit status 1]", true),
            ("gone\n[exit status 127]", true),
            ("[terminated by signal 9]", true),
            ("error: command could not start", true),
            // Printed by the command itself, which ended on its own.
            ("error: command timed out\n[exit status 1]", true),
            ("[output truncated]\nmore\n[exit status 1]", true),
            ("[exit status 0]", false),
            ("gone", false),
            ("error: command timed out after 10 s", false),
            ("gone\n[output truncated]\n[exit status 1]", false),
            (r#"{"id":1,"state":"running"}"#, false),
        ] {
            assert_eq!(proves_failure(output), proven, "{output:?}");
        }
    }

    #[test]
    fn simple_known_commands_get_their_operation() {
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
            assert_eq!(kind(command), expected, "{command:?}");
        }
    }

    #[test]
    fn only_looks_without_a_writing_option_read() {
        for command in [
            "git status --short",
            "git --no-pager diff HEAD~1",
            "rg \"fn main\" src",
            "grep -h TODO notes.txt",
            "rg --files src",
            "ls -la",
            "# Look at the files\nls -la",
        ] {
            assert!(reads(command), "{command:?}");
        }
        for command in [
            "cargo test",
            "cargo build",
            "ruff check .",
            "git commit -m x",
            "ls; rm x",
            "ls > files",
            "# Look at the files\nrm -r files",
            "git diff --output=patch",
            "git diff \"--output\" patch",
            "git diff --ext-diff",
            "git grep -Oless TODO",
            "rg --pre ./convert TODO",
        ] {
            assert!(!reads(command), "{command:?}");
        }
    }

    #[test]
    fn anything_else_gets_the_general_operation() {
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
            assert_eq!(kind(command), OTHER, "{command:?}");
        }
    }

    /// The programs a label names, and whether it says that there are more.
    #[test]
    fn programs_are_named_in_order() {
        for (command, expected, more) in [
            // Compound commands and pipelines.
            ("cd web && pnpm install", &["pnpm install"][..], false),
            (
                "ls -la | grep x | sort -u; ls",
                &["ls", "grep", "sort"],
                false,
            ),
            (
                "git add . && git commit -m 'x' && git push",
                &["git add", "git commit", "git push"],
                false,
            ),
            (
                "set -e\nexport A=1\ncargo build || exit 1",
                &["cargo build"],
                false,
            ),
            (
                "if [ -f x ]; then cat x; else touch x; fi",
                &["cat", "touch"],
                false,
            ),
            (
                "for f in rm ls; do wc -l $f; done | sort",
                &["wc", "sort"],
                false,
            ),
            (
                "while read -r f; do cp \"$f\" out; done < list",
                &["cp"],
                false,
            ),
            ("[[ -n $A && -n $B ]] || rm x", &[], false),
            ("(cd web; rm -rf dist)", &["rm"], false),
            (
                "make build >log 2>&1 & sleep 1",
                &["make build", "sleep"],
                false,
            ),
            ("curl x &> rm; ls", &["curl", "ls"], false),
            // Nothing but preparation.
            ("cd web", &["cd"], false),
            ("cd web && ./x.sh", &["cd"], true),
            ("[ -d x ]", &[], false),
            // Quotes, escapes, comments, and here-documents.
            ("echo 'a; rm x && curl y'", &["echo"], false),
            ("echo \"a | rm\" '#' ; ls", &["echo", "ls"], false),
            ("echo \"a \\\"; rm \\\"b\"", &["echo"], false),
            ("grep a\\|rm x", &["grep"], false),
            (
                "find . \\( -name a -o -name b \\) -exec rm {} \\;",
                &["find"],
                false,
            ),
            (
                "docker run \\\n  -v a:b \\\n  image",
                &["docker run"],
                false,
            ),
            ("ls # ; rm x\npwd", &["ls", "pwd"], false),
            ("#!/bin/sh\nrm x", &["rm"], false),
            (
                "python3 - <<'EOF'\nimport os\nrm x\nEOF\nls",
                &["python3", "ls"],
                false,
            ),
            (
                "cat <<-A <<B | wc -l\n\trm\n\tA\nrm\nB\npwd",
                &["cat", "wc", "pwd"],
                false,
            ),
            ("jq . <<< 'rm'\nls", &["jq", "ls"], false),
            // Assignments, wrappers, and paths.
            ("CI=1 A='b c' npm run build", &["npm run build"], false),
            (
                "sudo -u rm -E systemctl --user restart x",
                &["systemctl restart"],
                false,
            ),
            ("env -i A=1 nohup setsid pnpm dev", &["pnpm dev"], false),
            (
                "time -p timeout -k 5 10s cargo +nightly test",
                &["cargo test"],
                false,
            ),
            ("ls | xargs -0 -n 1 rm -f", &["ls", "rm"], false),
            ("command -v rm", &["command"], false),
            ("exec 2>&1; env", &["env"], false),
            ("/usr/bin/git status", &["git status"], false),
            (
                "C:\\Tools\\Git\\git.exe status & dir",
                &["git status", "dir"],
                false,
            ),
            (
                "Get-ChildItem C:\\x | Select-String y",
                &["get-childitem", "select-string"],
                false,
            ),
            // Subcommands.
            ("git -C commit status", &["git status"], false),
            ("git --unknown commit", &["git"], false),
            ("git frobnicate", &["git"], false),
            ("docker compose -f up up -d", &["docker compose up"], false),
            ("docker compose frobnicate", &["docker compose"], false),
            ("pnpm --dir web run test", &["pnpm run test"], false),
            ("pnpm run secret-script", &["pnpm run"], false),
            ("npm --prefix=web run dev", &["npm run dev"], false),
            ("uv pip install x", &["uv pip install"], false),
            ("python3.12 -m pytest tests", &["pytest"], false),
            ("python -m private", &["python"], false),
            // Unknown programs, and too many.
            ("./private.sh", &[], false),
            ("ls && ./private.sh", &["ls"], true),
            ("$TOOL x; ls", &["ls"], true),
            ("sudo --user rm x; ls", &["ls"], true),
            (
                "ls; cat x; rm x; pwd; ls",
                &["ls", "cat", "rm", "pwd"],
                false,
            ),
            (
                "ls; cat x; rm x; pwd; df",
                &["ls", "cat", "rm", "pwd"],
                true,
            ),
            // Text that cannot be split for certain.
            ("", &[], false),
            ("# only a comment", &[], false),
            ("ls 'x", &[], false),
            ("ls $(rm x)", &[], false),
            ("ls `rm x`", &[], false),
            ("ls <(rm x)", &[], false),
            ("a=(rm ls); ls", &[], false),
            ("case $x in a) rm;; esac; ls", &[], false),
            ("for %f in (rm ls) do echo", &[], false),
            ("echo a ^& rm x", &[], false),
            ("echo $'\\'; rm x' ''", &[], false),
            ("cat <<EOF\nrm x", &[], false),
            ("cat <<EOF", &[], false),
        ] {
            let expected = (expected.to_vec(), more);
            assert_eq!(programs(command), expected, "{command:?}");
        }
    }

    /// The form that every reader of the log relies on.
    #[test]
    fn program_names_have_a_fixed_form() {
        let word = |word: &str, more: &str| {
            word.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
                && word
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || more.contains(c))
        };
        let setup = SETUP.iter().map(|name| (*name, &[][..]));
        let mut seen = std::collections::HashSet::new();
        for (program, labels) in PROGRAMS.iter().copied().chain(setup) {
            assert!(word(program, "+._-"), "{program}");
            for name in labels.iter().copied().chain([program]) {
                assert!(name.len() <= 40, "{name}");
                assert!(seen.insert(name), "{name} is listed twice");
                let words: Vec<_> = name.split(' ').skip(1).collect();
                assert!(words.len() <= 2, "{name}");
                for sub in words {
                    let letter = sub.starts_with(|c: char| c.is_ascii_lowercase());
                    assert!(letter && word(sub, "_-"), "{name}");
                }
            }
        }
    }

    #[test]
    fn labels_carry_the_purpose_and_the_programs() {
        for (command, purpose, expected) in [
            (
                "cd web && pnpm install",
                Some("Install the web dependencies"),
                r#"/shell command {"purpose":"Install the web dependencies","programs":["pnpm install"]}"#,
            ),
            (
                "cargo test private::case",
                Some("  Run \"all\" tests in package.json\r"),
                r#"/shell tests {"purpose":"Run \"all\" tests in package.json","programs":["cargo test"]}"#,
            ),
            (
                "ls private; ./private.sh",
                None,
                r#"/shell command {"programs":["ls"],"more":true}"#,
            ),
            (
                "./private.sh",
                Some("Aufräumen"),
                r#"/shell command {"purpose":"Aufräumen"}"#,
            ),
            ("./private.sh", None, "/shell command"),
            ("# private", None, "/shell command"),
        ] {
            assert_eq!(label(command, purpose), expected, "{command:?}");
        }
    }

    #[test]
    fn arguments_never_reach_the_label() {
        for command in [
            "git private",
            "git commit -m private",
            "pnpm run private",
            "docker compose -f private up private",
            "private | ls private > private",
            "PRIVATE=private sudo -u private private",
            "cat <<private\nprivate\nprivate",
            "cd private && export private=private",
            "python3 -c 'private'",
            "ssh private@private 'private'",
            "/private/private /private",
            "/private/ls",
        ] {
            let label = label(command, None).to_lowercase();
            assert!(!label.contains("private"), "{command:?}: {label}");
        }
    }

    #[test]
    fn unsafe_purposes_are_left_out() {
        for purpose in [
            "",
            "   ",
            "Open https://example.com",
            "Write to someone@example.com now",
            "Use tab\there",
            "Hide \u{202e}this",
            "Hide\u{200b}this",
            "Hide \u{110bd}this",
            "Use Ab1Ab1Ab1Ab1Ab1Ab1Ab1Ab1",
            &format!("Use {}", "0a".repeat(32)),
            // Checked before it is cut.
            &format!("{} https://example.com", "a ".repeat(200)),
        ] {
            assert_eq!(safe_purpose(purpose), None, "{purpose:?}");
        }
        for purpose in [
            "Edit package.json",
            "Email @someone at 5 @ home",
            "빌드 확인",
        ] {
            assert_eq!(safe_purpose(purpose).as_deref(), Some(purpose));
        }
    }

    #[test]
    fn long_purposes_are_cut_at_a_character() {
        let whole = "가".repeat(MAX_PURPOSE / 3);
        assert_eq!(safe_purpose(&whole).as_deref(), Some(whole.as_str()));
        for start in ["", "a", "ab"] {
            let long = format!("{start}{}", "가".repeat(MAX_PURPOSE));
            let cut = safe_purpose(&long).expect("a safe purpose");
            let kept = cut.strip_suffix('…').expect("an ellipsis");
            assert!(long.starts_with(kept), "{cut}");
            assert!(
                cut.len() <= MAX_PURPOSE && cut.len() > MAX_PURPOSE - 3,
                "{cut}"
            );
        }
    }

    #[test]
    fn only_a_leading_comment_above_a_command_is_a_purpose() {
        for (command, expected) in [
            ("# List files\nls", Some(("List files", "ls"))),
            ("# A\r\n\n  ls\n  pwd", Some(("A\r", "ls\n  pwd"))),
            ("# A\n# B\nls", Some(("A", "# B\nls"))),
            ("#!/bin/sh\nls", None),
            ("#List files\nls", None),
            ("# List files", None),
            ("# List files\n \n", None),
            ("ls # A\npwd", None),
            ("ls\n# A\npwd", None),
        ] {
            assert_eq!(split(command), expected, "{command:?}");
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
