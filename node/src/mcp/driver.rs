//! The Cua-signed Cua Driver: which copy is used, its checks, and the
//! process of a copy that comes with croffle.
//!
//! # The app of `croffle run --computer-use` on macOS
//!
//! croffle's macOS bundle keeps `CuaDriver.app` beside `croffle`.
//! Whatever is at that place, next to the real executable (links to it are
//! followed; the working directory, `PATH`, and the environment never
//! count), is the app used: when it fails a check the node does not start
//! and nothing else is tried. Only when nothing is there is the installed
//! app at [`SIGNED_APP`] used.
//!
//! cua-driver itself launches only the app in `/Applications`, so the node
//! runs the bundled app's service on its own: `cua-driver serve --socket
//! <private directory>/cua.sock`. Started like that, the service makes
//! itself its own responsible process, so macOS asks for and applies the
//! permissions of Cua Driver, not those of croffle or the terminal. [`App`]
//! confirms that before any tool call. The tool calls run `cua-driver mcp --embedded
//! --socket <the same>`, which fails instead of launching another copy when
//! the service is gone. `serve` itself must never be embedded: it would then
//! act with the permissions of whatever started the node.
//!
//! # The driver included in the desktop app
//!
//! The desktop app ships the bare `cua-driver` executable, unmodified:
//! `Contents/Helpers/cua-driver` on macOS, `cua-driver.exe` beside the node
//! on Windows. Only the app's own node looks there ([`included`]), and
//! whatever is there is the driver: when it fails its check, Computer Use is
//! off and nothing else is tried.
//!
//! Its service is embedded on purpose: a child of the app's node that acts
//! with the macOS permissions of croffle itself and never prompts. macOS
//! answers a process about its permissions once and for all, so a service
//! that lacks one is stopped, and the next tool call starts a new one.
//!
//! On macOS its signature is checked before every start. On Windows only the
//! app's build checks it: who can replace this file can replace the node.
//!
//! # The service
//!
//! On Unix every node run has its own new directory that only its user can
//! enter, so it never talks to or stops the service of another node, and
//! nothing can put another socket there first. A guard process ends the
//! service and removes the directory when the node ends in any way, also when
//! killed. On Windows the service has a pipe with an unguessable name, which
//! it opens to its own user alone and only if nobody has that name, and a job
//! object that ends with the node.
//!
//! [`setup`] tells croffle's desktop app where the driver stands, and opens
//! the installed app's own guide to its permissions when the user asks.

use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(unix)]
use tokio::process::Child;
use tokio::process::Command;
use tokio::sync::{Mutex, oneshot};
use tokio::time::{Instant, sleep, timeout};

use super::cua::{DRIVER_ENV, hidden};

/// The installed Cua Driver app.
pub const SIGNED_APP: &str = "/Applications/CuaDriver.app";
/// The bundled app's name beside `croffle`.
const BUNDLED_APP: &str = "CuaDriver.app";
/// The `CFBundleExecutable` the app must declare: the node runs
/// `<app>/Contents/MacOS/cua-driver`.
const EXECUTABLE: &str = "cua-driver";
/// The `CFBundleIdentifier` of the bundled app.
const IDENTIFIER: &str = "com.trycua.driver";
/// The oldest release the node is made for. A bundled app must have it; an
/// older installed one still runs, but refuses some calls: 0.28.1 knows no
/// size limit for a desktop screenshot.
const OLDEST: [u32; 4] = [0, 78, 0, 0];
/// The code requirement the installed app must satisfy: Apple-issued signing
/// certificate, Cua Driver's identifier, and Cua's Apple team.
const INSTALLED_REQUIREMENT: &str = r#"=anchor apple generic and identifier "com.trycua.driver" and certificate leaf[subject.OU] = "YCK386LBJ7""#;
/// The code requirement the bundled app must satisfy: the above, with a
/// Developer ID certificate, as croffle's packaging demands of the release.
const BUNDLED_REQUIREMENT: &str = r#"=anchor apple generic and identifier "com.trycua.driver" and certificate 1[field.1.2.840.113635.100.6.2.6] and certificate leaf[field.1.2.840.113635.100.6.1.13] and certificate leaf[subject.OU] = "YCK386LBJ7""#;
/// The code requirement the included driver must satisfy: the above for the
/// bare executable, which Cua signs with an identifier of its own.
const INCLUDED_REQUIREMENT: &str = r#"=anchor apple generic and identifier "cua-driver" and certificate 1[field.1.2.840.113635.100.6.2.6] and certificate leaf[field.1.2.840.113635.100.6.1.13] and certificate leaf[subject.OU] = "YCK386LBJ7""#;

const UNLOCATED: &str = "--computer-use could not tell where croffle itself is, so it \
                         cannot look for the CuaDriver.app beside it";
const INSTALLED_MISSING: &str = "--computer-use needs the CuaDriver.app of croffle's macOS \
                                 bundle beside croffle, or Cua Driver at \
                                 /Applications/CuaDriver.app; install that one with croffle's \
                                 install-macos.sh, then run `DO_NOT_TRACK=1 \
                                 /Applications/CuaDriver.app/Contents/MacOS/cua-driver \
                                 permissions grant`";
const INSTALLED_UNTRUSTED: &str = "--computer-use needs /Applications/CuaDriver.app unmodified \
                                   and signed by Cua (com.trycua.driver, team YCK386LBJ7); move \
                                   that app aside and install Cua Driver again with croffle's \
                                   install-macos.sh";
const INSTALLED_UNCHECKED: &str = "--computer-use could not check /Applications/CuaDriver.app \
                                   with /usr/bin/codesign and /usr/bin/plutil";
const BUNDLED_UNTRUSTED: &str = "--computer-use needs the CuaDriver.app beside croffle \
                                 unmodified and signed by Cua (com.trycua.driver, team \
                                 YCK386LBJ7); unpack croffle's macOS bundle again";
const BUNDLED_UNCHECKED: &str = "--computer-use could not check the CuaDriver.app beside \
                                 croffle with /usr/bin/codesign and /usr/bin/plutil";
const BUNDLED_OLD: &str = "--computer-use needs the CuaDriver.app beside croffle to be \
                           version 0.78.0 or later; unpack croffle's macOS bundle again";
const INCLUDED_DAMAGED: &str = "the Cua Driver included in Croffle is damaged or was changed, so \
                                it is not used; install Croffle again on this computer";
const INCLUDED_UNCHECKED: &str = "the Cua Driver included in Croffle could not be checked, so it \
                                  is not used; quit and reopen Croffle on this computer";

/// Why the bundled app refuses tool calls until its user acts. Its own
/// window guides them.
pub const NEEDS_PERMISSIONS: &str = "Cua Driver is waiting for macOS permissions: on the Mac, \
                                     follow its window to turn on Accessibility and Screen \
                                     Recording for CuaDriver in System Settings";
/// Why the included driver refuses tool calls until croffle itself has both
/// permissions.
const CROFFLE_NEEDS_PERMISSIONS: &str = "Croffle is missing macOS permissions: tell the user to \
                                         turn on Croffle under Accessibility and under Screen & \
                                         System Audio Recording in System Settings, then to quit \
                                         and reopen Croffle if it still fails";
const NOT_STARTED: &str = "the bundled Cua Driver did not start";
const INCLUDED_NOT_STARTED: &str = "the Cua Driver included in Croffle did not start";
const NOT_ITS_OWN: &str = "the bundled Cua Driver does not run with its own macOS permissions, \
                           so the node does not use it";
const NOT_CROFFLES: &str = "the Cua Driver included in Croffle does not run with Croffle's macOS \
                            permissions, so the node does not use it";

/// Longest Unix socket path macOS accepts, without its final NUL.
#[cfg(unix)]
const MAX_SOCKET: usize = 103;
/// Time for the service to answer after its start.
const START: Duration = Duration::from_secs(20);
/// Pause between two looks at a starting service.
const POLL: Duration = Duration::from_millis(200);
/// Time for the service to answer one question.
const ASK: Duration = Duration::from_secs(10);
/// Time for the service, and then its guard, to exit once told to.
const STOP: Duration = Duration::from_secs(10);
/// Time for the service to go once killed.
const REAP: Duration = Duration::from_secs(1);
/// Time for [`setup`] to check the app.
const CHECK: Duration = Duration::from_secs(10);
/// Time for a running service to answer [`setup`].
const PEEK: Duration = Duration::from_secs(5);
/// The exit status of a call to a service that waits for its permissions.
const TEMPFAIL: i32 = 75;

