//! Client for the MIT-licensed cua-driver executable.
//!
//! A request speaks MCP (protocol revision `2025-06-18`) as
//! newline-delimited JSON-RPC over a driver process's stdio: `initialize`,
//! `notifications/initialized`, then its `tools/call`s on that one
//! connection. Every request starts a fresh process, except inputs through
//! the signed app (below). Closing stdin ends the session; the child is
//! killed on timeout or drop.
//!
//! - Inputs ([`Driver::call`]) run `<driver> mcp --text-only`, so the driver
//!   withholds image content; any non-text block is dropped here as well.
//!   Desktop `x`/`y` are pixels of the desktop capture capped at
//!   [`MAX_DIMENSION`]. The driver maps capped pixels back to the screen only
//!   after a capped `get_desktop_state` on the same connection, so a
//!   coordinate input takes one first.
//! - A coordinate input to one window likewise takes a capped screenshot of
//!   that window first. A text-only session never captures a window, so this
//!   one runs `<driver> mcp --legacy-mcp`; the image is dropped here. An
//!   input to a window that the driver refuses stays refused: it is never
//!   sent again, to the foreground, or to the desktop. The driver's text may
//!   name other windows by title, so the answer is a fixed text with at most
//!   the driver's error code (see [`window_reply`]).
//! - Observations ([`Driver::observe`]) run `<driver> mcp --legacy-mcp` and
//!   return the text plus, for a successful capture, exactly one PNG or JPEG
//!   of at most [`MAX_IMAGE`] bytes. `zoom` crops the screenshot of a
//!   `get_window_state` taken first on the same connection, as the driver
//!   requires. A window read loses only the driver's element-token hint line
//!   (see [`drop_token_hint`]).
//! - The signed app also shows Cua's agent cursor, a pointer of its own drawn
//!   over the screen, where the AI acts. The driver removes that cursor the
//!   moment its session closes, so inputs through the signed app share one
//!   session that closes [`HOLD`] after the last input (see
//!   [`CursorSession`]). Desktop clicks and keyboard inputs place the cursor
//!   themselves, and so do pointer inputs to a window; after a successful
//!   desktop move or scroll the node places it with one overlay-only
//!   `move_cursor`. An input is never sent twice.
//!
//! The driver is either the operator's [`DRIVER_ENV`] or, with
//! `croffle-node run --computer-use` on macOS, the Cua-signed app beside
//! `croffle-node` or in `/Applications` (see the `driver` module and
//! [`Computer::signed_app`]). The signed app runs with
//! `DO_NOT_TRACK=1`, so starting it through croffle never opts its user into
//! upstream telemetry.
//!
//! cua-driver is a separate program. Nothing from it is linked into the node.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex as Lock, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;
use tokio::time::timeout;

use super::PROTOCOL_VERSION;
use super::driver::App;
use crate::wire::{MAX_IMAGE, SCREEN, image_mime};

/// Operator setting: absolute path of the cua-driver executable. Unset,
/// empty, relative, or not an executable file leaves Computer Use disabled.
pub const DRIVER_ENV: &str = "CROFFLE_CUA_DRIVER";

/// Why `run --computer-use` refuses to start.
pub const NOT_MACOS: &str = "--computer-use is only available on macOS; elsewhere set \
                             CROFFLE_CUA_DRIVER to the absolute path of cua-driver and start \
                             with `croffle-node run`";
const SIGNED_NEEDS_SCREEN: &str = "--computer-use needs the screen scope; leave \
                                   CROFFLE_NODE_SCOPES unset or add screen to it";

/// Longest edge, in pixels, of every capture; desktop inputs use the same frame.
const MAX_DIMENSION: u32 = 1280;

/// Time a request waits for the bundled app's daemon. With [`LIMIT`] and
/// [`SHOW`] or [`REAP`] it stays below the 30 s after which the engine gives
/// a task up, so a late daemon never runs an input reported as timed out.
const READY: Duration = Duration::from_secs(10);
/// Time allowed for one complete driver session.
const LIMIT: Duration = Duration::from_secs(15);
/// Time allowed for the driver to exit after stdin closes.
const REAP: Duration = Duration::from_secs(2);
/// How long the signed app's input session stays open after an input. The
/// driver fades an idle agent cursor after 15 s by default; closing the
/// session removes it whatever the user configured.
const HOLD: Duration = Duration::from_secs(20);
/// Time allowed for an open session to answer before it is replaced.
const PROBE: Duration = Duration::from_secs(1);
/// Time allowed for placing the agent cursor after an input succeeded.
const SHOW: Duration = Duration::from_secs(2);
/// Largest accepted line from a text-only driver.
const MAX_LINE: u64 = 256 * 1024;
/// Longest base64 text of an image of [`MAX_IMAGE`] bytes.
const MAX_IMAGE_BASE64: usize = MAX_IMAGE.div_ceil(3) * 4;
/// Largest accepted line from a driver that sends images: one base64 image
/// and room for its text and metadata.
const MAX_OBSERVATION_LINE: u64 = MAX_IMAGE_BASE64 as u64 + 1024 * 1024;
/// Longest driver error code passed on, in bytes.
const MAX_CODE: usize = 64;
/// Most messages skipped while waiting for one response.
const MAX_MESSAGES: usize = 64;

const STARTING: &str = "computer use backend is still starting; nothing was sent, try again";
const TIMED_OUT: &str = "computer use backend timed out";
const INVALID: &str = "computer use backend sent an invalid response";
const INVALID_IMAGE: &str = "computer use backend sent an invalid image";

/// One desktop has one pointer and keyboard: requests run one at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::const_new(());

/// The text a driver tool call returned, and whether the tool reported failure.
#[derive(Debug, PartialEq)]
pub(super) struct Reply {
    pub text: String,
    pub error: bool,
}

/// A configured cua-driver executable.
#[derive(Debug)]
pub(super) struct Driver {
    program: PathBuf,
    limit: Duration,
    /// The verified Cua-signed app rather than [`DRIVER_ENV`].
    signed: bool,
    /// The app beside croffle-node, whose own daemon is used instead of the
    /// driver's default one.
    app: Option<Arc<App>>,
    /// The shared input session that shows the agent cursor.
    cursor: Option<CursorSession>,
}

/// Local Computer Use, checked once when the node starts: the cua-driver
/// executable the computer tools use, or why they are off. Its `Display`
/// is the one-line summary `croffle-node run` prints; it names the driver
/// path (escaped) only when that path is absolute, and never claims
/// operating system permissions or the engine's grant.
#[derive(Debug)]
pub struct Computer(Result<Driver, Off>);

/// Why Computer Use is off.
#[derive(Debug, PartialEq, Eq)]
enum Off {
    /// The local scopes leave out `screen`.
    Screen,
    /// [`DRIVER_ENV`] is unset or empty.
    Unset,
    /// [`DRIVER_ENV`] is not an absolute path.
    Relative,
    /// Nothing exists at the path.
    Missing(PathBuf),
    /// The path names a directory or another non-file.
    NotFile(PathBuf),
    /// The file has no execute permission bit (Unix only).
    NotExecutable(PathBuf),
    /// The path cannot be inspected by this user.
    Denied(PathBuf),
}

impl Computer {
    /// Checks the locally offered `scopes` and [`DRIVER_ENV`].
    pub fn from_env(scopes: u32) -> Self {
        Self::new(scopes, std::env::var_os(DRIVER_ENV))
    }

    /// Checks `scopes` and `driver`, the value of [`DRIVER_ENV`].
    pub(super) fn new(scopes: u32, driver: Option<OsString>) -> Self {
        Self(if scopes & SCREEN == 0 {
            Err(Off::Screen)
        } else {
            check(driver)
        })
    }

    /// Computer Use through the Cua-signed app, which `croffle-node run
    /// --computer-use` asks for on macOS. [`DRIVER_ENV`] is ignored
    /// entirely. Fails, with the operator's next step, unless `scopes` offer
    /// `screen` and the app is verified (see [`super::driver::find`]). Each
    /// tool call then starts the verified executable; the app beside
    /// `croffle-node` also needs its service (see [`Self::app`]).
    pub fn signed_app(scopes: u32) -> Result<Self, &'static str> {
        if scopes & SCREEN == 0 {
            return Err(SIGNED_NEEDS_SCREEN);
        }
        let (program, app) = super::driver::find()?;
        Ok(Self(Ok(Driver::signed(program, app))))
    }

    /// The app beside `croffle-node`, when it is the driver: its service
    /// must be stopped when the node stops.
    pub fn app(&self) -> Option<Arc<App>> {
        self.driver()?.app.clone()
    }

    /// The driver, when Computer Use is on.
    pub(super) fn driver(&self) -> Option<&Driver> {
        self.0.as_ref().ok()
    }
}

