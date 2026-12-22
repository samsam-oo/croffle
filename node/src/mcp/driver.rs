//! The Cua-signed Cua Driver app of `croffle-node run --computer-use` on
//! macOS: which copy is used, its checks, and the bundled copy's process.
//!
//! croffle's macOS bundle keeps `CuaDriver.app` beside `croffle-node`.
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
//! permissions of Cua Driver, not those of the terminal. [`App`] confirms
//! that before any tool call. The tool calls run `cua-driver mcp --embedded
//! --socket <the same>`, which fails instead of launching another copy when
//! the service is gone. `serve` itself must never be embedded: it would then
//! act with the permissions of whatever started the node.
//!
//! Every node run has its own new directory that only its user can enter, so
//! it never talks to or stops the service of another node, and nothing can
//! put another socket there first. A guard process ends the service and
//! removes the directory when the node ends in any way, also when killed.

use std::hash::{BuildHasher, RandomState};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap};
use serde_json::Value;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep, timeout};

use super::cua::hidden;

/// The installed Cua Driver app.
pub const SIGNED_APP: &str = "/Applications/CuaDriver.app";
/// The bundled app's name beside `croffle-node`.
const BUNDLED_APP: &str = "CuaDriver.app";
/// The `CFBundleExecutable` the app must declare: the node runs
/// `<app>/Contents/MacOS/cua-driver`.
const EXECUTABLE: &str = "cua-driver";
/// The `CFBundleIdentifier` of the bundled app.
const IDENTIFIER: &str = "com.trycua.driver";
/// The oldest bundled release whose service the node knows how to run.
const OLDEST: [u32; 4] = [0, 78, 0, 0];
/// The code requirement the installed app must satisfy: Apple-issued signing
/// certificate, Cua Driver's identifier, and Cua's Apple team.
const INSTALLED_REQUIREMENT: &str = r#"=anchor apple generic and identifier "com.trycua.driver" and certificate leaf[subject.OU] = "YCK386LBJ7""#;
/// The code requirement the bundled app must satisfy: the above, with a
/// Developer ID certificate, as croffle's packaging demands of the release.
const BUNDLED_REQUIREMENT: &str = r#"=anchor apple generic and identifier "com.trycua.driver" and certificate 1[field.1.2.840.113635.100.6.2.6] and certificate leaf[field.1.2.840.113635.100.6.1.13] and certificate leaf[subject.OU] = "YCK386LBJ7""#;

const UNLOCATED: &str = "--computer-use could not tell where croffle-node itself is, so it \
                         cannot look for the CuaDriver.app beside it";
const INSTALLED_MISSING: &str = "--computer-use needs the CuaDriver.app of croffle's macOS \
                                 bundle beside croffle-node, or Cua Driver at \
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
const BUNDLED_UNTRUSTED: &str = "--computer-use needs the CuaDriver.app beside croffle-node \
                                 unmodified and signed by Cua (com.trycua.driver, team \
                                 YCK386LBJ7); unpack croffle's macOS bundle again";
const BUNDLED_UNCHECKED: &str = "--computer-use could not check the CuaDriver.app beside \
                                 croffle-node with /usr/bin/codesign and /usr/bin/plutil";
const BUNDLED_OLD: &str = "--computer-use needs the CuaDriver.app beside croffle-node to be \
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
    // Apple's tools, by absolute path so `PATH` cannot replace them.
    let tools = Tools {
        codesign: "/usr/bin/codesign".into(),
        plutil: "/usr/bin/plutil".into(),
    };
    choose(&executable, Path::new(SIGNED_APP), tools)
}

fn choose(
    executable: &Path,
    installed: &Path,
    tools: Tools,
) -> Result<(PathBuf, Option<Arc<App>>), &'static str> {
    let executable = executable.canonicalize().map_err(|_| UNLOCATED)?;
    let bundle = executable.with_file_name(BUNDLED_APP);
    if matches!(bundle.symlink_metadata(), Err(error) if error.kind() == ErrorKind::NotFound) {
        return Ok((verify(installed, Place::Installed, &tools)?, None));
    }
    let program = verify(&bundle, Place::Bundled, &tools)?;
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
    /// Beside `croffle-node`.
    Bundled,
    /// At [`SIGNED_APP`].
    Installed,
}

/// The programs that check the app.
#[derive(Clone, Debug)]
struct Tools {
    codesign: PathBuf,
    plutil: PathBuf,
}