/// The guard: `sh -c GUARD sh <program> <socket> <directory>`. Its stdin is a
/// pipe that only the node holds and never writes to, so `read` returns when
/// the node closes it or ends. It signals no process: `stop` reaches only
/// the service on this run's own socket.
#[cfg(unix)]
const GUARD: &str = r#"read -r _
"$1" stop --socket "$2"
/bin/rm -rf -- "$3""#;

/// Set by the environment, each of these would keep the service from
/// becoming its own responsible process.
const NOT_FOR_SERVE: [&str; 2] = [
    "CUA_DRIVER_EMBEDDED",
    "CUA_DRIVER_RS_RESPONSIBILITY_DISCLAIMED",
];

/// The Windows process creation flag `CREATE_NO_WINDOW`: a console program
/// opens no console window.
#[cfg(windows)]
pub(super) const NO_WINDOW: u32 = 0x0800_0000;

/// A verified executable and, when it comes with croffle, the [`App`] that
/// runs its service.
pub(super) type Found = (PathBuf, Option<Arc<App>>);

/// Finds and checks the app, and returns its executable; for the bundled
/// app, also the [`App`] that runs its service. Starts nothing.
pub(super) fn find() -> Result<Found, &'static str> {
    let executable = std::env::current_exe().map_err(|_| UNLOCATED)?;
    choose(&executable, Path::new(SIGNED_APP), Tools::apple())
}

/// Checks the driver included in the desktop app this node belongs to.
/// `None` when there is none, as in builds without it. Starts nothing.
pub(super) fn included() -> Option<Result<Found, &'static str>> {
    if !cfg!(any(target_os = "macos", windows)) {
        return None;
    }
    match std::env::current_exe() {
        Ok(executable) => choose_included(&executable, Tools::apple()),
        Err(_) => Some(Err(INCLUDED_UNCHECKED)),
    }
}

fn choose_included(executable: &Path, tools: Tools) -> Option<Result<Found, &'static str>> {
    match locate_included(executable) {
        Ok(None) => None,
        Ok(Some(driver)) => Some(open(driver, Place::Included, tools)),
        Err(_) => Some(Err(INCLUDED_UNCHECKED)),
    }
}

/// The driver included in the desktop app whose node was started as
/// `executable`, if anything is at its place.
fn locate_included(executable: &Path) -> io::Result<Option<PathBuf>> {
    let driver = if cfg!(windows) {
        executable.with_file_name("cua-driver.exe")
    } else {
        let mut place = executable.canonicalize()?;
        // `MacOS/croffle-node`, whose folder is beside `Helpers`.
        place.pop();
        place.with_file_name("Helpers").join(EXECUTABLE)
    };
    Ok(match driver.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        _ => Some(driver),
    })
}

/// The app that a node started as `executable` uses: the one beside it if
/// anything is there, else `installed`.
fn locate(executable: &Path, installed: &Path) -> io::Result<(PathBuf, Place)> {
    let bundle = executable.canonicalize()?.with_file_name(BUNDLED_APP);
    Ok(match bundle.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            (installed.to_owned(), Place::Installed)
        }
        _ => (bundle, Place::Bundled),
    })
}

fn choose(executable: &Path, installed: &Path, tools: Tools) -> Result<Found, &'static str> {
    let (bundle, place) = locate(executable, installed).map_err(|_| UNLOCATED)?;
    open(bundle, place, tools)
}

/// Verifies the copy at `bundle` and prepares its service, if the node runs it.
fn open(bundle: PathBuf, place: Place, tools: Tools) -> Result<Found, &'static str> {
    let program = verify(&bundle, place, &tools).map_err(|problem| problem.text(place))?;
    if place == Place::Installed {
        return Ok((program, None));
    }
    #[cfg(unix)]
    let dir = private_dir(&std::env::temp_dir());
    let app = App {
        #[cfg(unix)]
        socket: dir.join(SOCKET),
        #[cfg(windows)]
        socket: private_pipe().ok_or(place.not_started())?,
        #[cfg(unix)]
        dir,
        program: program.clone(),
        bundle,
        place,
        tools,
        service: Mutex::new(Service {
            running: None,
            // The desktop app may start its first service much later.
            checked: place != Place::Included,
        }),
    };
    Ok((program, Some(Arc::new(app))))
}

/// A new, unguessable pipe name for this run's service.
#[cfg(windows)]
fn private_pipe() -> Option<PathBuf> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).ok()?;
    let random = u128::from_ne_bytes(random);
    Some(format!(r"\\.\pipe\croffle-cua-{random:032x}").into())
}

/// The service's socket in its private directory.
#[cfg(unix)]
const SOCKET: &str = "cua.sock";

/// A new name for this run's private directory, in `temp` or, when a socket
/// path there would be too long or not UTF-8, as cua-driver needs it, in
/// `/tmp`. The name only has to be unused: creating the directory fails if
/// anything is there.
#[cfg(unix)]
fn private_dir(temp: &Path) -> PathBuf {
    use std::hash::{BuildHasher, RandomState};
    let name = format!(
        "croffle-cua-{:016x}",
        RandomState::new().hash_one(std::process::id())
    );
    let dir = temp.join(&name);
    let fits = dir
        .to_str()
        .is_some_and(|text| text.len() + 1 + SOCKET.len() <= MAX_SOCKET);
    if temp.is_absolute() && fits {
        dir
    } else {
        Path::new("/tmp").join(name)
    }
}

/// Which copy of the driver is checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// The app beside `croffle`.
    Bundled,
    /// The app at [`SIGNED_APP`].
    Installed,
    /// The bare executable in the desktop app.
    Included,
}

impl Place {
    /// What the environment of its processes adds to the node's.
    fn environment(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Bundled | Self::Installed => &[("DO_NOT_TRACK", "1")],
            Self::Included => &[
                ("CUA_DRIVER_EMBEDDED", "1"),
                ("DO_NOT_TRACK", "1"),
                ("CUA_DRIVER_RS_UPDATE_CHECK", "false"),
            ],
        }
    }

    /// Whose macOS permissions its service must act with.
    fn attribution(self) -> &'static str {
        match self {
            Self::Bundled | Self::Installed => "driver-daemon",
            Self::Included => "host",
        }
    }

    fn not_started(self) -> &'static str {
        match self {
            Self::Bundled | Self::Installed => NOT_STARTED,
            Self::Included => INCLUDED_NOT_STARTED,
        }
    }

    fn not_attributed(self) -> &'static str {
        match self {
            Self::Bundled | Self::Installed => NOT_ITS_OWN,
            Self::Included => NOT_CROFFLES,
        }
    }

    fn needs_permissions(self) -> &'static str {
        match self {
            Self::Bundled | Self::Installed => NEEDS_PERMISSIONS,
            Self::Included => CROFFLE_NEEDS_PERMISSIONS,
        }
    }
}

/// Why a copy is not used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Problem {
    Missing,
    /// Modified, not signed by Cua, or not laid out like its app.
    Untrusted,
    /// The checks could not run.
    Unchecked,
    /// Older than [`OLDEST`].
    Old,
}

impl Problem {
    /// The operator's next step.
    fn text(self, place: Place) -> &'static str {
        match (place, self) {
            (Place::Bundled, Self::Missing | Self::Untrusted) => BUNDLED_UNTRUSTED,
            (Place::Bundled, Self::Unchecked) => BUNDLED_UNCHECKED,
            (Place::Bundled, Self::Old) => BUNDLED_OLD,
            (Place::Installed, Self::Missing) => INSTALLED_MISSING,
            (Place::Installed, Self::Untrusted | Self::Old) => INSTALLED_UNTRUSTED,
            (Place::Installed, Self::Unchecked) => INSTALLED_UNCHECKED,
            (Place::Included, Self::Missing | Self::Untrusted | Self::Old) => INCLUDED_DAMAGED,
            (Place::Included, Self::Unchecked) => INCLUDED_UNCHECKED,
        }
    }

    /// What [`setup`] says about it.
    fn state(self, place: Place) -> DriverState {
        match self {
            Self::Unchecked => DriverState::Unknown,
            _ if place == Place::Included => DriverState::Damaged,
            Self::Missing => DriverState::Missing,
            Self::Untrusted => DriverState::Invalid,
            Self::Old => DriverState::Outdated,
        }
    }
}

/// The programs that check the app.
#[derive(Clone, Debug)]
struct Tools {
    codesign: PathBuf,
    plutil: PathBuf,
}

impl Tools {
    /// Apple's, by absolute path so `PATH` cannot replace them.
    fn apple() -> Self {
        Self {
            codesign: "/usr/bin/codesign".into(),
            plutil: "/usr/bin/plutil".into(),
        }
    }