impl fmt::Display for Computer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const SET: &str = "set it to the absolute path of the cua-driver executable";
        let (path, problem) = match &self.0 {
            Ok(driver) if driver.signed => {
                return write!(
                    f,
                    "computer use on: signed Cua Driver {:?} (com.trycua.driver, team \
                     YCK386LBJ7); the AI gets the computer tools only while the app grants \
                     this node screen",
                    driver.program
                );
            }
            Ok(driver) => {
                return write!(
                    f,
                    "computer use on: cua-driver {:?}; the AI gets the computer tools only \
                     while the app grants this node screen",
                    driver.program
                );
            }
            Err(Off::Screen) => {
                return f.write_str(
                    "computer use off: the screen scope is not offered; add screen to \
                     CROFFLE_NODE_SCOPES to enable it",
                );
            }
            Err(Off::Unset) => {
                return write!(f, "computer use off: {DRIVER_ENV} is not set; {SET}");
            }
            Err(Off::Relative) => {
                return write!(
                    f,
                    "computer use off: {DRIVER_ENV} is not an absolute path; {SET}"
                );
            }
            Err(Off::Missing(path)) => (path, "does not exist"),
            Err(Off::NotFile(path)) => (path, "is not a file"),
            Err(Off::NotExecutable(path)) => (path, "is not executable (chmod +x)"),
            Err(Off::Denied(path)) => (path, "cannot be accessed by this user"),
        };
        // `Debug` quotes the path and escapes control characters and
        // invalid UTF-8, so the summary stays one line.
        write!(f, "computer use off: {DRIVER_ENV} {path:?} {problem}")
    }
}

/// Checks a [`DRIVER_ENV`] value: an absolute path to an existing file
/// that, on Unix, has an execute permission bit.
fn check(value: Option<OsString>) -> Result<Driver, Off> {
    let program = PathBuf::from(value.filter(|value| !value.is_empty()).ok_or(Off::Unset)?);
    if !program.is_absolute() {
        return Err(Off::Relative);
    }
    let metadata = match std::fs::metadata(&program) {
        Ok(metadata) => metadata,
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Err(Off::Missing(program));
        }
        Err(_) => return Err(Off::Denied(program)),
    };
    if !metadata.is_file() {
        return Err(Off::NotFile(program));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(Off::NotExecutable(program));
        }
    }
    Ok(Driver::new(program, LIMIT))
}

/// The image a successful observation carries.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Image {
    /// None: image blocks are dropped.
    Never,
    /// Exactly one.
    Required,
}

/// Whether the successful observation `tool` with `arguments` carries an
/// image: all but the window list and a window read asked for its tree alone.
pub(super) fn imaged(tool: &str, arguments: &Value) -> bool {
    tool != "list_windows" && arguments["include_screenshot"] != false
}

/// The capped screenshot of the window `arguments` name, without its tree:
/// the frame the driver maps that window's pixels with.
fn window_frame(arguments: &Value) -> (&'static str, Value) {
    let window = json!({
        "pid": arguments["pid"],
        "window_id": arguments["window_id"],
        "include_accessibility_tree": false,
        "max_image_dimension": MAX_DIMENSION,
    });
    ("get_window_state", window)
}

/// What one driver session runs and reads.
struct Plan<'a> {
    /// Whether the calls need a session that captures images.
    images: bool,
    /// A call whose state the main call needs; its failure is the answer.
    first: Option<(&'static str, Value)>,
    tool: &'a str,
    arguments: Value,
    /// `None` for an input: text only.
    image: Option<Image>,
    /// Whether this is an input to one window, answered by [`window_reply`].
    window: bool,
    /// Whether the node places the agent cursor after the main call.
    place: bool,
}

/// What a session's calls returned.
struct Outcome {
    reply: Reply,
    image: Vec<u8>,
    /// Where to place the agent cursor, in screen points.
    point: Option<(f64, f64)>,
}

impl Driver {
    /// An operator's driver at `program`.
    pub(super) fn new(program: PathBuf, limit: Duration) -> Self {
        Self {
            program,
            limit,
            signed: false,
            app: None,
            cursor: None,
        }
    }

    /// The verified Cua-signed driver at `program`. With `app`, every call
    /// uses that app's daemon; without it the driver finds or starts its
    /// default daemon.
    pub(super) fn signed(program: PathBuf, app: Option<Arc<App>>) -> Self {
        Self {
            program,
            limit: LIMIT,
            signed: true,
            app,
            cursor: Some(CursorSession::new(HOLD)),
        }
    }

    /// Runs one cua-driver input tool call in a text-only session: the
    /// shared one of the signed app, a fresh one otherwise.
    pub(super) async fn call(&self, tool: &str, arguments: Value) -> Result<Reply, &'static str> {
        let pixels = arguments.get("x").is_some();
        let window = arguments.get("window_id").is_some();
        let first = pixels.then(|| {
            if window {
                window_frame(&arguments)
            } else {
                (
                    "get_desktop_state",
                    json!({"max_image_dimension": MAX_DIMENSION}),
                )
            }
        });
        let plan = Plan {
            images: window && pixels,
            first,
            tool,
            arguments,
            image: None,
            window,
            place: self.cursor.is_some() && !window && matches!(tool, "move_cursor" | "scroll"),
        };
        match &self.cursor {
            Some(cursor) => self.act(cursor, plan).await,
            None => self.run(plan).await.map(|(reply, _)| reply),
        }
    }

    /// Runs one observation (`get_desktop_state`, `list_windows`,
    /// `get_window_state`, or `zoom`) in a fresh session. The bytes are the
    /// one image of a successful capture ([`imaged`]), PNG or JPEG of at most
    /// [`MAX_IMAGE`] bytes, and empty otherwise.
    pub(super) async fn observe(
        &self,
        tool: &str,
        mut arguments: Value,
    ) -> Result<(Reply, Vec<u8>), &'static str> {
        if !arguments.is_object() {
            return Err("observation arguments must be an object");
        }
        let image = if imaged(tool, &arguments) {
            Image::Required
        } else {
            Image::Never
        };
        let first = match tool {
            "list_windows" => None,
            "get_desktop_state" | "get_window_state" => {
                if image == Image::Required {
                    arguments["max_image_dimension"] = json!(MAX_DIMENSION);
                }
                None
            }
            "zoom" => Some(window_frame(&arguments)),
            _ => return Err("unknown observation"),
        };
        self.run(Plan {
            images: true,
            first,
            tool,
            arguments,
            image: Some(image),
            window: false,
            place: false,
        })
        .await
    }

    /// Runs `plan` in a fresh session.
    async fn run(&self, plan: Plan<'_>) -> Result<(Reply, Vec<u8>), &'static str> {
        let _turn = ONE_AT_A_TIME.lock().await;
        self.ready().await?;
        let mut connection = self.spawn(plan.images)?;
        let work = async {
            connection.initialize().await?;
            connection.exchange(plan).await
        };
        let Ok(outcome) = timeout(self.limit, work).await else {
            // Best effort: the child is also killed when dropped.
            let _killed = connection.child.kill().await;
            return Err(TIMED_OUT);
        };
        connection.close().await;
        outcome.map(|outcome| (outcome.reply, outcome.image))
    }

    /// Runs the input `plan` in the shared session, opening one when none
    /// answers or the open one cannot capture the images `plan` needs. The
    /// session is kept only after a complete answer; on any
    /// failure, timeout, or cancellation it is dropped, which kills its
    /// process, and the input is not sent again.
    async fn act(&self, cursor: &CursorSession, plan: Plan<'_>) -> Result<Reply, &'static str> {
        let _turn = ONE_AT_A_TIME.lock().await;
        self.ready().await?;
        let held = cursor.take();
        let work = async {
            let open = match held {
                Some(held) if plan.images && !held.images => {
                    held.close().await;
                    None
                }
                Some(mut held) => held.answers().await.then_some(held),
                None => None,
            };
            let mut connection = match open {
                Some(open) => open,
                None => {
                    let mut fresh = self.spawn(plan.images)?;
                    fresh.initialize().await?;
                    fresh
                }
            };
            let outcome = connection.exchange(plan).await?;
            Ok::<_, &'static str>((connection, outcome))
        };
        let (mut connection, outcome) =
            timeout(self.limit, work).await.map_err(|_| TIMED_OUT)??;
        // The input has run: a cursor that cannot be shown never changes its
        // answer. A session that stopped answering is not kept.
        let intact = match outcome.point {
            Some((x, y)) => {
                let place = connection.tool_call("move_cursor", json!({"x": x, "y": y}));
                matches!(timeout(SHOW, place).await, Ok(Ok(_)))
            }
            None => true,
        };
        if intact {
            cursor.keep(connection);
        }
        Ok(outcome.reply)
    }

    /// Makes sure the daemon of the app beside croffle-node runs. One that
    /// takes longer than [`READY`] keeps starting for the next request.
    async fn ready(&self) -> Result<(), &'static str> {
        match &self.app {
            Some(app) => timeout(READY, app.ready()).await.unwrap_or(Err(STARTING)),
            None => Ok(()),
        }
    }

    /// Starts a driver process that serves one session, which captures and
    /// sends images only with `images`.
    fn spawn(&self, images: bool) -> Result<Connection, &'static str> {
        let mut command = Command::new(&self.program);
        let mode = if images {
            "--legacy-mcp"
        } else {
            "--text-only"
        };
        command.args(["mcp", mode]);
        if let Some(app) = &self.app {
            // `--embedded` keeps the driver from starting the daemon of
            // another app when none listens on the socket.
            command.args(["--embedded", "--socket"]).arg(app.socket());
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        for (key, _) in std::env::vars_os() {
            if hidden(&key) {
                command.env_remove(key);
            }
        }
        if self.signed {
            command.env("DO_NOT_TRACK", "1");
        }
        let mut child = command
            .spawn()
            .map_err(|_| "computer use backend could not start")?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("computer use backend could not start");
        };
        Ok(Connection {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            images,
            id: 0,
        })
    }
}

