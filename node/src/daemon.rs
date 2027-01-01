//! The background service that keeps a paired node running: a systemd user
//! unit on Linux, a LaunchAgent on macOS, a scheduled task on Windows. It
//! always belongs to the current user and never needs root, administrator
//! rights, or `sudo`. There is one per user.
//!
//! The service itself holds only two values, the `croffle` executable and
//! the state file: it runs `croffle daemon run <state file>`. The settings
//! of the node, which may contain secrets, are saved beside the state file in
//! `<state file>.daemon`, which only its owner can access. They are the flags
//! of `croffle run` and the environment variables in [`CAPTURED`] as they
//! were at `croffle daemon install`. `daemon run` ([`run`]) starts `croffle
//! run` with exactly those: a variable that was unset then is unset again,
//! whatever the service manager has. So a restart after an update never
//! changes what the user chose to offer.
//!
//! All services start the node again about 30 s after a failure, but not
//! after a clean stop. On Linux the output goes to the journal; on macOS and
//! Windows to `<state file>.log`.
//!
//! What only [`lock`] shares with a node in the foreground is the lock file
//! `<state file>.lock`: the engine lets a newer link of a node replace the
//! older one, so two processes of one node would keep cutting each other off.
//!
//! NOT VERIFIED on real systems: the macOS and the Windows service. Their
//! modules say what they rely on.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::client::{Refused, read_private};
use crate::paths::{LOCK, SETTINGS, STATE_ENV, beside};

#[cfg(any(not(any(windows, target_os = "macos")), test))]
mod linux;
#[cfg(any(target_os = "macos", test))]
mod macos;
#[cfg(any(windows, test))]
mod windows;

#[cfg(not(any(windows, target_os = "macos")))]
use linux::manager as system;
#[cfg(target_os = "macos")]
use macos::manager as system;
#[cfg(windows)]
use windows::manager as system;

/// The environment the service saves besides the resolved state file:
/// everything `croffle run` reads that a service manager would not provide.
const CAPTURED: [&str; 15] = [
    "PATH",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "AGENT_BROWSER_EXECUTABLE_PATH",
    "CROFFLE_NODE_SCOPES",
    "CROFFLE_NODE_MCP_ENDPOINTS",
    "CROFFLE_NODE_MCP_STDIO",
    "CROFFLE_CLAUDE_AGENT_ACP",
    "CROFFLE_VNC_PORT",
    "CROFFLE_CUA_DRIVER",
    "CROFFLE_AGENT_BROWSER",
    "CROFFLE_BROWSER_PROFILES",
    "CROFFLE_BROWSER_PLATFORM",
    "CROFFLE_VAULT_PROVIDERS",
    "CROFFLE_MANAGED_VAULT_CLI",
];

/// More than an environment can hold.
const MAX_SETTINGS_BYTES: u64 = 4 << 20;

const RUNNING: &str = "this node is already running; see `croffle daemon status`";
const FOREGROUND: &str = "this node is running with `croffle run`; stop that first, then run \
                          `croffle daemon install`";
const NOT_INSTALLED: &str =
    "the background service is not installed; install it with `croffle daemon install`";

/// Claims `state` for this process until the returned file is dropped, so
/// that no second `croffle run` serves the same node. A file system without
/// locks, or a directory without room for the lock file, does not keep the
/// node from running.
pub fn lock(state: &Path) -> Result<Option<File>, &'static str> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    owner_only(&mut options);
    let Ok(file) = options.open(beside(state, LOCK)) else {
        return Ok(None);
    };
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => Err(RUNNING),
        Ok(()) | Err(TryLockError::Error(_)) => Ok(Some(file)),
    }
}

/// Whether some process holds [`lock`] for `state`.
fn is_locked(state: &Path) -> bool {
    File::open(beside(state, LOCK))
        .is_ok_and(|file| matches!(file.try_lock(), Err(TryLockError::WouldBlock)))
}

/// New files get mode 0600 on Unix; on Windows they inherit the owner-only
/// access list of the state directory.
fn owner_only(options: &mut OpenOptions) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = options;
}

/// What the service runs: `<exe> daemon run <state>`.
#[cfg_attr(test, derive(Debug, PartialEq))]
struct Service {
    exe: String,
    state: String,
}