    /// Refuses `code` unless `codesign --verify --strict`, with the `extra`
    /// options, accepts it against `requirement`.
    fn check_signature(
        &self,
        code: &Path,
        requirement: &str,
        extra: &[&str],
    ) -> Result<(), Problem> {
        let signed = quiet(&self.codesign)
            .arg("--verify")
            .args(extra)
            .args(["--strict", "-R", requirement])
            .arg(code)
            .status()
            .map_err(|_| Problem::Unchecked)?;
        if signed.success() {
            Ok(())
        } else {
            Err(Problem::Untrusted)
        }
    }

    /// The value of `key` in the `Info.plist` of the verified `app`.
    fn declared(&self, app: &Path, key: &str) -> Result<String, Problem> {
        let output = quiet(&self.plutil)
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(app.join("Contents/Info.plist"))
            .stdout(Stdio::piped())
            .output()
            .map_err(|_| Problem::Unchecked)?;
        let value = String::from_utf8(output.stdout).map_err(|_| Problem::Untrusted)?;
        if !output.status.success() {
            return Err(Problem::Untrusted);
        }
        Ok(value.strip_suffix('\n').map(str::to_owned).unwrap_or(value))
    }

    /// Refuses a verified `app` older than [`OLDEST`].
    fn check_version(&self, app: &Path) -> Result<(), Problem> {
        if recent(&self.declared(app, "CFBundleShortVersionString")?) {
            Ok(())
        } else {
            Err(Problem::Old)
        }
    }
}

/// Verifies the Cua Driver app at `app` and returns its executable,
/// `app/Contents/MacOS/cua-driver`. The app, `Contents`, and `MacOS` must
/// be real directories and the executable a real executable file (no
/// symbolic links); `codesign --verify --deep --strict` must accept the app
/// against its place's requirement; and its sealed `Info.plist` must name
/// [`EXECUTABLE`] as `CFBundleExecutable`, so the verified main executable
/// is the file that runs. The bundled app must also declare [`IDENTIFIER`]
/// and a version of at least [`OLDEST`]. Anything else fails closed. The
/// included driver is no app: see [`verify_included`].
fn verify(app: &Path, place: Place, tools: &Tools) -> Result<PathBuf, Problem> {
    let requirement = match place {
        Place::Bundled => BUNDLED_REQUIREMENT,
        Place::Installed => INSTALLED_REQUIREMENT,
        Place::Included => return verify_included(app, tools),
    };
    let contents = app.join("Contents");
    let folder = contents.join("MacOS");
    for dir in [app, contents.as_path(), folder.as_path()] {
        match dir.symlink_metadata() {
            Ok(metadata) if metadata.is_dir() => {}
            Err(error) if error.kind() == ErrorKind::NotFound => return Err(Problem::Missing),
            _ => return Err(Problem::Untrusted),
        }
    }
    let program = folder.join(EXECUTABLE);
    check_executable(&program)?;
    tools.check_signature(app, requirement, &["--deep"])?;
    if tools.declared(app, "CFBundleExecutable")? != EXECUTABLE {
        return Err(Problem::Untrusted);
    }
    if place == Place::Bundled {
        if tools.declared(app, "CFBundleIdentifier")? != IDENTIFIER {
            return Err(Problem::Untrusted);
        }
        tools.check_version(app)?;
    }
    Ok(program)
}

/// Verifies the included `driver` and returns it: a real executable file (no
/// symbolic link), on macOS in a real directory and accepted by `codesign`
/// against [`INCLUDED_REQUIREMENT`]. Its version needs no check: the app's
/// build pins the release.
fn verify_included(driver: &Path, tools: &Tools) -> Result<PathBuf, Problem> {
    check_executable(driver)?;
    if !cfg!(windows) {
        let folder = driver.parent().ok_or(Problem::Untrusted)?;
        if !folder
            .symlink_metadata()
            .is_ok_and(|folder| folder.is_dir())
        {
            return Err(Problem::Untrusted);
        }
        tools.check_signature(driver, INCLUDED_REQUIREMENT, &[])?;
    }
    Ok(driver.to_owned())
}

/// Refuses anything but a real file that, on Unix, may be executed.
fn check_executable(program: &Path) -> Result<(), Problem> {
    let metadata = program.symlink_metadata().map_err(|_| Problem::Untrusted)?;
    #[cfg(unix)]
    let executable = std::os::unix::fs::PermissionsExt::mode(&metadata.permissions()) & 0o111 != 0;
    #[cfg(windows)]
    let executable = true;
    if metadata.is_file() && executable {
        Ok(())
    } else {
        Err(Problem::Untrusted)
    }
}

/// Whether `version`, one to four dotted numbers, is at least [`OLDEST`].
pub(super) fn recent(version: &str) -> bool {
    let mut numbers = [0_u32; 4];
    for (index, part) in version.split('.').enumerate() {
        let digits = part.bytes().all(|byte| byte.is_ascii_digit());
        let (true, Some(number), Ok(value)) = (digits, numbers.get_mut(index), part.parse()) else {
            return false;
        };
        *number = value;
    }
    numbers >= OLDEST
}

/// A command without input, output, or a window, and without croffle's own
/// settings in its environment.
fn quiet(program: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (key, _) in std::env::vars_os() {
        if hidden(&key) {
            command.env_remove(key);
        }
    }
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, NO_WINDOW);
    command
}

/// A [`quiet`] command that is, or runs, the `cua-driver` of `place`.
fn driver_command(program: &Path, place: Place) -> std::process::Command {
    let mut command = quiet(program);
    for key in NOT_FOR_SERVE {
        command.env_remove(key);
    }
    command.envs(place.environment().iter().copied());
    command
}

/// Asks the service at `socket`, or the installed app's own, about its
/// permissions. Prompts for nothing, captures nothing, and starts no service.
/// Returns the exit status and the answer, or `None` after `limit`.
async fn permissions(
    program: &Path,
    place: Place,
    socket: Option<&Path>,
    limit: Duration,
) -> Option<(Option<i32>, Value)> {
    let mut call = Command::from(driver_command(program, place));
    call.args([
        "call",
        "check_permissions",
        r#"{"prompt":false,"probe_direct_capture":false}"#,
    ])
    .kill_on_drop(true);
    if let Some(socket) = socket {
        call.arg("--socket").arg(socket);
    }
    let output = timeout(limit, call.output()).await.ok()?.ok()?;
    let answer = serde_json::from_slice(&output.stdout).unwrap_or_default();
    Some((output.status.code(), answer))
}

/// Whether the service of `place` answered with the macOS permissions it
/// must act with.
fn is_own(answer: &Value, place: Place) -> bool {
    answer["source"]["attribution"] == place.attribution()
}

/// What [`setup`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Step {
    /// Only looks.
    Status,
    /// Also opens the app's guide if its permissions are missing or unknown.
    Driver,
}

/// Where Cua Driver stands on this Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DriverState {
    Missing,
    /// Modified or not signed by Cua.
    Invalid,
    /// Signed by Cua, but older than [`OLDEST`].
    Outdated,
    /// [`DRIVER_ENV`] is set. It is neither run nor looked at.
    Custom,
    /// Fit for use; its permissions are not known, as while its service is
    /// not running.
    Available,
    /// Its service says that a permission is missing.
    NeedsPermissions,
    /// Its service confirms both permissions, but not a successful direct capture.
    Granted,
    /// Its service confirms both permissions and a successful direct capture.
    Ready,
    /// The driver included in the desktop app is there and passes its check.
    /// It uses the permissions of croffle itself, which the app knows.
    Included,
    /// Something is at the place of the included driver but fails its check.
    Damaged,
    /// It could not be checked.
    Unknown,
}

/// Looks at the driver the desktop app's node would use, for at most
/// [`CHECK`] and [`PEEK`] together: nothing starts and nobody is prompted.
/// For the included driver that is all, whatever the `step`.
/// [`Step::Driver`] otherwise runs `cua-driver permissions grant` of a fit
/// installed app only if its permissions are missing or unknown. Cua Driver
/// guides the user and takes a test screenshot without the node waiting.
/// The state is always the one from before that. macOS only.
pub(crate) async fn setup(step: Step) -> DriverState {
    let Ok(executable) = std::env::current_exe() else {
        return DriverState::Unknown;
    };
    let custom = std::env::var_os(DRIVER_ENV);
    examine(step, custom, executable, SIGNED_APP.into(), Tools::apple()).await
}