/// The signed app's input session while it is open between inputs. The
/// driver ties the agent cursor to it: the cursor glides on from the last
/// input's place, and disappears with the session.
#[derive(Debug)]
struct CursorSession {
    hold: Duration,
    held: Arc<Lock<Held>>,
}

#[derive(Debug, Default)]
struct Held {
    connection: Option<Connection>,
    /// How often a session was kept, so an expiry closes only its own.
    kept: u64,
}

impl CursorSession {
    fn new(hold: Duration) -> Self {
        Self {
            hold,
            held: Arc::default(),
        }
    }

    /// The open session, which is the caller's to use or drop.
    fn take(&self) -> Option<Connection> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.connection.take()
    }

    /// Keeps `connection` open for the next input and closes it after
    /// `hold` without one.
    fn keep(&self, connection: Connection) {
        let kept = {
            let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
            held.connection = Some(connection);
            held.kept += 1;
            held.kept
        };
        let held = Arc::downgrade(&self.held);
        let hold = self.hold;
        tokio::spawn(async move {
            tokio::time::sleep(hold).await;
            let expired = held.upgrade().and_then(|held| {
                let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
                (held.kept == kept)
                    .then(|| held.connection.take())
                    .flatten()
            });
            if let Some(connection) = expired {
                connection.close().await;
            }
        });
    }
}

/// Environment entries never passed to the driver or Apple's tools:
/// croffle's own settings.
pub(super) fn hidden(key: &OsStr) -> bool {
    key.to_str()
        .is_none_or(|key| key.to_ascii_uppercase().starts_with("CROFFLE_"))
}

/// One MCP session with a driver process, killed on drop.
#[derive(Debug)]
struct Connection {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    /// Whether the session captures and sends images.
    images: bool,
    /// The last request id used.
    id: u64,
}

impl Connection {
    /// The MCP handshake.
    async fn initialize(&mut self) -> Result<(), &'static str> {
        let initialized = self
            .request(
                "initialize",
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": {"name": "croffle-node", "version": env!("CARGO_PKG_VERSION")},
                }),
            )
            .await?;
        if initialized["result"]["protocolVersion"].as_str() != Some(PROTOCOL_VERSION) {
            return Err("computer use backend speaks an unsupported protocol");
        }
        send(
            &mut self.stdin,
            &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        )
        .await
    }

    /// Whether the driver process still answers. Runs nothing on the desktop.
    async fn answers(&mut self) -> bool {
        let ping = self.request("ping", json!({}));
        matches!(timeout(PROBE, ping).await, Ok(Ok(pong)) if pong.get("result").is_some())
    }

    /// Runs the calls of `plan` and reads their answer.
    async fn exchange(&mut self, plan: Plan<'_>) -> Result<Outcome, &'static str> {
        let mut point = None;
        if let Some((tool, arguments)) = plan.first {
            let response = self.tool_call(tool, arguments).await?;
            let first = if plan.window {
                window_reply(&response)?
            } else {
                reply(&response)?
            };
            if first.error {
                return Ok(Outcome {
                    reply: first,
                    image: Vec::new(),
                    point: None,
                });
            }
            if plan.place {
                point = screen_point(&response, &plan.arguments);
            }
        }
        let response = self.tool_call(plan.tool, plan.arguments).await?;
        let (reply, image) = match plan.image {
            None if plan.window => (window_reply(&response)?, Vec::new()),
            None => (reply(&response)?, Vec::new()),
            Some(image) => {
                let (mut reply, bytes) = observation(&response, image)?;
                if plan.tool == "get_window_state" {
                    drop_token_hint(&mut reply.text);
                }
                (reply, bytes)
            }
        };
        Ok(Outcome {
            // A refused input did not happen anywhere on the screen.
            point: point.filter(|_| !reply.error),
            reply,
            image,
        })
    }

    async fn tool_call(&mut self, tool: &str, arguments: Value) -> Result<Value, &'static str> {
        self.request("tools/call", json!({"name": tool, "arguments": arguments}))
            .await
    }

    /// Sends one request and waits for its response.
    async fn request(&mut self, method: &str, params: Value) -> Result<Value, &'static str> {
        let max_line = if self.images {
            MAX_OBSERVATION_LINE
        } else {
            MAX_LINE
        };
        self.id += 1;
        let request = json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params});
        send(&mut self.stdin, &request).await?;
        receive(&mut self.stdout, self.id, max_line).await
    }

    /// Ends the session by closing the pipes and waits for the process.
    async fn close(self) {
        let Self {
            mut child,
            stdin,
            stdout,
            ..
        } = self;
        drop((stdin, stdout));
        if timeout(REAP, child.wait()).await.is_err() {
            let _killed = child.kill().await;
        }
    }
}

/// The screen point, in the points an overlay-only `move_cursor` takes, of
/// the desktop input `arguments` whose `x` and `y` are pixels of the
/// `get_desktop_state` answer `desktop`. The driver maps the input the same
/// way: capped pixels to captured pixels to points. `None` when the driver
/// did not report the sizes.
fn screen_point(desktop: &Value, arguments: &Value) -> Option<(f64, f64)> {
    let state = &desktop["result"]["structuredContent"];
    let size = |name: &str| state[name].as_f64().filter(|size| *size > 0.0);
    let scale = size("scale_factor")?;
    let axis = |at: &str, delivered: &str, original: &str| {
        let delivered = size(delivered)?;
        // Reported only for a capture that was scaled down.
        let original = size(original).unwrap_or(delivered);
        Some(arguments[at].as_f64()? * original / delivered / scale)
    };
    Some((
        axis("x", "screenshot_width", "screenshot_original_width")?,
        axis("y", "screenshot_height", "screenshot_original_height")?,
    ))
}

async fn send(stdin: &mut ChildStdin, message: &Value) -> Result<(), &'static str> {
    let mut line = message.to_string().into_bytes();
    line.push(b'\n');
    stdin
        .write_all(&line)
        .await
        .map_err(|_| "computer use backend closed the session")?;
    stdin
        .flush()
        .await
        .map_err(|_| "computer use backend closed the session")
}

/// Reads messages of at most `max_line` bytes until the response with `id`,
/// skipping notifications.
async fn receive(
    stdout: &mut BufReader<ChildStdout>,
    id: u64,
    max_line: u64,
) -> Result<Value, &'static str> {
    let mut line = Vec::new();
    for _ in 0..MAX_MESSAGES {
        line.clear();
        let read = (&mut *stdout)
            .take(max_line)
            .read_until(b'\n', &mut line)
            .await
            .map_err(|_| "computer use backend closed the session")?;
        if read == 0 {
            return Err("computer use backend closed the session");
        }
        if line.last() != Some(&b'\n') {
            return Err(INVALID);
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let message: Value = serde_json::from_slice(&line).map_err(|_| INVALID)?;
        if message.get("method").is_none() && message["id"].as_u64() == Some(id) {
            return Ok(message);
        }
    }
    Err(INVALID)
}

/// The content blocks of a `tools/call` response and its `isError` flag.
fn content(response: &Value) -> Result<(&[Value], bool), &'static str> {
    if response.get("error").is_some() {
        return Err("computer use backend rejected the action");
    }
    let result = &response["result"];
    let content: &[Value] = result["content"].as_array().ok_or(INVALID)?;
    let error = match result.get("isError") {
        None => false,
        Some(flag) => flag.as_bool().ok_or(INVALID)?,
    };
    Ok((content, error))
}

/// The text blocks of `content`, joined by newlines.
fn joined(content: &[Value]) -> String {
    content
        .iter()
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Extracts the text content of a `tools/call` response.
fn reply(response: &Value) -> Result<Reply, &'static str> {
    let (content, error) = content(response)?;
    let text = joined(content);
    let text = match (text.is_empty(), error) {
        (false, _) => text,
        (true, false) => "action completed".to_owned(),
        (true, true) => "action failed".to_owned(),
    };
    Ok(Reply { text, error })
}