impl Service {
    /// The service for `state` with this executable.
    fn current(state: &Path) -> Result<Self, String> {
        let exe = std::env::current_exe()
            .ok()
            .filter(|exe| exe.is_file())
            .ok_or("could not locate the croffle executable; was it moved or replaced?")?;
        Ok(Self {
            exe: plain(&exe)?,
            state: plain(state)?,
        })
    }
}

/// `path` as text that every service definition can hold.
fn plain(path: &Path) -> Result<String, String> {
    path.to_str()
        .filter(|text| !text.contains(char::is_control))
        .map(str::to_owned)
        .ok_or_else(|| {
            format!("the path {path:?} must be UTF-8 without control characters for the service")
        })
}

/// How to run the node, as saved in `<state file>.daemon`. No `Debug`, as the
/// environment may hold secrets.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    computer_use: bool,
    env: BTreeMap<String, String>,
}

impl Settings {
    /// The settings in the variables that `var` reads, unset ones left out.
    fn capture(
        state: &str,
        computer_use: bool,
        var: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Self, String> {
        let mut env = BTreeMap::from([(STATE_ENV.to_owned(), state.to_owned())]);
        for name in CAPTURED {
            if let Some(value) = var(name) {
                let value = value
                    .into_string()
                    .map_err(|_| format!("{name} must be UTF-8 for the background service"))?;
                env.insert(name.to_owned(), value);
            }
        }
        Ok(Self { computer_use, env })
    }

    fn load(state: &Path) -> Result<Self, String> {
        let path = beside(state, SETTINGS);
        read_private(&path, MAX_SETTINGS_BYTES)
            .map_err(|refused| match refused {
                Refused::Missing => "missing",
                Refused::Unreadable => "unreadable",
                Refused::NotRegular => "not a regular file",
                #[cfg(unix)]
                Refused::Loose => "accessible by others than its owner",
                Refused::TooLarge => "too large",
                Refused::Place(message) => message,
            })
            .and_then(|raw| serde_json::from_slice(&raw).map_err(|_| "not valid"))
            .map_err(|problem| {
                format!(
                    "the service settings {} cannot be used: {problem}; run `croffle daemon \
                     install` again",
                    path.display()
                )
            })
    }

    /// `croffle run` with these settings in place of the inherited ones.
    fn command(&self) -> Result<Command, String> {
        let exe = std::env::current_exe().map_err(|_| "could not locate the croffle executable")?;
        let mut command = Command::new(exe);
        command.arg("run");
        if self.computer_use {
            command.arg("--computer-use");
        }
        for name in CAPTURED {
            command.env_remove(name);
        }
        command.envs(&self.env);
        Ok(command)
    }
}

/// A file this process replaced or created.
struct Written {
    path: PathBuf,
    before: Option<Vec<u8>>,
}

impl Written {
    /// Puts back what was there, as far as possible: a step after the write
    /// already failed, and that is what the user has to know.
    fn undo(self) {
        let _ = match self.before {
            Some(before) => replace(&self.path, &before),
            None => fs::remove_file(&self.path),
        };
    }
}

/// Writes `content` to `path`, readable only by its owner. The file appears
/// complete or not at all.
fn write(path: PathBuf, content: &[u8]) -> Result<Written, String> {
    let failed = |_| format!("could not write {}", path.display());
    let before = match fs::read(&path) {
        Ok(before) => Some(before),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(failed(error)),
    };
    replace(&path, content).map_err(failed)?;
    Ok(Written { path, before })
}

fn replace(path: &Path, content: &[u8]) -> std::io::Result<()> {
    let temp = beside(path, &format!(".{}.tmp", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    owner_only(&mut options);
    let mut file = options.open(&temp)?;
    let written = file.write_all(content).and_then(|()| file.sync_all());
    drop(file);
    let written = written.and_then(|()| fs::rename(&temp, path));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

/// Removes `path`, which may already be gone.
fn remove(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(format!("could not remove {}", path.display()))
        }
        _ => Ok(()),
    }
}

/// An installed service.
pub struct Installed {
    /// Whether it was started now rather than at the next sign-in.
    pub started: bool,
    /// Whether it starts at boot rather than when the user signs in.
    pub at_boot: bool,
    /// What the user should know besides.
    pub notes: Vec<String>,
}

/// Installs the service for the paired node of `state`, with the settings in
/// this process's environment, and starts it. The caller has checked that
/// `croffle run` would accept them. Unless `replace`, a service for another
/// node that still has its state file is left alone.
pub fn install(state: &Path, computer_use: bool, replace: bool) -> Result<Installed, String> {
    let service = Service::current(state)?;
    let settings = Settings::capture(&service.state, computer_use, |name| std::env::var_os(name))?;
    let settings =
        serde_json::to_vec(&settings).map_err(|_| "could not write the service settings")?;
    let before = system::registered()?;
    let other = before
        .as_ref()
        .map(|before| Path::new(&before.state))
        .filter(|other| *other != state);
    if let Some(other) = other
        && !replace
        && other.exists()
    {
        return Err(format!(
            "it already runs another node (state file {})",
            other.display()
        ));
    }
    if is_locked(state) && (before.is_none() || other.is_some() || !system::running(&service)?) {
        return Err(FOREGROUND.to_owned());
    }
    let written = write(beside(state, SETTINGS), &settings)?;
    let mut installed = match system::install(&service, before.as_ref()) {
        Ok(installed) => installed,
        Err(message) => {
            written.undo();
            return Err(message);
        }
    };
    if let Some(other) = other {
        installed.notes.push(format!(
            "the service no longer runs the node of {}",
            other.display()
        ));
        if let Err(message) = remove(&beside(other, SETTINGS)) {
            installed.notes.push(message);
        }
    }
    Ok(installed)
}

/// Restarts the service with its saved settings. Returns whether it runs now
/// rather than at the next sign-in.
pub fn restart() -> Result<bool, String> {
    let service = system::registered()?.ok_or(NOT_INSTALLED)?;
    Settings::load(Path::new(&service.state))?;
    if !Path::new(&service.exe).is_file() {
        return Err(format!(
            "the service runs {}, which is gone; run `croffle daemon install` again",
            service.exe
        ));
    }
    system::restart(&service)
}

/// What to tell about the service, and whether it is running.
pub fn status() -> Result<(String, bool), String> {
    let Some(service) = system::registered()? else {
        return Ok((NOT_INSTALLED.to_owned(), false));
    };
    let running = system::running(&service)?;
    let text = format!(
        "the background service is {}\nstate file: {}\nlog: {}",
        if running {
            "running"
        } else {
            "installed but not running"
        },
        service.state,
        system::log(&service),
    );
    Ok((text, running))
}

/// Stops and removes the service and its saved settings, and returns whether
/// there was one. Without one, settings left beside `state` are removed. The
/// pairing and the log stay.
pub fn uninstall(state: Option<&Path>) -> Result<bool, String> {
    let service = system::registered()?;
    if let Some(service) = &service {
        system::uninstall(service)?;
    }
    let served = service.as_ref().map(|service| Path::new(&service.state));
    if let Some(state) = served.or(state) {
        remove(&beside(state, SETTINGS))?;
    }
    Ok(service.is_some())
}

/// What the service manager starts: the node of `state` with its saved
/// settings. On Unix it becomes `croffle run` and keeps its process id, which
/// systemd and launchd watch; on Windows it stays and supervises it.
pub fn run(state: &Path) -> Result<(), String> {
    system::run(state)
}

/// Replaces this process with `command`; returns only the failure.
#[cfg(unix)]
fn exec(mut command: Command) -> String {
    use std::os::unix::process::CommandExt;
    let error = command.exec();
    format!("could not start `croffle run`: {error}")
}

/// Opens `<state file>.log` to append to it, and starts it afresh when it has
/// grown over 1 MiB. launchd would create it readable for others.
#[cfg(any(windows, target_os = "macos", test))]
fn open_log(state: &Path) -> std::io::Result<File> {
    const MAX: u64 = 1 << 20;
    let path = beside(state, crate::paths::LOG);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if !metadata.is_file() || metadata.len() > MAX => fs::remove_file(&path)?,
        _ => {}
    }
    let mut options = OpenOptions::new();
    options.append(true).create(true);
    owner_only(&mut options);
    let file = options.open(&path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

/// Appends an error to the log, where those of the node itself are too.
#[cfg(any(windows, target_os = "macos"))]
fn note(log: Option<&File>, message: &str) {
    if let Some(mut log) = log {
        let _ = writeln!(log, "croffle node: {message}");
    }
}

/// Reads the service definition at `path` with `parse`, which knows only
/// what croffle writes: anything else there is the user's own.
#[cfg(unix)]
fn read_definition(
    path: &Path,
    parse: impl Fn(&str) -> Option<Service>,
) -> Result<Option<Service>, String> {
    match fs::read(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(format!("could not read {}", path.display())),
        Ok(raw) => str::from_utf8(&raw)
            .ok()
            .and_then(parse)
            .map(Some)
            .ok_or_else(|| {
                format!(
                    "{} was not written by Croffle; move it away first",
                    path.display()
                )
            }),
    }
}

/// The directory in the variable `name`, if it is an absolute path.
#[cfg(unix)]
fn directory(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// Why a tool failed: the first line it wrote on stderr, or its exit status.
#[cfg(unix)]
fn reason(output: &std::process::Output) -> String {
    const MAX: usize = 200;
    let text = String::from_utf8_lossy(&output.stderr);
    match text.lines().map(str::trim).find(|line| !line.is_empty()) {
        Some(line) => line.chars().filter(|c| !c.is_control()).take(MAX).collect(),
        None => output.status.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Paths that every service definition has to escape somewhere.
    pub(super) fn awkward() -> [Service; 3] {
        let service = |exe: &str, state: &str| Service {
            exe: exe.to_owned(),
            state: state.to_owned(),
        };
        [
            service("/usr/bin/croffle", "/home/me/.config/croffle/node.state"),
            service(
                "/home/a b/50%% $HOME ${X} $$/croffle",
                "/home/é 한/100%h $HOME $$ ${X} & <b> 'q'/node.state",
            ),
            service("/a&amp;b</string>/croffle", "/x\" daemon run \"\\\\y\\"),
        ]
    }

    #[test]
    fn captures_settings_exactly_and_only_known_ones() {
        let settings = Settings::capture("/s/node.state", true, |name| {
            match name {
                "PATH" => Some("/opt/é:/bin"),
                "CROFFLE_VNC_PORT" => Some(""),
                "CROFFLE_CLAUDE_AGENT_ACP" => Some("/opt/bin/claude-agent-acp"),
                "CROFFLE_NODE_SCOPES" => None,
                "CROFFLE_NODE_STATE" => panic!("the resolved path is used"),
                _ => None,
            }
            .map(OsString::from)
        })
        .expect("captured");
        assert_eq!(
            serde_json::to_value(&settings).expect("json"),
            serde_json::json!({
                "computer_use": true,
                "env": {
                    "PATH": "/opt/é:/bin",
                    "CROFFLE_VNC_PORT": "",
                    "CROFFLE_CLAUDE_AGENT_ACP": "/opt/bin/claude-agent-acp",
                    "CROFFLE_NODE_STATE": "/s/node.state",
                },
            })
        );
    }

    #[cfg(unix)]
    #[test]
    fn refuses_what_cannot_be_saved_as_text() {
        use std::os::unix::ffi::OsStringExt;
        let invalid = || OsString::from_vec(vec![b'/', 0xff]);
        assert_eq!(
            Settings::capture("/s", false, |name| {
                (name == "CROFFLE_CUA_DRIVER").then(invalid)
            })
            .err()
            .as_deref(),
            Some("CROFFLE_CUA_DRIVER must be UTF-8 for the background service")
        );
        assert!(plain(Path::new(&invalid())).is_err());
        assert!(plain(Path::new("/a\nExecStart=/b")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_log_is_private_and_starts_afresh_only_when_large() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let state = dir.path().join("node.state");
        let log = dir.path().join("node.state.log");
        fs::write(&log, "old\n").expect("log");
        fs::set_permissions(&log, fs::Permissions::from_mode(0o644)).expect("chmod");
        let append = |text: &str| {
            open_log(&state)
                .and_then(|mut log| log.write_all(text.as_bytes()))
                .expect("append");
        };
        append("new\n");
        assert_eq!(fs::read_to_string(&log).expect("log"), "old\nnew\n");
        let mode = fs::metadata(&log).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);

        fs::write(&log, vec![b'x'; (1 << 20) + 1]).expect("log");
        append("fresh\n");
        assert_eq!(fs::read_to_string(&log).expect("log"), "fresh\n");

        // Never written through a link.
        let elsewhere = dir.path().join("elsewhere");
        fs::write(&elsewhere, "mine").expect("file");
        fs::remove_file(&log).expect("remove");
        std::os::unix::fs::symlink(&elsewhere, &log).expect("symlink");
        append("log\n");
        assert_eq!(fs::read_to_string(&elsewhere).expect("file"), "mine");
    }
}