async fn examine(
    step: Step,
    custom: Option<OsString>,
    executable: PathBuf,
    installed: PathBuf,
    tools: Tools,
) -> DriverState {
    if custom.is_some_and(|program| !program.is_empty()) {
        return DriverState::Custom;
    }
    let check = move || -> Result<(PathBuf, Place), DriverState> {
        let unknown = |_| DriverState::Unknown;
        let (app, place) = match locate_included(&executable).map_err(unknown)? {
            Some(driver) => (driver, Place::Included),
            None => locate(&executable, &installed).map_err(unknown)?,
        };
        let program = verify(&app, place, &tools).map_err(|problem| problem.state(place))?;
        if place != Place::Included {
            tools
                .check_version(&app)
                .map_err(|problem| problem.state(place))?;
        }
        Ok((program, place))
    };
    let (sender, checked) = oneshot::channel();
    // Not on the runtime, whose end would wait for a check that hangs.
    let started = thread::Builder::new().spawn(move || {
        // Nobody waits for a late answer.
        let _ = sender.send(check());
    });
    if started.is_err() {
        return DriverState::Unknown;
    }
    let (program, place) = match timeout(CHECK, checked).await {
        Ok(Ok(Ok(found))) => found,
        Ok(Ok(Err(state))) => return state,
        Ok(Err(_)) | Err(_) => return DriverState::Unknown,
    };
    match place {
        Place::Included => return DriverState::Included,
        // Its service is private to a running node and asks by itself, while
        // `permissions grant` would open the app in `/Applications`.
        Place::Bundled => return DriverState::Available,
        Place::Installed => {}
    }
    let state = match permissions(&program, place, None, PEEK).await {
        Some((Some(TEMPFAIL), _)) => DriverState::NeedsPermissions,
        Some((Some(0), answer)) if is_own(&answer, place) => granted(&answer),
        _ => DriverState::Available,
    };
    if step == Step::Driver
        && matches!(
            state,
            DriverState::Available | DriverState::NeedsPermissions
        )
        && grant(&program).is_err()
    {
        return DriverState::Unknown;
    }
    state
}

/// What the service's own answer says. macOS can refuse captures although
/// both permissions are on, so only a recorded capture makes it ready.
fn granted(answer: &Value) -> DriverState {
    let both = [&answer["accessibility"], &answer["screen_recording"]];
    if both.iter().any(|permission| **permission == false) {
        DriverState::NeedsPermissions
    } else if !both.iter().all(|permission| **permission == true) {
        DriverState::Available
    } else if answer["direct_capture_verification"].is_object()
        && answer["direct_capture_verification_error"].is_null()
    {
        DriverState::Ready
    } else {
        DriverState::Granted
    }
}

/// Starts the installed app's own guide to its permissions, which outlives
/// the node.
fn grant(program: &Path) -> io::Result<()> {
    let mut command = driver_command(program, Place::Installed);
    command.args(["permissions", "grant"]);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn().map(drop)
}

/// The verified app beside `croffle`, or the driver included in the desktop
/// app, and its service process.
#[derive(Debug)]
pub struct App {
    /// What is verified: the app, or the included executable itself.
    bundle: PathBuf,
    place: Place,
    program: PathBuf,
    /// This run's private directory, there only while the service runs.
    #[cfg(unix)]
    dir: PathBuf,
    /// The service's socket, or its named pipe on Windows.
    socket: PathBuf,
    tools: Tools,
    service: Mutex<Service>,
}

#[derive(Debug)]
struct Service {
    running: Option<Running>,
    /// The app was verified and needs no check before its next start.
    checked: bool,
}

#[derive(Debug)]
struct Running {
    /// `cua-driver serve`, leading a process group that also holds the
    /// process it relaunches itself as.
    child: Box<dyn ChildWrapper>,
    /// Ends the service once its stdin is closed (see [`GUARD`]).
    #[cfg(unix)]
    guard: Child,
    /// The service answered with the permissions it must act with.
    confirmed: bool,
    /// The service was told to stop.
    stopping: bool,
}

impl Running {
    /// Whether the service and its guard run and were not told to stop.
    fn alive(&mut self) -> bool {
        #[cfg(unix)]
        let guarded = matches!(self.guard.try_wait(), Ok(None));
        // The job object needs no process.
        #[cfg(windows)]
        let guarded = true;
        !self.stopping && guarded && matches!(self.child.try_wait(), Ok(None))
    }
}

/// What the service answers.
enum Answer {
    /// Nothing: it is not up.
    Down,
    /// It lacks a permission that the user has to grant.
    Waiting,
    /// It is ready, with the permissions it must act with.
    Own,
    /// It is ready, with the permissions of another program.
    Other,
}

impl App {
    /// The socket of the app's service.
    pub(super) fn socket(&self) -> &Path {
        &self.socket
    }

    /// Whether this is the driver included in the desktop app.
    pub(super) fn is_included(&self) -> bool {
        self.place == Place::Included
    }