/// The answer to an input to one window, without any of the driver's text:
/// that can hold app names and window titles, and the engine stores the
/// answers to inputs. Of a failure it keeps the driver's error code.
fn window_reply(response: &Value) -> Result<Reply, &'static str> {
    let (_, error) = content(response)?;
    let state = &response["result"]["structuredContent"];
    let effect = state["effect"].as_str();
    if error || effect == Some("refused") {
        let code = ["/code", "/refusal/code", "/error/code"]
            .into_iter()
            .find_map(|path| state.pointer(path)?.as_str())
            .filter(|code| {
                (1..=MAX_CODE).contains(&code.len())
                    && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
            .unwrap_or("no code");
        let text = if effect == Some("refused") {
            format!("the window input was refused ({code}); nothing was sent")
        } else {
            format!(
                "the window input failed ({code}); it was not retried, so look at the window \
                 again before you send it again"
            )
        };
        return Ok(Reply { text, error: true });
    }
    let text = match effect {
        Some("confirmed") => "the window took the input",
        Some("suspected_noop") => {
            "the input was sent to the window but probably had no effect; look at the window again"
        }
        Some("partial") => {
            "only part of the input reached the window; look at the window again before you go on"
        }
        _ => {
            "the input was sent to the window in the background; its effect is not verified, so \
             look at the window again"
        }
    };
    Ok(Reply {
        text: text.to_owned(),
        error: false,
    })
}

/// `text`, or a fixed note when it is empty.
fn observed_text(text: String, error: bool) -> String {
    match (text.is_empty(), error) {
        (false, _) => text,
        (true, false) => "observation completed".to_owned(),
        (true, true) => "observation failed".to_owned(),
    }
}

/// Removes, in place, the line cua-driver appends to a window read's header
/// to tell element-token callers how rows are addressed:
/// `element_token for row [N] = <snapshot_id>:N ...`. Inputs never address
/// elements, and the engine's credential guard reads it as a secret
/// assignment. Every other line, including any other `_token` text, stays.
fn drop_token_hint(text: &mut String) {
    const HINT: &str = "\nelement_token for row [N] = ";
    if let Some(start) = text.find(HINT) {
        let end = text[start + 1..]
            .find('\n')
            .map_or(text.len(), |end| start + 1 + end);
        text.replace_range(start..end, "");
    }
}

/// Extracts the text and the checked image of an observation response.
/// A failed observation and one that needs none never carry an image.
fn observation(response: &Value, image: Image) -> Result<(Reply, Vec<u8>), &'static str> {
    let (content, error) = content(response)?;
    let reply = Reply {
        text: observed_text(joined(content), error),
        error,
    };
    if error || image == Image::Never {
        return Ok((reply, Vec::new()));
    }
    let mut images = content.iter().filter(|block| block["type"] == "image");
    let (Some(block), None) = (images.next(), images.next()) else {
        return Err(INVALID_IMAGE);
    };
    Ok((reply, decode(block)?))
}

