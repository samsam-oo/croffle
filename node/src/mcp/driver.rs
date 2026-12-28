//! The Cua-signed Cua Driver app of `croffle run --computer-use` on
//! macOS: which copy is used, its checks, and the bundled copy's process.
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
//! Every node run has its own new directory that only its user can enter, so
//! it never talks to or stops the service of another node, and nothing can
//! put another socket there first. A guard process ends the service and
//! removes the directory when the node ends in any way, also when killed.
//!
//! [`setup`] tells croffle's desktop app where the driver stands, and opens
//! the installed app's own guide to its permissions when the user asks.

use std::ffi::OsString;
use std::hash::{BuildHasher, RandomState};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::process::{Child, Command};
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

/// Why the bundled app refuses tool calls until its user acts. Its own
/// window guides them.
pub const NEEDS_PERMISSIONS: &str = "Cua Driver is waiting for macOS permissions: on the Mac, \
                                     follow its window to turn on Accessibility and Screen \
                                     Recording for CuaDriver in System Settings";
const NOT_STARTED: &str = "the bundled Cua Driver did not start";
const NOT_ITS_OWN: &str = "the bundled Cua Driver does not run with its own macOS permissions, \
                           so the node does not use it";

/// Longest Unix socket path macOS accepts, without its final NUL.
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
const GUARD: &str = r#"read -r _
"$1" stop --socket "$2"
/bin/rm -rf -- "$3""#;

/// Set by the environment, each of these would keep the service from
/// becoming its own responsible process.
const NOT_FOR_SERVE: [&str; 2] = [
    "CUA_DRIVER_EMBEDDED",
    "CUA_DRIVER_RS_RESPONSIBILITY_DISCLAIMED",
];

/// Finds and checks the app, and returns its executable; for the bundled
/// app, also the [`App`] that runs its service. Starts nothing.
pub(super) fn find() -> Result<(PathBuf, Option<Arc<App>>), &'static str> {
    let executable = std::env::current_exe().map_err(|_| UNLOCATED)?;
    choose(&executable, Path::new(SIGNED_APP), Tools::apple())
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

fn choose(
    executable: &Path,
    installed: &Path,
    tools: Tools,
) -> Result<(PathBuf, Option<Arc<App>>), &'static str> {
    let (bundle, place) = locate(executable, installed).map_err(|_| UNLOCATED)?;
    let program = verify(&bundle, place, &tools).map_err(|problem| problem.text(place))?;
    if place == Place::Installed {
        return Ok((program, None));
    }
    let dir = private_dir(&std::env::temp_dir());
    let app = App {
        socket: dir.join(SOCKET),
        dir,
        program: program.clone(),
        bundle,
        tools,
        service: Mutex::new(Service {
            running: None,
            checked: true,
        }),
    };
    Ok((program, Some(Arc::new(app))))
}

/// The service's socket in its private directory.
const SOCKET: &str = "cua.sock";

/// A new name for this run's private directory, in `temp` or, when a socket
/// path there would be too long or not UTF-8, as cua-driver needs it, in
/// `/tmp`. The name only has to be unused: creating the directory fails if
/// anything is there.
fn private_dir(temp: &Path) -> PathBuf {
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

/// Which copy of the app is checked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Beside `croffle`.
    Bundled,
    /// At [`SIGNED_APP`].
    Installed,
}

/// Why an app is not used.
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
/// and a version of at least [`OLDEST`]. Anything else fails closed.
fn verify(app: &Path, place: Place, tools: &Tools) -> Result<PathBuf, Problem> {
    let requirement = match place {
        Place::Bundled => BUNDLED_REQUIREMENT,
        Place::Installed => INSTALLED_REQUIREMENT,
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
    let metadata = program.symlink_metadata().map_err(|_| Problem::Untrusted)?;
    if !metadata.is_file() {
        return Err(Problem::Untrusted);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(Problem::Untrusted);
        }
    }
    let signed = quiet(&tools.codesign)
        .args(["--verify", "--deep", "--strict", "-R", requirement])
        .arg(app)
        .status()
        .map_err(|_| Problem::Unchecked)?;
    if !signed.success() {
        return Err(Problem::Untrusted);
    }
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

/// A command without input or output, and without croffle's own settings in
/// its environment.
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
    command
}