    /// What the environment of its processes adds to the node's.
    pub(super) fn environment(&self) -> &'static [(&'static str, &'static str)] {
        self.place.environment()
    }

    /// Makes sure the service runs, with its permissions granted, before
    /// a tool call. The caller may drop this at any point: a start that takes
    /// too long goes on with the next call.
    pub(super) async fn ready(&self) -> Result<(), &'static str> {
        if self.start().await? {
            Ok(())
        } else {
            Err(self.place.needs_permissions())
        }
    }

    /// Starts the service unless it runs, and returns whether its macOS
    /// permissions are granted; an included driver without them is stopped
    /// again. The driver is verified before every start; only the first of a
    /// bundled app follows the check in [`find`].
    pub async fn start(&self) -> Result<bool, &'static str> {
        let mut service = self.service.lock().await;
        let service = &mut *service;
        // A long run may lose its socket to a cleanup of old temporary files.
        // Looking at a Windows pipe would connect to it.
        let usable = service.running.as_mut().is_some_and(|running| {
            running.alive() && (!running.confirmed || cfg!(windows) || self.socket.exists())
        });
        if !usable {
            self.end(&mut service.running).await;
            if !std::mem::take(&mut service.checked) {
                let (bundle, place) = (self.bundle.clone(), self.place);
                let tools = self.tools.clone();
                tokio::task::spawn_blocking(move || verify(&bundle, place, &tools))
                    .await
                    .unwrap_or(Err(Problem::Unchecked))
                    .map_err(|problem| problem.text(place))?;
            }
        }
        let running = match &mut service.running {
            Some(running) => running,
            none => none.insert(self.launch().ok_or(self.place.not_started())?),
        };
        if running.confirmed {
            return Ok(true);
        }
        let deadline = Instant::now() + START;
        let problem = loop {
            match self.ask().await {
                Answer::Own => {
                    running.confirmed = true;
                    return Ok(true);
                }
                // It would never see a permission granted from now on.
                Answer::Waiting if self.is_included() => {
                    self.end(&mut service.running).await;
                    return Ok(false);
                }
                Answer::Waiting => return Ok(false),
                Answer::Other => break self.place.not_attributed(),
                Answer::Down => {}
            }
            if !running.alive() || Instant::now() >= deadline {
                break self.place.not_started();
            }
            sleep(POLL).await;
        };
        self.end(&mut service.running).await;
        Err(problem)
    }

    /// Stops the service, if it runs.
    pub async fn stop(&self) {
        self.end(&mut self.service.lock().await.running).await;
    }

    /// Starts the service and what ends it with the node.
    fn launch(&self) -> Option<Running> {
        // If the service then fails to start, dropping this cleans up.
        #[cfg(unix)]
        let guard = self.guard()?;
        let mut serve = driver_command(&self.program, self.place);
        serve.arg("serve");
        if self.is_included() {
            serve.arg("--embedded");
        }
        serve.arg("--socket").arg(&self.socket);
        let mut serve = CommandWrap::from(Command::from(serve));
        #[cfg(unix)]
        serve.wrap(process_wrap::tokio::ProcessGroup::leader());
        #[cfg(windows)]
        {
            use process_wrap::tokio::{CreationFlags, JobObject, KillOnDrop};
            // The job sets the flags anew and keeps only these.
            serve.wrap(CreationFlags(NO_WINDOW));
            serve.wrap(JobObject);
            // Windows closes the job, and so ends the service, also when the
            // node is killed.
            serve.wrap(KillOnDrop);
        }
        Some(Running {
            child: serve.spawn().ok()?,
            #[cfg(unix)]
            guard,
            confirmed: false,
            stopping: false,
        })
    }

    /// Creates the private directory and starts the guard.
    #[cfg(unix)]
    fn guard(&self) -> Option<Child> {
        let mut dir = std::fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
        // This fails if anything has that name.
        dir.create(&self.dir).ok()?;
        let mut guard = Command::from(driver_command(Path::new("/bin/sh"), self.place));
        guard
            .args(["-c", GUARD, "sh"])
            .args([&self.program, &self.socket, &self.dir])
            .stdin(Stdio::piped())
            // Ctrl-C and a closed terminal must reach only the node.
            .process_group(0);
        let guard = guard.spawn();
        if guard.is_err() {
            let _ = std::fs::remove_dir(&self.dir);
        }
        guard.ok()
    }

    /// Ends the service through its guard, or, if it does not go or on
    /// Windows, by killing its process group or job. May be dropped and
    /// called again at any point.
    async fn end(&self, running: &mut Option<Running>) {
        let Some(service) = running else {
            return;
        };
        service.stopping = true;
        #[cfg(unix)]
        drop(service.guard.stdin.take());
        #[cfg(windows)]
        let _ = service.child.start_kill();
        if timeout(STOP, service.child.wait()).await.is_err() {
            let _ = service.child.start_kill();
            let _ = timeout(REAP, service.child.wait()).await;
        }
        #[cfg(unix)]
        {
            let _ = timeout(STOP, service.guard.wait()).await;
            // Usually gone already; the guard itself may have been killed.
            let _ = std::fs::remove_dir_all(&self.dir);
        }
        *running = None;
    }

    /// Asks the service about its permissions, without any prompt. Until
    /// they are granted, that of an app refuses every call with [`TEMPFAIL`];
    /// an embedded one answers which are missing. Windows has none to ask
    /// about: there `check_permissions` names neither them nor whose they
    /// are, refuses the arguments used here, and starts PowerShell.
    async fn ask(&self) -> Answer {
        if cfg!(windows) {
            return if self.is_up().await {
                Answer::Own
            } else {
                Answer::Down
            };
        }
        match permissions(&self.program, self.place, Some(&self.socket), ASK).await {
            Some((Some(0), answer)) if !is_own(&answer, self.place) => Answer::Other,
            Some((Some(0), answer))
                if self.is_included()
                    && !(answer["accessibility"] == true && answer["screen_recording"] == true) =>
            {
                Answer::Waiting
            }
            Some((Some(0), _)) => Answer::Own,
            Some((Some(TEMPFAIL), _)) => Answer::Waiting,
            _ => Answer::Down,
        }
    }

    /// Whether the service answers at all.
    async fn is_up(&self) -> bool {
        let mut status = Command::from(driver_command(&self.program, self.place));
        status
            .args(["status", "--socket"])
            .arg(&self.socket)
            .kill_on_drop(true);
        matches!(timeout(ASK, status.status()).await, Ok(Ok(status)) if status.success())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::super::cua::Computer;
    use super::*;
    use crate::wire::SCREEN;

    const OWN: &str = r#"{"source":{"attribution":"driver-daemon"}}"#;
    /// The included driver's answer once croffle has both permissions.
    const HOST: &str =
        r#"{"accessibility":true,"screen_recording":true,"source":{"attribution":"host"}}"#;

    /// What a fake driver does once `$dir` names its bundle directory.
    const DRIVER: &str = r#"printf '%s\n' "$1" >> "$dir/commands"
env > "$dir/$1.env"
for socket; do :; done
case "$1" in
  serve)
    printf '%s\n' "$*" "$DO_NOT_TRACK" "${CUA_DRIVER_EMBEDDED-unset}" > "$dir/serve"
    : > "$socket"
    while [ -e "$socket" ]; do sleep 0.05; done
    printf 'ended\n' >> "$dir/commands";;
  call)
    [ -e "$socket" ] || exit 1
    cat "$dir/answer"
    exit "$(cat "$dir/answer.status")";;
  mcp) printf '%s\n' "$*" > "$dir/mcp";;
  stop) rm -f "$socket";;