/// The bytes of an MCP image block: standard base64 of a PNG or JPEG of at
/// most [`MAX_IMAGE`] bytes whose declared type matches its bytes.
fn decode(block: &Value) -> Result<Vec<u8>, &'static str> {
    let data = block["data"].as_str().ok_or(INVALID_IMAGE)?;
    if data.len() > MAX_IMAGE_BASE64 {
        return Err(INVALID_IMAGE);
    }
    let bytes = STANDARD.decode(data).map_err(|_| INVALID_IMAGE)?;
    let mime = image_mime(&bytes).ok_or(INVALID_IMAGE)?;
    if block["mimeType"].as_str() != Some(mime) {
        return Err(INVALID_IMAGE);
    }
    Ok(bytes)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A PNG of exactly `len` bytes (at least 45) that [`image_mime`] accepts.
    fn png(len: usize) -> Vec<u8> {
        let mut bytes =
            b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\0\0\0\0".to_vec();
        bytes.resize(len - 12, 0);
        bytes.extend_from_slice(b"\0\0\0\0IEND\xae\x42\x60\x82");
        bytes
    }

    fn jpeg() -> Vec<u8> {
        vec![0xff, 0xd8, 0xff, 0xe0, 0, 0x10, 0xff, 0xd9]
    }

    fn image(mime: &str, bytes: &[u8]) -> Value {
        json!({"type": "image", "mimeType": mime, "data": STANDARD.encode(bytes)})
    }

    fn result(content: Vec<Value>, error: bool) -> Value {
        json!({"jsonrpc": "2.0", "id": 2, "result": {"content": content, "isError": error}})
    }

    fn text(text: &str) -> Value {
        json!({"type": "text", "text": text})
    }

    #[test]
    fn croffle_settings_never_reach_the_driver() {
        assert!(hidden(OsStr::new("CROFFLE_NODE_STATE")));
        assert!(hidden(OsStr::new("croffle_node_scopes")));
        assert!(!hidden(OsStr::new("DISPLAY")));
        assert!(!hidden(OsStr::new("WAYLAND_DISPLAY")));
    }

    #[test]
    fn reply_keeps_text_and_drops_other_content() {
        let response = json!({"jsonrpc": "2.0", "id": 2, "result": {"content": [
            {"type": "image", "data": "AA==", "mimeType": "image/png"},
            {"type": "text", "text": "clicked"},
            {"type": "text", "text": "done"},
        ]}});
        assert_eq!(
            reply(&response),
            Ok(Reply {
                text: "clicked\ndone".to_owned(),
                error: false
            })
        );
        let failed = json!({"result": {"content": [], "isError": true}});
        assert_eq!(
            reply(&failed),
            Ok(Reply {
                text: "action failed".to_owned(),
                error: true
            })
        );
        assert!(reply(&json!({"error": {"code": -32602, "message": "bad"}})).is_err());
        assert!(reply(&json!({"result": {}})).is_err());
        assert!(reply(&json!({"result": {"content": [], "isError": "yes"}})).is_err());
    }

    /// The driver's text after a window input can name other windows; the
    /// engine stores what is returned here.
    #[test]
    fn window_replies_never_repeat_the_drivers_text() {
        let answered = |state: Value, error: bool| {
            let mut response = result(
                vec![text(
                    "Pressed.\n\nAction opened new window(s): Mail (\"Salary\").",
                )],
                error,
            );
            response["result"]["structuredContent"] = state;
            window_reply(&response).expect("a valid response")
        };
        let mut texts = Vec::new();
        for (state, error) in [
            (json!({"effect": "confirmed", "summary": "Salary"}), false),
            (json!({"effect": "partial"}), false),
            (json!({"effect": "suspected_noop"}), false),
            (json!({"effect": "unverifiable"}), false),
            // Refused, even when the driver does not flag an error.
            (json!({"effect": "refused"}), true),
            (json!({"code": "Salary: 1"}), true),
            (json!({"code": "a".repeat(MAX_CODE + 1)}), true),
        ] {
            let flagged = error && state["effect"] != "refused";
            let reply = answered(state, flagged);
            assert_eq!(reply.error, error, "{}", reply.text);
            assert!(!reply.text.contains("Salary"), "{}", reply.text);
            texts.push(reply.text);
        }
        assert_eq!(texts[5], texts[6]);
        for state in [
            json!({"code": "background_unavailable"}),
            json!({"refusal": {"code": "background_unavailable"}}),
            json!({"error": {"code": "background_unavailable"}}),
        ] {
            let reply = answered(state, true);
            assert!(
                reply.text.contains("(background_unavailable)"),
                "{}",
                reply.text
            );
            // Without the driver's word the input may have been sent.
            assert!(!reply.text.contains("nothing was sent"), "{}", reply.text);
        }
        assert_eq!(answered(Value::Null, false).text, texts[3]);
        assert!(window_reply(&json!({"error": {"code": -32602}})).is_err());
    }

    #[test]
    fn observation_returns_one_checked_image() {
        let shot = png(64);
        let response = result(vec![text("desktop"), image("image/png", &shot)], false);
        assert_eq!(
            observation(&response, Image::Required),
            Ok((
                Reply {
                    text: "desktop".to_owned(),
                    error: false
                },
                shot
            ))
        );
        let crop = jpeg();
        let response = result(vec![image("image/jpeg", &crop)], false);
        assert_eq!(
            observation(&response, Image::Required).map(|(reply, bytes)| (reply.text, bytes)),
            Ok(("observation completed".to_owned(), crop))
        );
    }

    #[test]
    fn failures_and_window_lists_never_carry_an_image() {
        let shot = png(64);
        let failed = result(vec![text("capture error"), image("image/png", &shot)], true);
        assert_eq!(
            observation(&failed, Image::Required),
            Ok((
                Reply {
                    text: "capture error".to_owned(),
                    error: true
                },
                Vec::new()
            ))
        );
        let listed = result(vec![text("windows"), image("image/png", &shot)], false);
        assert_eq!(
            observation(&listed, Image::Never).map(|(_, bytes)| bytes),
            Ok(Vec::new())
        );
    }

    #[test]
    fn rejects_bad_missing_duplicate_and_oversized_images() {
        let shot = png(64);
        let at_limit = png(MAX_IMAGE);
        assert_eq!(
            observation(
                &result(vec![image("image/png", &at_limit)], false),
                Image::Required
            )
            .map(|(_, bytes)| bytes.len()),
            Ok(MAX_IMAGE)
        );
        let base64 = |data: &str| json!({"type": "image", "mimeType": "image/png", "data": data});
        for content in [
            vec![text("no image")],
            vec![image("image/png", &shot), image("image/png", &shot)],
            vec![image("image/jpeg", &shot)],
            vec![image("image/PNG", &shot)],
            vec![json!({"type": "image", "data": STANDARD.encode(&shot)})],
            vec![image("image/gif", b"GIF89a;")],
            vec![image("image/png", b"\x89PNG\r\n\x1a\n")],
            vec![image("image/png", &png(MAX_IMAGE + 1))],
            vec![base64("not base64!")],
            vec![base64(&STANDARD.encode(&shot).replace('=', ""))],
            vec![base64(&"A".repeat(MAX_IMAGE_BASE64 + 4))],
            vec![json!({"type": "image", "mimeType": "image/png", "data": 7})],
        ] {
            assert_eq!(
                observation(&result(content, false), Image::Required),
                Err(INVALID_IMAGE)
            );
        }
        assert_eq!(
            observation(
                &json!({"error": {"code": -32602, "message": "x"}}),
                Image::Required
            ),
            Err("computer use backend rejected the action")
        );
    }

    #[test]
    fn only_the_element_token_hint_line_is_dropped() {
        let mut text = "window_id=7 pid=9 snapshot_id=s000000a1\n\
                        element_token for row [N] = s000000a1:N (row [1] is \"s000000a1:1\")\n\
                        [1] text \"access_token=AbCd1234EfGh5678\"\n\
                        [2] button \"auth_token\"\n\
                        Invalidated snapshots s000000a0: their element_tokens are stale."
            .to_owned();
        drop_token_hint(&mut text);
        assert_eq!(
            text,
            "window_id=7 pid=9 snapshot_id=s000000a1\n\
             [1] text \"access_token=AbCd1234EfGh5678\"\n\
             [2] button \"auth_token\"\n\
             Invalidated snapshots s000000a0: their element_tokens are stale."
        );
        let mut last = "header\nelement_token for row [N] = s1:N".to_owned();
        drop_token_hint(&mut last);
        assert_eq!(last, "header");
        let mut unrelated = "element_token for row [N] = s1:N".to_owned();
        drop_token_hint(&mut unrelated);
        assert_eq!(unrelated, "element_token for row [N] = s1:N");
        assert_eq!(observed_text(String::new(), true), "observation failed");
        assert_eq!(observed_text(String::new(), false), "observation completed");
    }

    fn summary(scopes: u32, driver: Option<&OsStr>) -> String {
        Computer::new(scopes, driver.map(OsStr::to_owned)).to_string()
    }

    #[test]
    fn computer_use_needs_the_screen_scope_and_an_absolute_driver_path() {
        let missing = std::env::temp_dir().join("croffle-no-such-cua-driver");
        assert_eq!(
            summary(crate::wire::ALL & !SCREEN, Some(missing.as_os_str())),
            "computer use off: the screen scope is not offered; add screen to \
             CROFFLE_NODE_SCOPES to enable it"
        );
        for unset in [None, Some(OsStr::new(""))] {
            assert_eq!(
                summary(SCREEN, unset),
                "computer use off: CROFFLE_CUA_DRIVER is not set; set it to the absolute path \
                 of the cua-driver executable"
            );
        }
        // A relative value is never echoed: it may be anything.
        assert_eq!(
            summary(SCREEN, Some(OsStr::new("token=abc/cua-driver"))),
            "computer use off: CROFFLE_CUA_DRIVER is not an absolute path; set it to the \
             absolute path of the cua-driver executable"
        );
        assert_eq!(
            summary(SCREEN, Some(missing.as_os_str())),
            format!("computer use off: CROFFLE_CUA_DRIVER {missing:?} does not exist")
        );
        assert!(
            Computer::new(SCREEN, Some(missing.into_os_string()))
                .driver()
                .is_none()
        );
    }

    /// `run --computer-use` refuses a node without `screen` before looking
    /// at the app.
    #[test]
    fn the_signed_app_needs_the_screen_scope() {
        assert_eq!(
            Computer::signed_app(crate::wire::ALL & !SCREEN).map(|_| ()),
            Err(SIGNED_NEEDS_SCREEN)
        );
    }

    #[test]
    fn computer_use_needs_an_existing_file() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let file = dir.path().join("cua-driver");
        std::fs::write(&file, "").expect("file");
        let below_file = file.join("cua-driver");
        assert_eq!(
            summary(SCREEN, Some(below_file.as_os_str())),
            format!("computer use off: CROFFLE_CUA_DRIVER {below_file:?} does not exist")
        );
        assert_eq!(
            summary(SCREEN, Some(dir.path().as_os_str())),
            format!(
                "computer use off: CROFFLE_CUA_DRIVER {:?} is not a file",
                dir.path()
            )
        );
    }

    #[cfg(unix)]
    #[test]
    fn computer_use_needs_an_executable_driver() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("temporary directory");
        // A newline in the name stays escaped on one line.
        let program = dir.path().join("cua\ndriver");
        std::fs::write(&program, "#!/bin/sh\n").expect("file");
        let mode = |mode| {
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(mode))
                .expect("chmod");
        };
        mode(0o600);
        let off = summary(SCREEN, Some(program.as_os_str()));
        assert_eq!(
            off,
            format!(
                "computer use off: CROFFLE_CUA_DRIVER {program:?} is not executable (chmod +x)"
            )
        );
        assert!(!off.contains('\n') && off.contains("cua\\ndriver"), "{off}");
        mode(0o700);
        let on = Computer::new(SCREEN, Some(program.clone().into_os_string()));
        assert_eq!(on.driver().map(|driver| &driver.program), Some(&program));
        let on = on.to_string();
        assert_eq!(
            on,
            format!(
                "computer use on: cua-driver {program:?}; the AI gets the computer tools only \
                 while the app grants this node screen"
            )
        );
        assert!(!on.contains('\n'), "{on}");
    }

    #[test]
    fn the_signed_summary_names_the_verified_app() {
        let program = "/Applications/CuaDriver.app/Contents/MacOS/cua-driver".into();
        assert_eq!(
            Computer(Ok(Driver::signed(program, None))).to_string(),
            "computer use on: signed Cua Driver \
             \"/Applications/CuaDriver.app/Contents/MacOS/cua-driver\" (com.trycua.driver, \
             team YCK386LBJ7); the AI gets the computer tools only while the app grants \
             this node screen"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_summary_escapes_invalid_utf8() {
        use std::os::unix::ffi::OsStrExt;
        let program = PathBuf::from(OsStr::from_bytes(b"/opt/cua\xff\x1b[2J"));
        let on = Computer(Ok(Driver::new(program, LIMIT))).to_string();
        assert!(on.contains(r#""/opt/cua\xFF\u{1b}[2J""#), "{on}");
        let off = Computer(Err(Off::NotFile(PathBuf::from("/a\r\nb")))).to_string();
        assert_eq!(
            off,
            r#"computer use off: CROFFLE_CUA_DRIVER "/a\r\nb" is not a file"#
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_driver_directory_is_reported() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("temporary directory");
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).expect("directory");
        let program = locked.join("cua-driver");
        std::fs::write(&program, "").expect("file");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).expect("chmod");
        let inspectable = std::fs::metadata(&program).is_ok();
        let off = summary(SCREEN, Some(program.as_os_str()));
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).expect("chmod");
        // A privileged user (root) can look inside anyway.
        if !inspectable {
            assert_eq!(
                off,
                format!(
                    "computer use off: CROFFLE_CUA_DRIVER {program:?} cannot be accessed by \
                     this user"
                )
            );
        }
    }

    #[tokio::test]
    async fn missing_executable_is_a_safe_error() {
        let driver = Driver::new(
            std::env::temp_dir().join("croffle-no-such-cua-driver"),
            Duration::from_secs(5),
        );
        assert_eq!(
            driver.call("click", json!({})).await,
            Err("computer use backend could not start")
        );
        assert_eq!(
            driver.observe("get_desktop_state", json!({})).await,
            Err("computer use backend could not start")
        );
    }

    #[tokio::test]
    async fn only_the_four_observations_are_runnable() {
        let driver = Driver::new(
            std::env::temp_dir().join("croffle-no-such-cua-driver"),
            Duration::from_secs(5),
        );
        for tool in ["click", "screenshot", "get_screen_size", "launch_app", ""] {
            assert_eq!(
                driver.observe(tool, json!({})).await,
                Err("unknown observation")
            );
        }
        assert_eq!(
            driver.observe("list_windows", json!([])).await,
            Err("observation arguments must be an object")
        );
    }

    /// Fake cua-driver executables: POSIX shell scripts speaking stdio MCP.
    /// They touch no screen and no network.
    #[cfg(unix)]
    pub(in crate::mcp) mod fake {
        use std::os::unix::fs::PermissionsExt;
        use std::path::{Path, PathBuf};

        use tempfile::TempDir;

        pub const INITIALIZED: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"fake","version":"0"}}}"#;

        /// Answers the handshake and pings, records every line, and answers
        /// the n-th `tools/call` with the file `reply<n>`, else `reply`, its
        /// `"id":2,` replaced by the request's id. Exits after as many calls
        /// as the file `quit` says; marks the end of its input in `ends`.
        const ANSWERING: &str = r#"IFS= read -r line; printf '%s\n' "$line" >> "$log"