/// Verifies the Cua Driver app at `app` and returns its executable,
/// `app/Contents/MacOS/cua-driver`. The app, `Contents`, and `MacOS` must
/// be real directories and the executable a real executable file (no
/// symbolic links); `codesign --verify --deep --strict` must accept the app
/// against its place's requirement; and its sealed `Info.plist` must name
/// [`EXECUTABLE`] as `CFBundleExecutable`, so the verified main executable
/// is the file that runs. The bundled app must also declare [`IDENTIFIER`]
/// and a version of at least [`OLDEST`]. Anything else fails closed.
fn verify(app: &Path, place: Place, tools: &Tools) -> Result<PathBuf, &'static str> {
    let (requirement, missing, untrusted, unchecked) = match place {
        Place::Bundled => (
            BUNDLED_REQUIREMENT,
            BUNDLED_UNTRUSTED,
            BUNDLED_UNTRUSTED,
            BUNDLED_UNCHECKED,
        ),
        Place::Installed => (
            INSTALLED_REQUIREMENT,
            INSTALLED_MISSING,
            INSTALLED_UNTRUSTED,
            INSTALLED_UNCHECKED,
        ),
    };
    let contents = app.join("Contents");
    let folder = contents.join("MacOS");
    for dir in [app, contents.as_path(), folder.as_path()] {
        match dir.symlink_metadata() {
            Ok(metadata) if metadata.is_dir() => {}
            Err(error) if error.kind() == ErrorKind::NotFound => return Err(missing),
            _ => return Err(untrusted),
        }
    }
    let program = folder.join(EXECUTABLE);
    let metadata = program.symlink_metadata().map_err(|_| untrusted)?;
    if !metadata.is_file() {
        return Err(untrusted);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(untrusted);
        }
    }
    let signed = quiet(&tools.codesign)
        .args(["--verify", "--deep", "--strict", "-R", requirement])
        .arg(app)
        .status()
        .map_err(|_| unchecked)?;
    if !signed.success() {
        return Err(untrusted);
    }
    let plist = contents.join("Info.plist");
    let declared = |key: &str| {
        let output = quiet(&tools.plutil)
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(&plist)
            .stdout(Stdio::piped())
            .output()
            .map_err(|_| unchecked)?;
        let value = String::from_utf8(output.stdout).map_err(|_| untrusted)?;
        if !output.status.success() {
            return Err(untrusted);
        }
        Ok(value.strip_suffix('\n').map(str::to_owned).unwrap_or(value))
    };
    if declared("CFBundleExecutable")? != EXECUTABLE {
        return Err(untrusted);
    }
    if place == Place::Bundled {
        if declared("CFBundleIdentifier")? != IDENTIFIER {
            return Err(untrusted);
        }
        if !recent(&declared("CFBundleShortVersionString")?) {
            return Err(BUNDLED_OLD);
        }
    }
    Ok(program)
}

/// Whether `version`, one to four dotted numbers, is at least [`OLDEST`].
fn recent(version: &str) -> bool {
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

/// The verified app beside `croffle-node` and its service process.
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
                    .map_err(|_| BUNDLED_UNCHECKED)??;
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
        let mut guard = self.command(Path::new("/bin/sh"));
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
        let mut serve = self.command(&self.program);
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
    /// they are granted it refuses every call with `EX_TEMPFAIL`.
    async fn ask(&self) -> Answer {
        const TEMPFAIL: i32 = 75;
        let mut call = self.command(&self.program);
        call.args([
            "call",
            "check_permissions",
            r#"{"prompt":false,"probe_direct_capture":false}"#,
            "--socket",
        ])
        .arg(&self.socket)
        .kill_on_drop(true);
        let Ok(Ok(output)) = timeout(ASK, call.output()).await else {
            return Answer::Down;
        };
        match output.status.code() {
            Some(0) => {
                let answer: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
                if answer["source"]["attribution"] == "driver-daemon" {
                    Answer::Own
                } else {
                    Answer::Other
                }
            }
            Some(TEMPFAIL) => Answer::Waiting,
            _ => Answer::Down,
        }
    }

    /// A [`quiet`] command that is, or runs, the app's `cua-driver`.
    fn command(&self, program: &Path) -> Command {
        let mut command = quiet(program);
        for key in NOT_FOR_SERVE {
            command.env_remove(key);
        }
        command.env("DO_NOT_TRACK", "1");
        command.into()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    const OWN: &str = r#"{"source":{"attribution":"driver-daemon"}}"#;

    /// A bundle directory: `croffle-node`, a fake `CuaDriver.app`, and fake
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
                ("croffle-node", ""),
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
            verify(&self.app(), place, &self.tools())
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
                .choose(&self.path("croffle-node"), Path::new("/nonexistent"))
                .expect("verified");
            app.expect("bundled")
        }
    }

    #[test]
    fn the_app_beside_the_real_executable_wins() {
        let bundle = Bundle::new();
        let elsewhere = Bundle::new();
        let link = elsewhere.path("linked-node");
        symlink(bundle.path("croffle-node"), &link).expect("symlink");
        for executable in [bundle.path("croffle-node"), link] {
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
        let executable = node.path().join("croffle-node");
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
                .choose(&bundle.path("croffle-node"), &installed.app())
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