/// A [`quiet`] command that is, or runs, the app's `cua-driver`.
fn driver_command(program: &Path) -> std::process::Command {
    let mut command = quiet(program);
    for key in NOT_FOR_SERVE {
        command.env_remove(key);
    }
    command.env("DO_NOT_TRACK", "1");
    command
}

/// Asks the service at `socket`, or the installed app's own, about its
/// permissions. Prompts for nothing, captures nothing, and starts no service.
/// Returns the exit status and the answer, or `None` after `limit`.
async fn permissions(
    program: &Path,
    socket: Option<&Path>,
    limit: Duration,
) -> Option<(Option<i32>, Value)> {
    let mut call = Command::from(driver_command(program));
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

/// Whether the service answered with its own macOS permissions.
fn is_own(answer: &Value) -> bool {
    answer["source"]["attribution"] == "driver-daemon"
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
    /// It could not be checked.
    Unknown,
}

/// Looks at the driver the desktop app's node would use, for at most
/// [`CHECK`] and [`PEEK`] together: nothing starts and nobody is prompted.
/// [`Step::Driver`] then runs `cua-driver permissions grant` of a fit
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
    let check = move || -> Result<(PathBuf, Place), Problem> {
        let (app, place) = locate(&executable, &installed).map_err(|_| Problem::Unchecked)?;
        let program = verify(&app, place, &tools)?;
        tools.check_version(&app)?;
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
        Ok(Ok(Err(Problem::Missing))) => return DriverState::Missing,
        Ok(Ok(Err(Problem::Untrusted))) => return DriverState::Invalid,
        Ok(Ok(Err(Problem::Old))) => return DriverState::Outdated,
        Ok(Ok(Err(Problem::Unchecked)) | Err(_)) | Err(_) => return DriverState::Unknown,
    };
    // Its service is private to a running node and asks by itself, while
    // `permissions grant` would open the app in `/Applications`.
    if place == Place::Bundled {
        return DriverState::Available;
    }
    let state = match permissions(&program, None, PEEK).await {
        Some((Some(TEMPFAIL), _)) => DriverState::NeedsPermissions,
        Some((Some(0), answer)) if is_own(&answer) => granted(&answer),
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
    let mut command = driver_command(program);
    command.args(["permissions", "grant"]);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn().map(drop)
}

/// The verified app beside `croffle` and its service process.
#[derive(Debug)]
pub struct App {
    bundle: PathBuf,
    program: PathBuf,
    /// This run's private directory, there only while the service runs.
    dir: PathBuf,
    socket: PathBuf,
    tools: Tools,
    service: Mutex<Service>,
}

#[derive(Debug)]
struct Service {
    running: Option<Running>,
    /// The app was verified and not started since.
    checked: bool,
}

#[derive(Debug)]
struct Running {
    /// `cua-driver serve`, leading a process group that also holds the
    /// process it relaunches itself as.
    child: Box<dyn ChildWrapper>,
    /// Ends the service once its stdin is closed (see [`GUARD`]).
    guard: Child,
    /// The service answered with its own macOS permissions.
    confirmed: bool,
}

impl Running {
    /// Whether the service and its guard run and were not told to stop.
    fn alive(&mut self) -> bool {
        self.guard.stdin.is_some()
            && matches!(self.guard.try_wait(), Ok(None))
            && matches!(self.child.try_wait(), Ok(None))
    }
}

/// What the service answers.
enum Answer {
    /// Nothing: it is not up.
    Down,
    /// It waits for the user to grant its permissions.
    Waiting,
    /// It is ready, with its own permissions.
    Own,
    /// It is ready, with the permissions of another program.
    Other,
}

impl App {
    /// The socket of the app's service.
    pub(super) fn socket(&self) -> &Path {
        &self.socket
    }

    /// Makes sure the service runs, with its own permissions granted, before
    /// a tool call. The caller may drop this at any point: a start that takes
    /// too long goes on with the next call.
    pub(super) async fn ready(&self) -> Result<(), &'static str> {
        if self.start().await? {
            Ok(())
        } else {
            Err(NEEDS_PERMISSIONS)
        }
    }

    /// Starts the service unless it runs, and returns whether its macOS
    /// permissions are granted. The app is verified again before every start
    /// but the first, which follows the check in [`find`].
    pub async fn start(&self) -> Result<bool, &'static str> {
        let mut service = self.service.lock().await;
        let service = &mut *service;
        // A long run may lose its socket to a cleanup of old temporary files.
        let usable = service
            .running
            .as_mut()
            .is_some_and(|running| running.alive() && (!running.confirmed || self.socket.exists()));
        if !usable {
            self.end(&mut service.running).await;
            if !std::mem::take(&mut service.checked) {
                let (bundle, tools) = (self.bundle.clone(), self.tools.clone());
                tokio::task::spawn_blocking(move || verify(&bundle, Place::Bundled, &tools))
                    .await
                    .map_err(|_| BUNDLED_UNCHECKED)?
                    .map_err(|problem| problem.text(Place::Bundled))?;
            }
        }
        let running = match &mut service.running {
            Some(running) => running,
            none => none.insert(self.launch().ok_or(NOT_STARTED)?),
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
                Answer::Waiting => return Ok(false),
                Answer::Other => break NOT_ITS_OWN,
                Answer::Down => {}
            }
            if !running.alive() || Instant::now() >= deadline {
                break NOT_STARTED;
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

    /// Creates the private directory and starts the guard, then the service.
    fn launch(&self) -> Option<Running> {
        let mut dir = std::fs::DirBuilder::new();
        // Creating it fails if anything has that name.
        dir.recursive(false);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
        dir.create(&self.dir).ok()?;
        let mut guard = Command::from(driver_command(Path::new("/bin/sh")));
        guard
            .args(["-c", GUARD, "sh"])
            .args([&self.program, &self.socket, &self.dir])
            .stdin(Stdio::piped());
        // Ctrl-C and a closed terminal must reach only the node.
        #[cfg(unix)]
        guard.process_group(0);
        let Ok(guard) = guard.spawn() else {
            let _ = std::fs::remove_dir(&self.dir);
            return None;
        };
        let mut serve = Command::from(driver_command(&self.program));
        serve.arg("serve").arg("--socket").arg(&self.socket);
        let mut serve = CommandWrap::from(serve);
        #[cfg(unix)]
        serve.wrap(process_wrap::tokio::ProcessGroup::leader());
        #[cfg(windows)]
        serve.wrap(process_wrap::tokio::JobObject);
        // If this fails, dropping the guard's stdin makes it clean up.
        let child = serve.spawn().ok()?;
        Some(Running {
            child,
            guard,
            confirmed: false,
        })
    }

    /// Ends the service through its guard, or, if it does not go, by killing
    /// its process group. May be dropped and called again at any point.
    async fn end(&self, running: &mut Option<Running>) {
        let Some(service) = running else {
            return;
        };
        drop(service.guard.stdin.take());
        if timeout(STOP, service.child.wait()).await.is_err() {
            let _ = service.child.start_kill();
            let _ = timeout(REAP, service.child.wait()).await;
        }
        let _ = timeout(STOP, service.guard.wait()).await;
        // Usually gone already; the guard itself may have been killed.
        let _ = std::fs::remove_dir_all(&self.dir);
        *running = None;
    }

    /// Asks the service about its permissions, without any prompt. Until
    /// they are granted it refuses every call with [`TEMPFAIL`].
    async fn ask(&self) -> Answer {
        match permissions(&self.program, Some(&self.socket), ASK).await {
            Some((Some(0), answer)) if is_own(&answer) => Answer::Own,
            Some((Some(0), _)) => Answer::Other,
            Some((Some(TEMPFAIL), _)) => Answer::Waiting,
            _ => Answer::Down,
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    const OWN: &str = r#"{"source":{"attribution":"driver-daemon"}}"#;

    /// A bundle directory: `croffle`, a fake `CuaDriver.app`, and fake
    /// `codesign` and `plutil` scripts. `codesign` logs its arguments and
    /// exits with the status in the file `codesign.status`; `plutil` logs its
    /// arguments and prints the file named by the key. The fake driver logs
    /// each command; `serve` runs while its socket file exists, `call`
    /// answers with the files `answer` and `answer.status`, and `stop`
    /// removes the socket file.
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
                r#"dir="$dir/../../.."
printf '%s\n' "$1" >> "$dir/commands"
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
  stop) rm -f "$socket";;
esac"#,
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