printf '%s\n' '{"jsonrpc":"2.0","method":"notifications/message","params":{}}'
printf '%s\n' "$initialized"
n=0
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$log"
  case "$line" in
    *'"method":"ping"'*)
      id=$(printf '%s\n' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
      printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id";;
    *'"method":"tools/call"'*)
      n=$((n + 1))
      id=$(printf '%s\n' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
      reply="$dir/reply$n"
      [ -f "$reply" ] || reply="$dir/reply"
      sed "s/\"id\":2,/\"id\":$id,/" "$reply"
      [ ! -f "$dir/quit" ] || [ "$n" -lt "$(cat "$dir/quit")" ] || exit 0;;
  esac
done
printf 'x' >> "$dir/ends""#;

        /// A temporary directory holding one fake driver; removed on drop.
        pub struct Fake {
            dir: TempDir,
        }

        impl Fake {
            /// Writes `body` as the driver script. `$dir` names its
            /// directory, `$log` a file the script may append received lines
            /// to, and `$initialized` the handshake response.
            pub fn new(body: &str) -> Self {
                let dir = tempfile::tempdir().expect("temporary directory");
                let script = format!(
                    "#!/bin/sh\ndir=\"$(dirname \"$0\")\"\nlog=\"$dir/log\"\n\
                     initialized='{INITIALIZED}'\n\
                     printf '%s\\n' \"$*\" > \"$dir/args\"\nprintf 'x' >> \"$dir/starts\"\n{body}\n"
                );
                let program = dir.path().join("cua-driver");
                std::fs::write(&program, script).expect("fake driver script");
                std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700))
                    .expect("fake driver permissions");
                Self { dir }
            }

            /// A driver that answers the handshake, records every line, and
            /// replies to every tool call with `response`.
            pub fn answering(response: &str) -> Self {
                let fake = Self::new(ANSWERING);
                fake.write("reply", response);
                fake
            }

            /// Like [`Fake::answering`], replying to the n-th tool call with
            /// `responses[n - 1]` and leaving later calls unanswered.
            pub fn replying(responses: &[&str]) -> Self {
                let fake = Self::new(ANSWERING);
                for (n, response) in responses.iter().enumerate() {
                    fake.write(&format!("reply{}", n + 1), response);
                }
                fake
            }

            /// Makes every process exit right after answering `calls` calls.
            pub fn quit_after(&self, calls: usize) {
                self.write("quit", &calls.to_string());
            }

            /// How many driver processes saw their session closed.
            pub fn ends(&self) -> usize {
                read(&self.dir.path().join("ends")).len()
            }

            fn write(&self, name: &str, response: &str) {
                std::fs::write(self.dir.path().join(name), format!("{response}\n"))
                    .expect("fake driver reply");
            }

            /// The fake driver as a configured [`super::super::Computer`].
            pub fn computer(&self) -> super::super::Computer {
                super::super::Computer::new(
                    crate::wire::SCREEN,
                    Some(self.program().into_os_string()),
                )
            }

            pub fn program(&self) -> PathBuf {
                self.dir.path().join("cua-driver")
            }

            pub fn args(&self) -> String {
                read(&self.dir.path().join("args"))
            }

            /// How many driver processes started.
            pub fn starts(&self) -> usize {
                read(&self.dir.path().join("starts")).len()
            }

            /// The JSON lines the driver received.
            pub fn received(&self) -> Vec<serde_json::Value> {
                read(&self.dir.path().join("log"))
                    .lines()
                    .filter_map(|line| serde_json::from_str(line).ok())
                    .collect()
            }
        }

        fn read(path: &Path) -> String {
            std::fs::read_to_string(path).unwrap_or_default()
        }
    }

    #[cfg(unix)]
    mod session {
        use super::fake::{Fake, INITIALIZED};
        use super::*;

        fn driver(fake: &Fake) -> Driver {
            Driver::new(fake.program(), Duration::from_secs(10))
        }

        fn tool_call(id: u64, name: &str, arguments: Value) -> Value {
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": {"name": name, "arguments": arguments},
            })
        }

        fn handshake(received: &[Value]) {
            assert_eq!(received[0]["method"], "initialize");
            assert_eq!(received[0]["id"], 1);
            assert_eq!(received[0]["params"]["protocolVersion"], PROTOCOL_VERSION);
            assert_eq!(
                received[1],
                json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
            );
        }

        fn answer(content: Vec<Value>, error: bool) -> String {
            result(content, error).to_string()
        }

        /// Only the verified Cua app is told `DO_NOT_TRACK=1`; an operator's
        /// own driver keeps the node's environment.
        #[tokio::test]
        async fn only_the_signed_app_runs_with_do_not_track() {
            let inherited = std::env::var("DO_NOT_TRACK").unwrap_or_else(|_| "unset".to_owned());
            for (signed, expected) in [(false, inherited.as_str()), (true, "1")] {
                let fake = Fake::new(r#"printf '%s' "${DO_NOT_TRACK-unset}" > "$dir/dnt""#);
                let driver = if signed {
                    Driver::signed(fake.program(), None)
                } else {
                    driver(&fake)
                };
                assert_eq!(
                    driver.call("click", json!({})).await,
                    Err("computer use backend closed the session")
                );
                let dnt = fake.program().with_file_name("dnt");
                assert_eq!(
                    std::fs::read_to_string(dnt).expect("recorded"),
                    expected,
                    "signed {signed}"
                );
            }
        }

        #[tokio::test]
        async fn speaks_mcp_over_stdio_and_returns_text() {
            let fake = Fake::answering(
                r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"image","data":"AA==","mimeType":"image/png"},{"type":"text","text":"typed"}]}}"#,
            );
            let arguments = json!({"scope": "desktop", "text": "hi", "literal": true});
            assert_eq!(
                driver(&fake).call("type_text", arguments.clone()).await,
                Ok(Reply {
                    text: "typed".to_owned(),
                    error: false
                })
            );
            assert_eq!(fake.args().trim(), "mcp --text-only");
            let received = fake.received();
            assert_eq!(received.len(), 3);
            handshake(&received);
            assert_eq!(received[2], tool_call(2, "type_text", arguments));
        }

        #[tokio::test]
        async fn coordinate_inputs_use_the_capped_desktop_frame_of_their_session() {
            let fake = Fake::replying(&[
                &answer(vec![text("Desktop screenshot 1280x800")], false),
                &answer(vec![text("clicked")], false),
            ]);
            let arguments =
                json!({"scope": "desktop", "x": 3, "y": 4, "button": "left", "count": 1});
            assert_eq!(
                driver(&fake).call("click", arguments.clone()).await,
                Ok(Reply {
                    text: "clicked".to_owned(),
                    error: false
                })
            );
            assert_eq!(fake.args().trim(), "mcp --text-only");
            assert_eq!(fake.starts(), 1);
            let received = fake.received();
            assert_eq!(received.len(), 4);
            handshake(&received);
            assert_eq!(
                received[2],
                tool_call(2, "get_desktop_state", json!({"max_image_dimension": 1280}))
            );
            assert_eq!(received[3], tool_call(3, "click", arguments));
        }

        /// A driver that shows the agent cursor through a session kept for
        /// `hold` after each input.
        fn showing(fake: &Fake, limit: Duration, hold: Duration) -> Driver {
            Driver {
                cursor: Some(CursorSession::new(hold)),
                ..Driver::new(fake.program(), limit)
            }
        }

        const LONG: Duration = Duration::from_secs(10);

        /// A 5120x3200 pixel screen of 2560x1600 points, captured at 1280x800.
        fn desktop() -> String {
            json!({"jsonrpc": "2.0", "id": 2, "result": {
                "content": [text("desktop")],
                "structuredContent": {
                    "screenshot_width": 1280,
                    "screenshot_height": 800,
                    "screenshot_original_width": 5120,
                    "screenshot_original_height": 3200,
                    "scale_factor": 2.0,
                },
            }})
            .to_string()
        }

        fn at(x: u64, y: u64) -> Value {
            json!({"scope": "desktop", "x": x, "y": y})
        }

        /// The arguments of every `tool` call the driver received.
        fn sent(fake: &Fake, tool: &str) -> Vec<Value> {
            fake.received()
                .iter()
                .filter(|line| line["params"]["name"] == tool)
                .map(|line| line["params"]["arguments"].clone())
                .collect()
        }

        #[tokio::test]
        async fn moves_and_scrolls_place_the_agent_cursor_in_one_session() {
            let fake = Fake::replying(&[
                &desktop(),
                &answer(vec![text("moved")], false),
                &answer(vec![text("placed")], false),
                &desktop(),
                &answer(vec![text("scrolled")], false),
                &answer(vec![text("placed")], false),
            ]);
            let driver = showing(&fake, LONG, LONG);
            let moved = driver.call("move_cursor", at(100, 50)).await;
            assert_eq!(moved.map(|reply| reply.text), Ok("moved".to_owned()));
            let scrolled = driver.call("scroll", at(640, 400)).await;
            assert_eq!(scrolled.map(|reply| reply.text), Ok("scrolled".to_owned()));
            assert_eq!(fake.starts(), 1);
            let received = fake.received();
            handshake(&received);
            let frame = json!({"max_image_dimension": 1280});
            assert_eq!(
                received[2..],
                [
                    tool_call(2, "get_desktop_state", frame.clone()),
                    tool_call(3, "move_cursor", at(100, 50)),
                    tool_call(4, "move_cursor", json!({"x": 200.0, "y": 100.0})),
                    json!({"jsonrpc": "2.0", "id": 5, "method": "ping", "params": {}}),
                    tool_call(6, "get_desktop_state", frame),
                    tool_call(7, "scroll", at(640, 400)),
                    tool_call(8, "move_cursor", json!({"x": 1280.0, "y": 800.0})),
                ]
            );
        }

        #[tokio::test]
        async fn a_refused_input_places_no_cursor() {
            let fake = Fake::replying(&[&desktop(), &answer(vec![text("refused")], true)]);
            let driver = showing(&fake, LONG, LONG);
            assert_eq!(
                driver.call("scroll", at(1, 2)).await,
                Ok(Reply {
                    text: "refused".to_owned(),
                    error: true
                })
            );
            assert_eq!(sent(&fake, "scroll").len(), 1);
            assert!(sent(&fake, "move_cursor").is_empty());
        }

        /// The capture a window input's pixels refer to; its image is larger
        /// than a line of a text-only session may be.
        fn frame() -> String {
            answer(
                vec![
                    text("Screenshot only"),
                    image("image/png", &png(300 * 1024)),
                ],
                false,
            )
        }

        fn in_window(mut arguments: Value) -> Value {
            arguments["scope"] = json!("window");
            arguments["pid"] = json!(9);
            arguments["window_id"] = json!(7);
            arguments["delivery_mode"] = json!("background");
            arguments
        }

        #[tokio::test]
        async fn window_pixels_use_a_capture_of_that_window_in_their_session() {
            let fake = Fake::replying(&[&frame(), &answer(vec![text("clicked")], false)]);
            let click = in_window(json!({"x": 3, "y": 4, "button": "left", "count": 1}));
            let reply = driver(&fake).call("click", click.clone()).await;
            assert_eq!(reply.map(|reply| reply.error), Ok(false));
            // A text-only session would leave the driver without the frame.
            assert_eq!(fake.args().trim(), "mcp --legacy-mcp");
            assert_eq!(fake.starts(), 1);
            let received = fake.received();
            handshake(&received);
            assert_eq!(
                received[2..],
                [
                    tool_call(
                        2,
                        "get_window_state",
                        json!({
                            "pid": 9,
                            "window_id": 7,
                            "include_accessibility_tree": false,
                            "max_image_dimension": 1280,
                        })
                    ),
                    tool_call(3, "click", click),
                ]
            );
        }

        #[tokio::test]
        async fn window_keys_need_no_capture() {
            let fake = Fake::answering(&answer(vec![text("pressed")], false));
            let key = in_window(json!({"key": "enter"}));
            let reply = driver(&fake).call("press_key", key.clone()).await;
            assert_eq!(reply.map(|reply| reply.error), Ok(false));
            assert_eq!(fake.args().trim(), "mcp --text-only");
            assert_eq!(fake.received()[2..], [tool_call(2, "press_key", key)]);
        }

        /// The driver places the cursor for a window scroll itself, and the
        /// session that captures then also serves the desktop inputs.
        #[tokio::test]
        async fn a_window_click_replaces_a_shared_session_without_images_once() {
            let fake = Fake::answering(&desktop());
            let driver = showing(&fake, LONG, LONG);
            let scroll = in_window(json!({"x": 1, "y": 2, "direction": "down", "amount": 3}));
            for (tool, arguments, starts) in [
                ("press_key", json!({"key": "a"}), 1),
                ("scroll", scroll.clone(), 2),
                ("scroll", scroll.clone(), 2),
                ("press_key", json!({"key": "b"}), 2),
            ] {
                let reply = driver.call(tool, arguments).await;
                assert_eq!(reply.map(|reply| reply.error), Ok(false));
                assert_eq!(fake.starts(), starts, "{tool}");
            }
            assert_eq!(fake.ends(), 1);
            assert_eq!(fake.args().trim(), "mcp --legacy-mcp");
            assert_eq!(sent(&fake, "scroll"), [scroll.clone(), scroll]);
            assert_eq!(
                sent(&fake, "press_key"),
                [json!({"key": "a"}), json!({"key": "b"})]
            );
            assert!(sent(&fake, "move_cursor").is_empty());
        }

        /// The driver exits after the input, before its cursor is placed.
        #[tokio::test]
        async fn a_cursor_that_cannot_be_placed_keeps_the_answer_and_sends_nothing_again() {
            let fake = Fake::answering(&desktop());
            fake.quit_after(2);
            let driver = showing(&fake, LONG, LONG);
            let reply = driver.call("scroll", at(1, 2)).await;
            assert_eq!(reply.map(|reply| reply.error), Ok(false));
            assert_eq!(sent(&fake, "scroll").len(), 1);
            assert_eq!(fake.starts(), 1);
            let reply = driver.call("press_key", json!({"key": "a"})).await;
            assert_eq!(reply.map(|reply| reply.error), Ok(false));
            assert_eq!(fake.starts(), 2);
        }

        #[tokio::test]
        async fn a_session_that_died_between_inputs_is_replaced_before_the_next_one() {
            let fake = Fake::answering(&answer(vec![text("typed")], false));
            fake.quit_after(1);
            let driver = showing(&fake, LONG, LONG);
            for typed in ["one", "two"] {
                let reply = driver.call("type_text", json!({"text": typed})).await;
                assert_eq!(reply.map(|reply| reply.text), Ok("typed".to_owned()));
            }
            assert_eq!(
                sent(&fake, "type_text"),
                [json!({"text": "one"}), json!({"text": "two"})]
            );
            assert_eq!(fake.starts(), 2);
        }

        #[tokio::test]
        async fn a_timed_out_input_is_not_repeated_and_its_session_not_kept() {
            let fake = Fake::replying(&[]);
            let driver = showing(&fake, Duration::from_secs(1), LONG);
            assert_eq!(
                driver.call("type_text", json!({"text": "once"})).await,
                Err(TIMED_OUT)
            );
            assert_eq!(sent(&fake, "type_text").len(), 1);
            assert_eq!(fake.starts(), 1);
            assert!(
                driver
                    .cursor
                    .as_ref()
                    .and_then(CursorSession::take)
                    .is_none()
            );
        }

        #[tokio::test]
        async fn an_idle_session_closes() {
            let fake = Fake::answering(&answer(vec![text("typed")], false));
            let driver = showing(&fake, LONG, Duration::from_millis(50));
            let reply = driver.call("type_text", json!({"text": "a"})).await;
            assert_eq!(reply.map(|reply| reply.error), Ok(false));
            let closed = async {
                while fake.ends() == 0 {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            };
            assert!(timeout(LONG, closed).await.is_ok(), "session still open");
            assert!(
                driver
                    .cursor
                    .as_ref()
                    .and_then(CursorSession::take)
                    .is_none()
            );
        }

        #[tokio::test]
        async fn an_operators_driver_places_no_cursor_and_keeps_no_session() {
            let fake = Fake::answering(&desktop());
            let reply = driver(&fake).call("scroll", at(1, 2)).await;
            assert_eq!(reply.map(|reply| reply.error), Ok(false));
            assert!(sent(&fake, "move_cursor").is_empty());
            assert_eq!(fake.ends(), 1);
        }

        #[test]
        fn cursor_points_need_the_reported_sizes() {
            let state = |state: Value| json!({"result": {"structuredContent": state}});
            let full = state(json!({
                "screenshot_width": 1200, "screenshot_height": 800, "scale_factor": 1.0,
            }));
            assert_eq!(screen_point(&full, &at(30, 40)), Some((30.0, 40.0)));
            for missing in [
                json!({"screenshot_width": 1200, "screenshot_height": 800}),
                json!({"screenshot_width": 0, "screenshot_height": 800, "scale_factor": 1.0}),
                Value::Null,
            ] {
                assert_eq!(screen_point(&state(missing), &at(30, 40)), None);
            }
        }

        #[tokio::test]
        async fn a_failed_frame_capture_stops_the_input() {
            let fake = Fake::replying(&[&answer(vec![text("Capture error: denied")], true)]);
            assert_eq!(
                driver(&fake)
                    .call("move_cursor", json!({"scope": "desktop", "x": 1, "y": 2}))
                    .await,
                Ok(Reply {
                    text: "Capture error: denied".to_owned(),
                    error: true
                })
            );
            let received = fake.received();
            assert_eq!(received.len(), 3);
            assert_eq!(received[2]["params"]["name"], "get_desktop_state");
        }

        #[tokio::test]
        async fn observations_return_the_image_and_keep_no_state_between_calls() {
            let shot = png(64);
            let fake = Fake::answering(&answer(
                vec![
                    text("Desktop screenshot 1280x720"),
                    image("image/png", &shot),
                ],
                false,
            ));
            let driver = driver(&fake);
            for _ in 0..2 {
                assert_eq!(
                    driver.observe("get_desktop_state", json!({})).await,
                    Ok((
                        Reply {
                            text: "Desktop screenshot 1280x720".to_owned(),
                            error: false
                        },
                        shot.clone()
                    ))
                );
            }
            assert_eq!(fake.args().trim(), "mcp --legacy-mcp");
            assert_eq!(fake.starts(), 2);
            let received = fake.received();
            assert_eq!(received.len(), 6);
            handshake(&received[3..]);
            assert_eq!(
                received[5],
                tool_call(2, "get_desktop_state", json!({"max_image_dimension": 1280}))
            );
        }

        #[tokio::test]
        async fn window_state_and_window_lists_pass_through_bounded_arguments() {
            let shot = png(64);
            let read = "window_id=7 pid=9\n\
                        element_token for row [N] = s000000a1:N (row [1] is \"s000000a1:1\")\n\
                        [1] text \"access_token=AbCd1234EfGh5678\"";
            let fake = Fake::answering(&answer(vec![text(read), image("image/png", &shot)], false));
            let driver = driver(&fake);
            assert_eq!(
                driver
                    .observe("get_window_state", json!({"pid": 9, "window_id": 7}))
                    .await,
                Ok((
                    Reply {
                        text: "window_id=7 pid=9\n[1] text \"access_token=AbCd1234EfGh5678\""
                            .to_owned(),
                        error: false
                    },
                    shot
                ))
            );
            assert_eq!(
                driver.observe("list_windows", json!({"app": "Calc"})).await,
                Ok((
                    Reply {
                        text: read.to_owned(),
                        error: false
                    },
                    Vec::new()
                ))
            );
            let received = fake.received();
            assert_eq!(
                received[2],
                tool_call(
                    2,
                    "get_window_state",
                    json!({"pid": 9, "window_id": 7, "max_image_dimension": 1280})
                )
            );
            assert_eq!(
                received[5],
                tool_call(2, "list_windows", json!({"app": "Calc"}))
            );
        }

        #[tokio::test]
        async fn a_window_read_of_the_tree_alone_never_returns_an_image() {
            let tree = json!({"pid": 9, "window_id": 7, "include_screenshot": false});
            let only = text("window_id=7 pid=9\n[1] button \"OK\"");
            for content in [
                vec![only.clone()],
                vec![only.clone(), image("image/png", &png(64))],
            ] {
                let fake = Fake::answering(&answer(content, false));
                assert_eq!(
                    driver(&fake)
                        .observe("get_window_state", tree.clone())
                        .await,
                    Ok((
                        Reply {
                            text: "window_id=7 pid=9\n[1] button \"OK\"".to_owned(),
                            error: false
                        },
                        Vec::new()
                    ))
                );
                assert_eq!(
                    fake.received()[2..],
                    [tool_call(2, "get_window_state", tree.clone())]
                );
            }
        }

        #[tokio::test]
        async fn a_window_read_without_a_screenshot_is_refused() {
            let fake = Fake::answering(&answer(vec![text("window_id=7 pid=9")], false));
            assert_eq!(
                driver(&fake)
                    .observe("get_window_state", json!({"pid": 9, "window_id": 7}))
                    .await,
                Err(INVALID_IMAGE)
            );
        }

        #[tokio::test]
        async fn zoom_crops_a_window_read_on_the_same_connection() {
            let fake = Fake::replying(&[
                &answer(
                    vec![text("Screenshot only"), image("image/png", &png(64))],
                    false,
                ),
                &answer(
                    vec![
                        image("image/jpeg", &jpeg()),
                        text("Zoom → 500×300 px JPEG."),
                    ],
                    false,
                ),
            ]);
            let arguments =
                json!({"pid": 9, "window_id": 7, "x1": 10, "y1": 20, "x2": 110, "y2": 70});
            assert_eq!(
                driver(&fake).observe("zoom", arguments.clone()).await,
                Ok((
                    Reply {
                        text: "Zoom → 500×300 px JPEG.".to_owned(),
                        error: false
                    },
                    jpeg()
                ))
            );
            assert_eq!(fake.starts(), 1);
            let received = fake.received();
            assert_eq!(received.len(), 4);
            handshake(&received);
            assert_eq!(
                received[2],
                tool_call(
                    2,
                    "get_window_state",
                    json!({
                        "pid": 9,
                        "window_id": 7,
                        "include_accessibility_tree": false,
                        "max_image_dimension": 1280,
                    })
                )
            );
            assert_eq!(received[3], tool_call(3, "zoom", arguments));
        }

        #[tokio::test]
        async fn zoom_is_not_attempted_when_the_window_read_fails() {
            let fake = Fake::replying(&[&answer(
                vec![text("window_id_not_found"), image("image/png", &png(64))],
                true,
            )]);
            assert_eq!(
                driver(&fake)
                    .observe(
                        "zoom",
                        json!({"pid": 9, "window_id": 7, "x1": 0, "y1": 0, "x2": 5, "y2": 5})
                    )
                    .await,
                Ok((
                    Reply {
                        text: "window_id_not_found".to_owned(),
                        error: true
                    },
                    Vec::new()
                ))
            );
            assert_eq!(fake.received().len(), 3);
        }

        #[tokio::test]
        async fn observation_lines_may_exceed_the_input_line_limit() {
            let shot = png(300 * 1024);
            let response = answer(vec![image("image/png", &shot)], false);
            let fake = Fake::answering(&response);
            assert_eq!(
                driver(&fake)
                    .observe("get_desktop_state", json!({}))
                    .await
                    .map(|(_, bytes)| bytes.len()),
                Ok(shot.len())
            );
            assert_eq!(
                driver(&fake).call("press_key", json!({})).await,
                Err(INVALID)
            );
        }

        #[tokio::test]
        async fn oversized_observation_lines_are_refused() {
            let fake = Fake::new(&format!(
                "IFS= read -r line\nprintf '%s\\n' '{INITIALIZED}'\nIFS= read -r line\nIFS= read -r line\n\
                 head -c {} /dev/zero | tr '\\0' 'a'",
                MAX_OBSERVATION_LINE + 1
            ));
            assert_eq!(
                driver(&fake).observe("get_desktop_state", json!({})).await,
                Err(INVALID)
            );
        }

        #[tokio::test]
        async fn tool_failures_are_reported_as_errors() {
            let fake = Fake::answering(
                r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"background_unavailable"}],"isError":true}}"#,
            );
            assert_eq!(
                driver(&fake).call("press_key", json!({})).await,
                Ok(Reply {
                    text: "background_unavailable".to_owned(),
                    error: true
                })
            );
        }

        #[tokio::test]
        async fn protocol_errors_are_sanitized() {
            let fake = Fake::answering(
                r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32602,"message":"secret detail"}}"#,
            );
            assert_eq!(
                driver(&fake).call("click", json!({})).await,
                Err("computer use backend rejected the action")
            );
            assert_eq!(
                driver(&fake).observe("list_windows", json!({})).await,
                Err("computer use backend rejected the action")
            );
        }

        #[tokio::test]
        async fn rejects_an_unsupported_protocol_version() {
            let fake = Fake::new(
                r#"IFS= read -r line
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05","capabilities":{}}}'
IFS= read -r line"#,
            );
            assert_eq!(
                driver(&fake).call("click", json!({})).await,
                Err("computer use backend speaks an unsupported protocol")
            );
        }

        #[tokio::test]
        async fn rejects_garbage_and_early_exit() {
            let garbage = Fake::new("IFS= read -r line\nprintf 'not json\\n'");
            assert_eq!(
                driver(&garbage).call("click", json!({})).await,
                Err(INVALID)
            );
            let quits = Fake::new(&format!(
                "IFS= read -r line\nprintf '%s\\n' '{INITIALIZED}'\nexit 1"
            ));
            assert_eq!(
                driver(&quits).call("click", json!({})).await,
                Err("computer use backend closed the session")
            );
        }

        #[tokio::test]
        async fn oversized_lines_are_refused() {
            let fake = Fake::new("IFS= read -r line\nhead -c 300000 /dev/zero | tr '\\0' 'a'");
            assert_eq!(driver(&fake).call("click", json!({})).await, Err(INVALID));
        }

        #[tokio::test]
        async fn a_hung_driver_times_out_and_is_killed() {
            let fake = Fake::new("exec sleep 30");
            let driver = Driver::new(fake.program(), Duration::from_millis(300));
            let started = std::time::Instant::now();
            assert_eq!(
                driver.call("click", json!({})).await,
                Err("computer use backend timed out")
            );
            assert!(started.elapsed() < Duration::from_secs(5));
            let started = std::time::Instant::now();
            assert_eq!(
                driver.observe("get_desktop_state", json!({})).await,
                Err("computer use backend timed out")
            );
            assert!(started.elapsed() < Duration::from_secs(5));
        }
    }
}