esac"#;

    /// A bundle directory: `croffle`, a fake `CuaDriver.app`, and fake
    /// `codesign` and `plutil` scripts. `codesign` logs its arguments and
    /// exits with the status in the file `codesign.status`; `plutil` logs its
    /// arguments and prints the file named by the key. The fake driver logs
    /// each command and its environment; `serve` runs while its socket file
    /// exists, `call` answers with the files `answer` and `answer.status`,
    /// and `stop` removes the socket file.
    struct Bundle {
        dir: tempfile::TempDir,
    }

    impl Bundle {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("temporary directory");
            let bundle = Self { dir };
            std::fs::create_dir_all(bundle.app().join("Contents/MacOS")).expect("bundle");
            bundle.script(
                "codesign",
                "printf '%s\\n' \"$@\" >> \"$dir/codesign.args\"\nexit \"$(cat \"$dir/codesign.status\")\"",
            );
            bundle.script(
                "plutil",
                "printf '%s\\n' \"$@\" >> \"$dir/plutil.args\"\ncat \"$dir/$2\"",
            );
            bundle.script(
                "CuaDriver.app/Contents/MacOS/cua-driver",
                &format!("dir=\"$dir/../../..\"\n{DRIVER}"),
            );
            for (name, text) in [
                ("croffle", ""),
                ("codesign.status", "0"),
                ("CFBundleExecutable", "cua-driver\n"),
                ("CFBundleIdentifier", "com.trycua.driver\n"),
                ("CFBundleShortVersionString", "0.78.0\n"),
                ("answer", OWN),
                ("answer.status", "0"),
            ] {
                bundle.write(name, text);
            }
            bundle
        }

        /// The same with the desktop app's node, `Contents/MacOS/croffle-node`,
        /// and the driver included in the app.
        fn desktop() -> Self {
            let bundle = Self::new();
            for folder in ["Contents/MacOS", "Contents/Helpers"] {
                std::fs::create_dir_all(bundle.path(folder)).expect("folder");
            }
            bundle.write("Contents/MacOS/croffle-node", "");
            bundle.script(
                "Contents/Helpers/cua-driver",
                &format!("dir=\"$dir/../..\"\n{DRIVER}"),
            );
            bundle.write("answer", HOST);
            bundle
        }

        fn node(&self) -> PathBuf {
            self.path("Contents/MacOS/croffle-node")
        }

        /// The included driver as the desktop app's node finds it.
        fn included(&self) -> Option<Result<Found, &'static str>> {
            choose_included(&self.node(), self.tools())
        }

        fn included_app(&self) -> Arc<App> {
            let (_, app) = self.included().expect("there").expect("verified");
            app.expect("with its service")
        }

        fn path(&self, name: &str) -> PathBuf {
            // As the node sees it: temporary directories are links on macOS.
            self.dir.path().canonicalize().expect("path").join(name)
        }

        fn app(&self) -> PathBuf {
            self.path("CuaDriver.app")
        }

        fn write(&self, name: &str, text: &str) {
            std::fs::write(self.path(name), text).expect("write");
        }

        fn read(&self, name: &str) -> String {
            std::fs::read_to_string(self.path(name)).unwrap_or_default()
        }

        fn script(&self, name: &str, body: &str) {
            let path = self.path(name);
            std::fs::write(
                &path,
                format!("#!/bin/sh\ndir=\"$(dirname \"$0\")\"\n{body}\n"),
            )
            .expect("script");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).expect("chmod");
        }

        fn tools(&self) -> Tools {
            Tools {
                codesign: self.path("codesign"),
                plutil: self.path("plutil"),
            }
        }

        fn verify(&self, place: Place) -> Result<PathBuf, &'static str> {
            verify(&self.app(), place, &self.tools()).map_err(|problem| problem.text(place))
        }

        /// What a node without a bundled app says about this one, installed.
        async fn setup(&self, step: Step, custom: Option<&str>) -> DriverState {
            let node = tempfile::tempdir().expect("temporary directory");
            let executable = node.path().join("croffle");
            std::fs::write(&executable, "").expect("write");
            let custom = custom.map(OsString::from);
            examine(step, custom, executable, self.app(), self.tools()).await
        }

        /// Makes the fake driver a service that is already running, or none,
        /// and logs each whole command.
        fn installed_driver(&self) {
            self.script(
                "CuaDriver.app/Contents/MacOS/cua-driver",
                r#"dir="$dir/../../.."
printf '%s\n' "$*" >> "$dir/commands"
[ "$1" = call ] || exit 0
# Make an unexpected guide spawn fail synchronously, rather than race its log.
if [ -e "$dir/no-guide" ]; then chmod -x "$0" || exit 1; fi
cat "$dir/answer"
exit "$(cat "$dir/answer.status")""#,
            );
        }

        /// What a node started as `executable` uses, with `installed` as the
        /// app in `/Applications`.
        fn choose(
            &self,
            executable: &Path,
            installed: &Path,
        ) -> Result<(PathBuf, Option<Arc<App>>), &'static str> {
            choose(executable, installed, self.tools())
        }

        /// How often the fake driver logged `name`.
        fn count(&self, name: &str) -> usize {
            let commands = self.read("commands");
            commands.lines().filter(|line| *line == name).count()
        }

        fn bundled(&self) -> Arc<App> {
            let (_, app) = self
                .choose(&self.path("croffle"), Path::new("/nonexistent"))
                .expect("verified");
            app.expect("bundled")
        }
    }

    #[test]
    fn the_app_beside_the_real_executable_wins() {
        let bundle = Bundle::new();
        let elsewhere = Bundle::new();
        let link = elsewhere.path("linked-node");
        symlink(bundle.path("croffle"), &link).expect("symlink");
        for executable in [bundle.path("croffle"), link] {
            let (program, app) = bundle
                .choose(&executable, &elsewhere.app())
                .expect("verified");
            assert_eq!(program, bundle.app().join("Contents/MacOS/cua-driver"));
            assert!(app.is_some());
        }
    }

    #[test]
    fn the_installed_app_is_used_only_without_a_bundled_one() {
        let installed = Bundle::new();
        let node = tempfile::tempdir().expect("temporary directory");
        let executable = node.path().join("croffle");
        std::fs::write(&executable, "").expect("write");
        // Installed apps keep their checks: no version is asked for.
        installed.write("CFBundleShortVersionString", "0.1\n");
        let (program, app) = installed
            .choose(&executable, &installed.app())
            .expect("verified");
        assert_eq!(program, installed.app().join("Contents/MacOS/cua-driver"));
        assert!(app.is_none());
        assert_eq!(
            installed
                .choose(&executable, &installed.path("Nothing.app"))
                .map(|_| ()),
            Err(INSTALLED_MISSING)
        );
    }

    /// A valid installed app never stands in for a broken bundled one.
    #[test]
    fn a_broken_bundled_app_fails_closed() {
        let installed = Bundle::new();
        let refused = |bundle: &Bundle| {
            bundle
                .choose(&bundle.path("croffle"), &installed.app())
                .map(|_| ())
        };
        let bundle = Bundle::new();
        bundle.write("codesign.status", "1");
        assert_eq!(refused(&bundle), Err(BUNDLED_UNTRUSTED));

        for target in [installed.app(), installed.path("Nothing.app")] {
            let bundle = Bundle::new();
            std::fs::remove_dir_all(bundle.app()).expect("remove");
            symlink(target, bundle.app()).expect("symlink");
            assert_eq!(refused(&bundle), Err(BUNDLED_UNTRUSTED), "linked app");
        }

        let bundle = Bundle::new();
        std::fs::remove_dir_all(bundle.app().join("Contents")).expect("remove");
        assert_eq!(refused(&bundle), Err(BUNDLED_UNTRUSTED), "empty app");
    }

    #[test]
    fn a_bundled_app_declares_its_identifier_and_a_recent_version() {
        let bundle = Bundle::new();
        for version in ["0.77.9", "0.78.0-rc1", "0.78.0.0.0", "+1", "1..0", "", "v1"] {
            bundle.write("CFBundleShortVersionString", version);
            assert_eq!(
                bundle.verify(Place::Bundled),
                Err(BUNDLED_OLD),
                "{version:?}"
            );
        }
        for version in ["0.78", "0.78.0.1", "0.100.0", "1"] {
            bundle.write("CFBundleShortVersionString", version);
            assert!(bundle.verify(Place::Bundled).is_ok(), "{version:?}");
        }
        bundle.write("CFBundleIdentifier", "com.trycua.driver.local\n");
        assert_eq!(bundle.verify(Place::Bundled), Err(BUNDLED_UNTRUSTED));
    }

    #[test]
    fn a_signed_app_yields_its_declared_executable() {
        let bundle = Bundle::new();
        let app = bundle.app();
        assert_eq!(
            bundle.verify(Place::Installed),
            Ok(app.join("Contents/MacOS/cua-driver"))
        );
        assert_eq!(
            bundle.read("codesign.args").lines().collect::<Vec<_>>(),
            [
                "--verify",
                "--deep",
                "--strict",
                "-R",
                r#"=anchor apple generic and identifier "com.trycua.driver" and certificate leaf[subject.OU] = "YCK386LBJ7""#,
                app.to_str().expect("UTF-8"),
            ]
        );
        // The bundled app needs a Developer ID signature as well.
        let bundled = Bundle::new();
        assert!(bundled.verify(Place::Bundled).is_ok());
        assert_eq!(
            bundled.read("codesign.args").lines().nth(4),
            Some(
                r#"=anchor apple generic and identifier "com.trycua.driver" and certificate 1[field.1.2.840.113635.100.6.2.6] and certificate leaf[field.1.2.840.113635.100.6.1.13] and certificate leaf[subject.OU] = "YCK386LBJ7""#
            )
        );
        assert_eq!(
            bundle.read("plutil.args").lines().collect::<Vec<_>>(),
            [
                "-extract",
                "CFBundleExecutable",
                "raw",
                "-o",
                "-",
                app.join("Contents/Info.plist").to_str().expect("UTF-8"),
            ]
        );
    }

    #[test]
    fn a_rejected_signature_fails_closed() {
        let bundle = Bundle::new();
        bundle.write("codesign.status", "1");
        assert_eq!(bundle.verify(Place::Installed), Err(INSTALLED_UNTRUSTED));
        assert!(
            !bundle.path("plutil.args").exists(),
            "checked after the signature"
        );
    }

    #[test]
    fn the_declared_executable_must_be_the_one_that_runs() {
        let bundle = Bundle::new();
        for name in ["other\n", "cua-driver2\n", "", "cua-driver\n\n"] {
            bundle.write("CFBundleExecutable", name);
            assert_eq!(
                bundle.verify(Place::Installed),
                Err(INSTALLED_UNTRUSTED),
                "{name:?}"
            );
        }
        bundle.write("CFBundleExecutable", "cua-driver");
        assert!(bundle.verify(Place::Installed).is_ok());
    }

    #[test]
    fn links_and_non_executables_are_refused() {
        let bundle = Bundle::new();
        let program = bundle.app().join("Contents/MacOS/cua-driver");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        assert_eq!(bundle.verify(Place::Bundled), Err(BUNDLED_UNTRUSTED));
        std::fs::remove_file(&program).expect("remove");
        assert_eq!(
            bundle.verify(Place::Bundled),
            Err(BUNDLED_UNTRUSTED),
            "missing executable"
        );
        bundle.script("elsewhere", "");
        symlink(bundle.path("elsewhere"), &program).expect("symlink");
        assert_eq!(
            bundle.verify(Place::Bundled),
            Err(BUNDLED_UNTRUSTED),
            "linked executable"
        );
        for name in ["Contents/MacOS", "Contents"] {
            let bundle = Bundle::new();
            let dir = bundle.app().join(name);
            std::fs::rename(&dir, bundle.path("moved")).expect("rename");
            symlink(bundle.path("moved"), &dir).expect("symlink");
            assert_eq!(
                bundle.verify(Place::Bundled),
                Err(BUNDLED_UNTRUSTED),
                "linked {name}"
            );
            assert!(!bundle.path("codesign.args").exists());
        }
        assert!(
            !bundle.path("codesign.args").exists(),
            "refused before codesign"
        );
    }

    #[test]
    fn an_unrunnable_check_fails_closed() {
        for tool in ["codesign", "plutil"] {
            let bundle = Bundle::new();
            std::fs::remove_file(bundle.path(tool)).expect("remove");
            assert_eq!(bundle.verify(Place::Installed), Err(INSTALLED_UNCHECKED));
            assert_eq!(bundle.verify(Place::Bundled), Err(BUNDLED_UNCHECKED));
        }
    }

    const CALL: &str = r#"call check_permissions {"prompt":false,"probe_direct_capture":false}"#;

    #[tokio::test]
    async fn setup_tells_only_what_the_running_service_confirmed() {
        let own = |rest: &str| format!(r#"{{"source":{{"attribution":"driver-daemon"}}{rest}}}"#);
        let both = r#","accessibility":true,"screen_recording":true"#;
        let captured = r#","direct_capture_verification":{"source":"grant"}"#;
        for (status, answer, state) in [
            ("0", own(&format!("{both}{captured}")), DriverState::Ready),
            // Granted, but macOS may still refuse the capture itself.
            ("0", own(both), DriverState::Granted),
            (
                "0",
                own(&format!(
                    r#"{both}{captured},"direct_capture_verification_error":{{"code":"x"}}"#
                )),
                DriverState::Granted,
            ),
            (
                "0",
                own(&format!(
                    r#","accessibility":true,"screen_recording":false{captured}"#
                )),
                DriverState::NeedsPermissions,
            ),
            (
                "0",
                own(r#","accessibility":false,"screen_recording":true"#),
                DriverState::NeedsPermissions,
            ),
            ("75", String::new(), DriverState::NeedsPermissions),
            // Another program's permissions, no service, and nonsense.
            (
                "0",
                format!(r#"{{"source":{{"attribution":"caller"}}{both}{captured}}}"#),
                DriverState::Available,
            ),
            ("0", own(""), DriverState::Available),
            ("1", String::new(), DriverState::Available),
            ("0", "not JSON".to_owned(), DriverState::Available),
        ] {
            let bundle = Bundle::new();
            bundle.installed_driver();
            bundle.write("answer", &answer);
            bundle.write("answer.status", status);
            assert_eq!(bundle.setup(Step::Status, None).await, state, "{answer}");
            assert_eq!(bundle.read("commands").trim_end(), CALL, "{answer}");
            if matches!(state, DriverState::Granted | DriverState::Ready) {
                bundle.write("no-guide", "");
                assert_eq!(bundle.setup(Step::Driver, None).await, state, "{answer}");
                assert_eq!(bundle.read("commands"), format!("{CALL}\n{CALL}\n"));
            }
        }
    }

    #[tokio::test]
    async fn setup_runs_no_unfit_or_custom_driver() {
        let unsigned = Bundle::new();
        unsigned.write("codesign.status", "1");
        let old = Bundle::new();
        old.write("CFBundleShortVersionString", "0.28.1\n");
        let missing = Bundle::new();
        std::fs::remove_dir_all(missing.app()).expect("remove");
        let unchecked = Bundle::new();
        std::fs::remove_file(unchecked.path("codesign")).expect("remove");
        for (bundle, custom, state) in [
            (&unsigned, None, DriverState::Invalid),
            (&old, None, DriverState::Outdated),
            (&missing, None, DriverState::Missing),
            (&unchecked, None, DriverState::Unknown),
            (&missing, Some("/opt/cua-driver"), DriverState::Custom),
            // An empty setting counts as none, as when the node starts.
            (&missing, Some(""), DriverState::Missing),
        ] {
            for step in [Step::Status, Step::Driver] {
                assert_eq!(bundle.setup(step, custom).await, state);
            }
            assert_eq!(bundle.read("commands"), "", "{state:?}");
        }
    }

    #[tokio::test]
    async fn setup_opens_the_guide_for_missing_or_unconfirmed_permissions() {
        for (status, state) in [
            ("75", DriverState::NeedsPermissions),
            ("1", DriverState::Available),
        ] {
            let bundle = Bundle::new();
            bundle.installed_driver();
            bundle.write("answer.status", status);
            assert_eq!(bundle.setup(Step::Driver, None).await, state);
            let expected = format!("{CALL}\npermissions grant\n");
            timeout(STOP, async {
                while bundle.read("commands") != expected {
                    sleep(POLL).await;
                }
            })
            .await
            .expect("the guide starts");
        }
    }

    /// `permissions grant` would open the app in `/Applications` instead.
    #[tokio::test]
    async fn setup_never_runs_a_bundled_app() {
        let bundle = Bundle::new();
        let installed = Bundle::new();
        let state = examine(
            Step::Driver,
            None,
            bundle.path("croffle"),
            installed.app(),
            bundle.tools(),
        )
        .await;
        assert_eq!(state, DriverState::Available);
        assert_eq!(bundle.read("commands") + &installed.read("commands"), "");
    }

    #[test]
    fn every_run_has_its_own_short_directory() {
        let temp = Path::new("/var/folders/ab/cdefghijklmnopqrstuvwxyz0123456789/T/");
        let dir = private_dir(temp);
        assert!(dir.starts_with(temp), "{dir:?}");
        assert_ne!(dir, private_dir(temp));
        for unfit in [format!("/{}", "t".repeat(80)), "relative".to_owned()] {
            let dir = private_dir(Path::new(&unfit));
            assert_eq!(dir.parent(), Some(Path::new("/tmp")));
            assert!(dir.join(SOCKET).as_os_str().len() <= MAX_SOCKET);
        }
    }

    #[tokio::test]
    async fn the_service_starts_once_and_stops_with_the_node() {
        let bundle = Bundle::new();
        let app = bundle.bundled();
        assert_eq!(app.ready().await, Ok(()));
        assert_eq!(app.ready().await, Ok(()));
        let mode = app.dir.metadata().expect("directory").permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        // Never embedded: the service would use the terminal's permissions.
        assert_eq!(
            bundle.read("serve"),
            format!("serve --socket {}\n1\nunset\n", app.socket().display())
        );
        app.stop().await;
        assert!(!app.dir.exists());
        assert_eq!((bundle.count("serve"), bundle.count("ended")), (1, 1));
    }

    /// A killed node closes the guard's pipe just as a dropped [`App`] does.
    #[tokio::test]
    async fn the_service_ends_when_the_node_is_gone() {
        let bundle = Bundle::new();
        let app = bundle.bundled();
        assert_eq!(app.ready().await, Ok(()));
        let dir = app.dir.clone();
        drop(app);
        timeout(STOP, async {
            while dir.exists() || bundle.count("ended") == 0 {
                sleep(POLL).await;
            }
        })
        .await
        .expect("the guard ends the service and removes its directory");
    }

    #[tokio::test]
    async fn nodes_never_touch_the_service_of_another() {
        let bundle = Bundle::new();
        let (one, other) = (bundle.bundled(), bundle.bundled());
        assert_eq!(one.ready().await, Ok(()));
        assert_eq!(other.ready().await, Ok(()));
        one.stop().await;
        assert!(other.socket().exists());
        assert_eq!(other.ready().await, Ok(()));
        assert_eq!((bundle.count("serve"), bundle.count("ended")), (2, 1));
        other.stop().await;
    }

    #[tokio::test]
    async fn a_directory_that_is_already_there_is_refused() {
        let bundle = Bundle::new();
        let app = bundle.bundled();
        std::fs::create_dir(&app.dir).expect("directory");
        std::fs::write(app.socket(), "").expect("socket");
        let refused = app.ready().await;
        let untouched = app.socket().exists();
        std::fs::remove_dir_all(&app.dir).expect("remove");
        assert_eq!(refused, Err(NOT_STARTED));
        assert!(untouched);
        assert_eq!(bundle.read("commands"), "", "nothing ran");
    }

    #[tokio::test]
    async fn tool_calls_wait_for_the_permissions() {
        let bundle = Bundle::new();
        bundle.write("answer.status", "75");
        let app = bundle.bundled();
        assert_eq!(app.start().await, Ok(false));
        assert_eq!(app.ready().await, Err(NEEDS_PERMISSIONS));
        bundle.write("answer.status", "0");
        assert_eq!(app.ready().await, Ok(()));
        app.stop().await;
    }

    #[tokio::test]
    async fn a_service_with_other_permissions_is_stopped() {
        for answer in [r#"{"source":{"attribution":"caller"}}"#, "{}", "not JSON"] {
            let bundle = Bundle::new();
            bundle.write("answer", answer);
            let app = bundle.bundled();
            assert_eq!(app.ready().await, Err(NOT_ITS_OWN), "{answer}");
            assert_eq!(bundle.count("ended"), 1, "stopped");
        }
    }

    #[test]
    fn only_the_desktop_apps_node_uses_the_included_driver() {
        let bundle = Bundle::desktop();
        let driver = bundle.path("Contents/Helpers/cua-driver");
        let link = bundle.path("linked-node");
        symlink(bundle.node(), &link).expect("symlink");
        for executable in [bundle.node(), link] {
            let (program, app) = choose_included(&executable, bundle.tools())
                .expect("there")
                .expect("verified");
            assert_eq!(program, driver);
            assert!(app.is_some_and(|app| app.is_included()));
        }
        assert_eq!(
            bundle.read("codesign.args").lines().collect::<Vec<_>>()[..5],
            [
                "--verify",
                "--strict",
                "-R",
                r#"=anchor apple generic and identifier "cua-driver" and certificate 1[field.1.2.840.113635.100.6.2.6] and certificate leaf[field.1.2.840.113635.100.6.1.13] and certificate leaf[subject.OU] = "YCK386LBJ7""#,
                driver.to_str().expect("UTF-8"),
            ]
        );
        // `croffle run --computer-use` keeps to the apps.
        let (program, app) = bundle
            .choose(&bundle.node(), &bundle.app())
            .expect("verified");
        assert_eq!(program, bundle.app().join("Contents/MacOS/cua-driver"));
        assert!(app.is_none());

        std::fs::remove_file(driver).expect("remove");
        assert!(bundle.included().is_none());
    }

    /// Whatever is at the included driver's place is never passed over.
    #[tokio::test]
    async fn an_unfit_included_driver_fails_closed() {
        type Harm = fn(&Bundle);
        let damaged: [(&str, Harm); 5] = [
            ("signature", |bundle| bundle.write("codesign.status", "1")),
            ("not executable", |bundle| {
                let driver = bundle.path("Contents/Helpers/cua-driver");
                std::fs::set_permissions(driver, std::fs::Permissions::from_mode(0o600))
                    .expect("chmod");
            }),
            ("directory", |bundle| {
                let driver = bundle.path("Contents/Helpers/cua-driver");
                std::fs::remove_file(&driver).expect("remove");
                std::fs::create_dir(driver).expect("directory");
            }),
            ("dangling link", |bundle| {
                let driver = bundle.path("Contents/Helpers/cua-driver");
                std::fs::remove_file(&driver).expect("remove");
                symlink("/nonexistent", driver).expect("symlink");
            }),
            ("linked folder", |bundle| {
                let folder = bundle.path("Contents/Helpers");
                std::fs::rename(&folder, bundle.path("moved")).expect("rename");
                symlink(bundle.path("moved"), folder).expect("symlink");
            }),
        ];
        let unchecked: (&str, Harm) = ("no codesign", |bundle| {
            std::fs::remove_file(bundle.path("codesign")).expect("remove");
        });
        let cases = damaged
            .map(|case| (case, INCLUDED_DAMAGED, DriverState::Damaged))
            .into_iter()
            .chain([(unchecked, INCLUDED_UNCHECKED, DriverState::Unknown)]);
        for ((name, harm), problem, state) in cases {
            let bundle = Bundle::desktop();
            harm(&bundle);
            let found = bundle.included().map(|found| found.map(|_| ()));
            assert_eq!(found, Some(Err(problem)), "{name}");
            let computer = Computer::new(SCREEN, None)
                .or_signed(|| bundle.included(), || panic!("another driver was tried"));
            assert!(computer.driver().is_none(), "{name}");
            assert_eq!(computer.to_string(), format!("computer use off: {problem}"));
            for step in [Step::Status, Step::Driver] {
                let found = examine(step, None, bundle.node(), bundle.app(), bundle.tools());
                assert_eq!(found.await, state, "{name}");
            }
            assert_eq!(bundle.read("commands"), "", "{name}");
        }
    }

    #[tokio::test]
    async fn setup_only_looks_at_the_included_driver() {
        let bundle = Bundle::desktop();
        for step in [Step::Status, Step::Driver] {
            for (custom, state) in [
                (None, DriverState::Included),
                (Some("/opt/cua-driver"), DriverState::Custom),
            ] {
                let custom = custom.map(OsString::from);
                let found = examine(step, custom, bundle.node(), bundle.app(), bundle.tools());
                assert_eq!(found.await, state);
            }
        }
        assert_eq!(bundle.read("commands"), "");
        for (state, name) in [
            (DriverState::Included, "\"included\""),
            (DriverState::Damaged, "\"damaged\""),
        ] {
            assert_eq!(serde_json::to_string(&state).expect("JSON"), name);
        }
    }

    #[tokio::test]
    async fn the_included_driver_runs_embedded() {
        let bundle = Bundle::desktop();
        let computer =
            Computer::new(SCREEN, None).or_signed(|| bundle.included(), || panic!("not needed"));
        let program = bundle.path("Contents/Helpers/cua-driver");
        assert_eq!(
            computer.to_string(),
            format!(
                "computer use on: the Cua Driver included in croffle {program:?}; the AI gets \
                 the computer tools only while the app grants this node screen"
            )
        );
        let app = computer.app().expect("its service");
        assert_eq!(bundle.read("commands"), "", "nothing starts by itself");

        let driver = computer.driver().expect("on");
        assert_eq!(
            driver.call("press_key", serde_json::json!({})).await,
            Err("computer use backend closed the session")
        );
        let socket = app.socket().display().to_string();
        assert_eq!(
            bundle.read("serve"),
            format!("serve --embedded --socket {socket}\n1\n1\n")
        );
        assert_eq!(
            bundle.read("mcp"),
            format!("mcp --text-only --embedded --socket {socket}\n")
        );
        app.stop().await;
        assert!(!app.dir.exists());
        assert_eq!((bundle.count("serve"), bundle.count("ended")), (1, 1));
        for command in ["serve", "call", "mcp", "stop"] {
            let environment = bundle.read(&format!("{command}.env"));
            for entry in [
                "CUA_DRIVER_EMBEDDED=1",
                "DO_NOT_TRACK=1",
                "CUA_DRIVER_RS_UPDATE_CHECK=false",
            ] {
                assert!(
                    environment.lines().any(|line| line == entry),
                    "{command} without {entry}"
                );
            }
        }
    }

    #[tokio::test]
    async fn the_included_service_ends_when_the_node_is_gone() {
        let bundle = Bundle::desktop();
        let app = bundle.included_app();
        assert_eq!(app.ready().await, Ok(()));
        let dir = app.dir.clone();
        drop(app);
        timeout(STOP, async {
            while dir.exists() || bundle.count("ended") == 0 {
                sleep(POLL).await;
            }
        })
        .await
        .expect("the guard ends the service and removes its directory");
    }

    /// macOS would never tell the running service about a new permission.
    #[tokio::test]
    async fn a_missing_permission_stops_the_included_service() {
        let bundle = Bundle::desktop();
        let app = bundle.included_app();
        let refusals = [
            r#""accessibility":false,"screen_recording":true,"#,
            r#""accessibility":true,"screen_recording":false,"#,
            r#""accessibility":true,"#,
        ];
        for (starts, missing) in refusals.iter().enumerate() {
            bundle.write(
                "answer",
                &format!(r#"{{{missing}"source":{{"attribution":"host"}}}}"#),
            );
            assert_eq!(app.ready().await, Err(CROFFLE_NEEDS_PERMISSIONS));
            assert!(!app.dir.exists());
            assert_eq!(
                (bundle.count("serve"), bundle.count("ended")),
                (starts + 1, starts + 1),
                "{missing}"
            );
        }
        bundle.write("answer", HOST);
        assert_eq!(app.ready().await, Ok(()));
        assert_eq!(app.ready().await, Ok(()));
        assert_eq!((bundle.count("serve"), bundle.count("ended")), (4, 3));
        app.stop().await;
    }

    #[tokio::test]
    async fn an_included_service_with_other_permissions_is_stopped() {
        for attribution in ["driver-daemon", "caller"] {
            let bundle = Bundle::desktop();
            bundle.write("answer", &HOST.replace("host", attribution));
            let app = bundle.included_app();
            assert_eq!(app.ready().await, Err(NOT_CROFFLES), "{attribution}");
            assert_eq!(bundle.count("ended"), 1, "stopped");
        }
    }

    /// The node may have run for days before its first tool call.
    #[tokio::test]
    async fn the_included_driver_is_checked_before_its_first_start() {
        let bundle = Bundle::desktop();
        let app = bundle.included_app();
        bundle.write("codesign.status", "1");
        assert_eq!(app.ready().await, Err(INCLUDED_DAMAGED));
        assert_eq!(bundle.read("commands"), "", "nothing ran");
    }

    #[tokio::test]
    async fn an_ended_service_is_checked_before_it_starts_again() {
        let bundle = Bundle::new();
        let app = bundle.bundled();
        assert_eq!(app.ready().await, Ok(()));
        // The service ends by itself.
        std::fs::remove_file(app.socket()).expect("remove");

        bundle.write("codesign.status", "1");
        assert_eq!(app.ready().await, Err(BUNDLED_UNTRUSTED));
        assert_eq!((bundle.count("serve"), bundle.count("ended")), (1, 1));
        bundle.write("codesign.status", "0");
        assert_eq!(app.ready().await, Ok(()));
        assert_eq!(bundle.count("serve"), 2);
        app.stop().await;
    }
}
