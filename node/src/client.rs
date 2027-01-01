//! The engine link: pairing links, the protected state file, the transport
//! policy, and the outbound session that serves MCP tasks and screen streams.
//!
//! The node never listens. It pairs once over `POST /api/pair` and then keeps
//! one outbound WebSocket to `<engine>/node`:
//!
//! - `https`/`wss` is verified against the operating system trust store
//!   (`SSL_CERT_FILE` and `SSL_CERT_DIR` override it on Unix).
//! - Plain `http`/`ws` is accepted only on a trusted local network: the name
//!   `localhost`, which must resolve to loopback addresses only, or a
//!   loopback, private IPv4, link-local, or IPv6 unique-local IP literal. It
//!   is the engine's own rule for pairing links and is not safe on a hostile
//!   network.
//! - No proxy is used and no redirect is followed: pairing needs a `200` and
//!   the link a `101`.
//!
//! The node key lives only in the state file and the `auth` frame; it is
//! never logged or passed to a child process. A node run by the desktop app
//! has no state file (see [`crate::managed`]).
//!
//! The computer's host name (see [`crate::host`]) is the node's default name
//! in the app. It is sent only in the `auth` frame, beside the node key, and
//! only to an engine that announces [`wire::HOSTNAME_HEADER`] when it accepts
//! the link; older engines refuse the field. The pairing request never
//! carries it. The `mcp` scope is likewise offered only to an engine that
//! announces [`wire::MCP_HEADER`]; an older one gets the other scopes.

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Bytes;
use hyper::{Request, StatusCode, header};
use hyper_util::rt::TokioIo;
use rustls::pki_types::ServerName;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::{Semaphore, mpsc, oneshot, watch};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tokio_rustls::TlsConnector;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use url::{Host, Position, Url};

use crate::mcp::Computer;
use crate::ops::Root;
use crate::relay::{Programs, Relay};
use crate::screen::Screen;
use crate::wire::{self, Frame};

mod providers;

/// Scopes offered when `CROFFLE_NODE_SCOPES` is unset: `shell`, `files`, and
/// `mcp`, plus `screen` on macOS, where the node serves its own screen.
/// `browser` is never among them. The engine still has to grant each one.
pub const DEFAULT_SCOPES: u32 = if cfg!(target_os = "macos") {
    wire::SHELL | wire::FILES | wire::MCP | wire::SCREEN
} else {
    wire::SHELL | wire::FILES | wire::MCP
};
/// Node tool tasks served at once per link; more get a "node busy" error.
/// Requests to MCP servers have limits of their own.
pub const MAX_TASKS: usize = 4;
/// Live views of a browser answered at once per link, beside those. They wait
/// about a second each and must not keep tasks out.
pub const MAX_WATCHES: usize = 16;
/// Shortest and longest wait before reconnecting after a failure.
pub const BACKOFF_MIN: Duration = Duration::from_secs(1);
pub const BACKOFF_MAX: Duration = Duration::from_secs(60);
/// Longest pairing link accepted on stdin, without the line break.
pub const MAX_LINK_BYTES: usize = 2048;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const PAIR_TIMEOUT: Duration = Duration::from_secs(15);
const READY_TIMEOUT: Duration = Duration::from_secs(10);
const PING_INTERVAL: Duration = Duration::from_secs(20);
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
const OUTBOUND_QUEUE: usize = 32;
/// How long [`Status::Busy`] outlasts the last task: most take only
/// milliseconds, too short to be seen.
const BUSY_LINGER: Duration = Duration::from_secs(1);
const MAX_STATE_BYTES: u64 = 4096;
const MAX_RESPONSE_BYTES: usize = 4096;

const BAD_LINK: &str = "invalid pairing link: expected <origin>/#pair=<token>";
const BAD_ENGINE: &str = "invalid engine URL: expected a bare http or https origin";
const PLAIN_HTTP: &str =
    "plain http is allowed only for localhost or a loopback, private, or link-local IP address";
const BAD_SCOPES: &str =
    "invalid CROFFLE_NODE_SCOPES: use none or a comma list of shell, files, screen, browser, mcp";
const BAD_STATE: &str = "the state file is not a valid Croffle node state";
const UNREACHABLE: &str = "could not connect to the engine";
const PAIR_FAILED: &str = "pairing request failed";
const BAD_RESPONSE: &str = "the engine sent an invalid pairing response";
const PROTOCOL: &str = "the engine broke the node protocol";
const ALREADY_PAIRED: &str = "this node is already paired; run it in the background with \
                              `croffle daemon install`, or, to pair it again, remove the node \
                              in the app, delete the state file, and run `croffle pair`";
const NOT_ABSOLUTE: &str = "CROFFLE_NODE_STATE must be an absolute file path";
const LOST: &str = "the link to the engine was lost";

/// Parses `CROFFLE_NODE_SCOPES`: unset means [`DEFAULT_SCOPES`], `none` means
/// no scope, otherwise a comma list of distinct `shell`, `files`, `screen`,
/// `browser`, `mcp`.
pub fn parse_scopes(text: Option<&str>) -> Result<u32, &'static str> {
    let Some(text) = text else {
        return Ok(DEFAULT_SCOPES);
    };
    if text == "none" {
        return Ok(0);
    }
    let mut scopes = 0;
    for name in text.split(',') {
        let bit = match name {
            "shell" => wire::SHELL,
            "files" => wire::FILES,
            "screen" => wire::SCREEN,
            "browser" => wire::BROWSER,
            "mcp" => wire::MCP,
            _ => return Err(BAD_SCOPES),
        };
        if scopes & bit != 0 {
            return Err(BAD_SCOPES);
        }
        scopes |= bit;
    }
    Ok(scopes)
}

/// Human-readable scope list, `none` for zero.
pub fn scope_names(scopes: u32) -> String {
    let names: Vec<&str> = [
        (wire::SHELL, "shell"),
        (wire::FILES, "files"),
        (wire::SCREEN, "screen"),
        (wire::BROWSER, "browser"),
        (wire::MCP, "mcp"),
    ]
    .into_iter()
    .filter(|(bit, _)| scopes & bit != 0)
    .map(|(_, name)| name)
    .collect();
    if names.is_empty() {
        "none".to_owned()
    } else {
        names.join(",")
    }
}

/// A validated engine origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Engine {
    url: Url,
}

impl Engine {
    /// Parses a bare origin such as `https://engine.example.com`.
    pub fn parse(origin: &str) -> Result<Self, &'static str> {
        Self::checked(Url::parse(origin).map_err(|_| BAD_ENGINE)?)
    }

    fn checked(url: Url) -> Result<Self, &'static str> {
        let bare = url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none()
            && url.host().is_some();
        if !bare {
            return Err(BAD_ENGINE);
        }
        match url.scheme() {
            "https" => Ok(Self { url }),
            "http" if trusted_plain(url.host()) => Ok(Self { url }),
            "http" => Err(PLAIN_HTTP),
            _ => Err(BAD_ENGINE),
        }
    }

    /// The origin as `scheme://host[:port]`.
    pub fn origin(&self) -> String {
        self.url.origin().ascii_serialization()
    }

    fn tls(&self) -> bool {
        self.url.scheme() == "https"
    }

    /// `host[:port]` for the `Host` header.
    fn authority(&self) -> &str {
        &self.url[Position::BeforeHost..Position::AfterPort]
    }

    fn socket_url(&self) -> String {
        let scheme = if self.tls() { "wss" } else { "ws" };
        format!("{scheme}://{}/node", self.authority())
    }
}

/// Splits a pairing link `<origin>/#pair=<token>` into the engine and token.
pub fn parse_link(link: &str) -> Result<(Engine, String), &'static str> {
    let mut url = Url::parse(link).map_err(|_| BAD_LINK)?;
    let token = url
        .fragment()
        .and_then(|fragment| fragment.strip_prefix("pair="))
        .filter(|token| is_secret(token))
        .ok_or(BAD_LINK)?
        .to_owned();
    url.set_fragment(None);
    Ok((Engine::checked(url)?, token))
}

const UNREADABLE_LINK: &str = "expected one pairing link line <origin>/#pair=<token>";
/// Most bytes read for a link, including surrounding whitespace.
const MAX_LINK_INPUT: u64 = MAX_LINK_BYTES as u64 + 64;

/// Reads all of `input`, a pipe or file, which must hold exactly one link
/// line. Surrounding whitespace, such as the line break a clipboard tool or
/// PowerShell adds, is ignored.
pub fn read_link(input: impl Read) -> Result<String, &'static str> {
    let mut raw = Vec::new();
    input
        .take(MAX_LINK_INPUT + 1)
        .read_to_end(&mut raw)
        .map_err(|_| UNREADABLE_LINK)?;
    clean_link(&raw)
}

/// Reads one link line from a terminal: up to the first line break, without
/// waiting for the end of input. Ctrl-D on a non-empty line also ends it.
pub fn read_link_line(input: impl BufRead) -> Result<String, &'static str> {
    let mut raw = Vec::new();
    input
        .take(MAX_LINK_INPUT + 1)
        .read_until(b'\n', &mut raw)
        .map_err(|_| UNREADABLE_LINK)?;
    clean_link(&raw)
}

/// The link in `raw` without surrounding ASCII whitespace; anything else
/// that is not a visible character, such as a second line, is refused, and
/// so is input cut at the read bound.
fn clean_link(raw: &[u8]) -> Result<String, &'static str> {
    if raw.len() as u64 > MAX_LINK_INPUT {
        return Err(UNREADABLE_LINK);
    }
    let line = std::str::from_utf8(raw)
        .map_err(|_| UNREADABLE_LINK)?
        .trim_ascii();
    let clean = !line.is_empty()
        && line.len() <= MAX_LINK_BYTES
        && !line.chars().any(|c| c.is_whitespace() || c.is_control());
    if clean {
        Ok(line.to_owned())
    } else {
        Err(UNREADABLE_LINK)
    }
}

/// Exactly 64 lowercase hex characters: the engine's token and key form.
pub(crate) fn is_secret(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn trusted_plain(host: Option<Host<&str>>) -> bool {
    match host {
        Some(Host::Domain(domain)) => domain == "localhost",
        Some(Host::Ipv4(ip)) => local_ip(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => local_ip(IpAddr::V6(ip)),
        None => false,
    }
}

/// Loopback, private IPv4, link-local, or IPv6 unique-local.
fn local_ip(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

/// The paired identity: engine origin, node id, and node key.
#[derive(Clone, PartialEq, Eq)]
pub struct State {
    engine: Engine,
    id: i64,
    key: String,
}

impl fmt::Debug for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("State")
            .field("engine", &self.engine.origin())
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    engine: String,
    id: i64,
    key: String,
}

impl State {
    /// Validates a node identity.
    pub fn new(engine: Engine, id: i64, key: String) -> Result<Self, &'static str> {
        if id > 0 && is_secret(&key) {
            Ok(Self { engine, id, key })
        } else {
            Err(BAD_STATE)
        }
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn id(&self) -> i64 {
        self.id
    }

    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    /// Checks that `path` is a usable new state file: absolute, in an
    /// existing directory that only its owner can write, and not existing.
    pub fn check_new(path: &Path) -> Result<(), &'static str> {
        new_state_dir(path).map(|_| ())
    }

    /// Writes a fresh state file, readable only by its owner: mode 0600 on
    /// Unix; on Windows it inherits the owner-only access list checked on
    /// its directory. The content is written to a private temporary file
    /// and then linked into place, so the file appears complete or not at
    /// all and is never replaced.
    pub fn save(&self, path: &Path) -> Result<(), &'static str> {
        const WRITE_FAILED: &str = "could not write the state file";
        let dir = new_state_dir(path)?;
        let stored = serde_json::to_vec(&Stored {
            engine: self.engine.origin(),
            id: self.id,
            key: self.key.clone(),
        })
        .map_err(|_| WRITE_FAILED)?;
        let mut temp = path.as_os_str().to_owned();
        temp.push(format!(".{}.tmp", std::process::id()));
        let temp = PathBuf::from(temp);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temp).map_err(|_| WRITE_FAILED)?;
        let written = file
            .write_all(&stored)
            .and_then(|()| file.sync_all())
            .and_then(|()| fs::hard_link(&temp, path));
        drop(file);
        let removed = fs::remove_file(&temp);
        match written {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                return Err(ALREADY_PAIRED);
            }
            Err(_) => return Err(WRITE_FAILED),
            Ok(()) => removed.map_err(|_| WRITE_FAILED)?,
        }
        // Persist the new directory entry; not every platform can open a
        // directory for syncing, and the file itself is already synced.
        if let Ok(dir) = File::open(dir) {
            dir.sync_all().map_err(|_| WRITE_FAILED)?;
        }
        Ok(())
    }

    /// Reads a state file, refusing symlinks, non-regular files, and (on
    /// Unix) any permission for group or others.
    pub fn load(path: &Path) -> Result<Self, &'static str> {
        let raw = read_private(path, MAX_STATE_BYTES).map_err(|refused| match refused {
            Refused::Missing => "no state file; pair first with `croffle pair`",
            Refused::Unreadable => "could not read the state file",
            Refused::NotRegular => "the state file must be a regular file, not a link",
            #[cfg(unix)]
            Refused::Loose => "the state file must be accessible only by its owner (chmod 600)",
            Refused::TooLarge => BAD_STATE,
            Refused::Place(message) => message,
        })?;
        let stored: Stored = serde_json::from_slice(&raw).map_err(|_| BAD_STATE)?;
        Self::new(Engine::parse(&stored.engine)?, stored.id, stored.key)
    }
}

/// Why [`read_private`] refused a file.
pub(crate) enum Refused {
    /// The file or its directory does not exist.
    Missing,
    Unreadable,
    NotRegular,
    /// Group or others have some permission.
    #[cfg(unix)]
    Loose,
    TooLarge,
    /// Where the file is, or who may access it there, is not acceptable.
    Place(&'static str),
}

/// Reads the state file, or another secret file beside it: a regular file of
/// at most `limit` bytes that only its owner can access, in a directory that
/// passes [`state_dir`].
pub(crate) fn read_private(path: &Path, limit: u64) -> Result<Vec<u8>, Refused> {
    if !path.is_absolute() {
        return Err(Refused::Place(NOT_ABSOLUTE));
    }
    // A missing directory also means the node was never paired here.
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            Refused::Missing
        } else {
            Refused::Unreadable
        }
    })?;
    state_dir(path).map_err(Refused::Place)?;
    if !metadata.is_file() {
        return Err(Refused::NotRegular);
    }
    #[cfg(windows)]
    {
        if crate::acl::is_reparse(&metadata) {
            return Err(Refused::Place(crate::acl::LINKED));
        }
        crate::acl::check(path, crate::acl::Mode::Existing).map_err(Refused::Place)?;
    }
    let file = File::open(path).map_err(|_| Refused::Unreadable)?;
    let opened = file.metadata().map_err(|_| Refused::Unreadable)?;
    if !opened.is_file() || opened.len() > limit {
        return Err(Refused::TooLarge);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // The opened file must be the one checked above, not a link
        // swapped in between.
        if (opened.dev(), opened.ino()) != (metadata.dev(), metadata.ino()) {
            return Err(Refused::NotRegular);
        }
        if opened.permissions().mode() & 0o077 != 0 {
            return Err(Refused::Loose);
        }
    }
    let mut raw = Vec::new();
    file.take(limit)
        .read_to_end(&mut raw)
        .map_err(|_| Refused::Unreadable)?;
    Ok(raw)
}

/// The directory of a state file path that must not exist yet.
fn new_state_dir(path: &Path) -> Result<&Path, &'static str> {
    let dir = state_dir(path)?;
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(dir),
        _ => Err(ALREADY_PAIRED),
    }
}

/// The directory of an absolute state file path.
fn state_parent(path: &Path) -> Result<&Path, &'static str> {
    if !path.is_absolute() || path.file_name().is_none() {
        return Err(NOT_ABSOLUTE);
    }
    path.parent().ok_or(NOT_ABSOLUTE)
}

/// The directory of a state file path, which must be absolute and private,
/// so nobody else can swap the file: on Unix writable only by its owner; on
/// Windows not a reparse point and with an owner-only access list.
fn state_dir(path: &Path) -> Result<&Path, &'static str> {
    let dir = state_parent(path)?;
    let metadata = fs::metadata(dir).map_err(|_| "the state file's directory does not exist")?;
    if !metadata.is_dir() {
        return Err("the state file's directory does not exist");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o022 != 0 {
            return Err("the state file's directory must not be writable by group or others");
        }
    }
    #[cfg(windows)]
    {
        let link =
            fs::symlink_metadata(dir).map_err(|_| "could not inspect the state directory")?;
        if crate::acl::is_reparse(&link) {
            return Err(crate::acl::LINKED);
        }
        crate::acl::check(dir, crate::acl::Mode::Existing)?;
    }
    Ok(dir)
}

/// What the link is doing, for a parent process.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Status {
    /// No accepted link, or it was lost; the node retries by itself.
    Connecting,
    /// Accepted, with at least one usable scope.
    Ready,
    /// Accepted, but no scope is both granted and offered.
    Waiting,
    /// Serving a task, or did so within [`BUSY_LINGER`].
    Busy,
    /// The engine refused the key; the node ends.
    Rejected,
    /// The node could not start.
    Error,
}

/// Where a running node tells what it is doing.
enum Reports {
    /// Lines on stderr, naming the node by its id.
    Log { id: i64 },
    /// The latest status only, and nothing on stderr.
    Status(watch::Sender<Status>),
}

impl Reports {
    fn log(&self, message: &str) {
        if let Self::Log { .. } = self {
            eprintln!("croffle node: {message}");
        }
    }

    fn status(&self, status: Status) {
        if let Self::Status(current) = self {
            current.send_if_modified(|current| std::mem::replace(current, status) != status);
        }
    }

    fn connected(&self, engine: &Engine, effective: u32) {
        match self {
            Self::Log { id } => self.log(&format!(
                "connected to {} as node {id}; {}",
                engine.origin(),
                if effective == 0 {
                    "waiting for approval in the app".to_owned()
                } else {
                    format!("serving {}", scope_names(effective))
                }
            )),
            Self::Status(_) => self.status(if effective == 0 {
                Status::Waiting
            } else {
                Status::Ready
            }),
        }
    }
}

/// Everything `run` needs. No `Debug`, as it holds the node key.
pub struct Config {
    engine: Engine,
    key: String,
    root: Root,
    scopes: u32,
    computer: Computer,
    programs: Arc<Programs>,
    providers: croffle_provider::Registry,
    reports: Reports,
    updates: crate::update::Runtime,
}

impl Config {
    /// Loads the state file and checks the user's home folder and, when
    /// `scopes` offer MCP, the operator's stdio programs in
    /// `CROFFLE_NODE_MCP_STDIO`. `scopes` are the locally offered
    /// capabilities and `computer` the local Computer Use checked once for
    /// them (see [`Computer`]).
    pub fn new(state: &Path, scopes: u32, computer: Computer) -> Result<Self, &'static str> {
        let State { engine, id, key } = State::load(state)?;
        let providers = if engine.tls() && scopes & wire::MCP != 0 {
            croffle_provider::Registry::load(true)
        } else {
            Default::default()
        };
        Ok(Self {
            root: crate::managed::standalone_home(state)?,
            engine,
            key,
            scopes,
            computer,
            programs: Arc::new(Programs::from_env(scopes)?),
            providers,
            reports: Reports::Log { id },
            updates: crate::update::Runtime::new(true),
        })
    }

    /// A node of the desktop app: it offers exactly `scopes` in the checked
    /// `root`, whatever the engine grants, and tells what it is doing only
    /// through `status`. The programs that a node set up by hand names for
    /// MCP are not its own.
    pub(crate) fn managed(
        engine: Engine,
        key: String,
        root: Root,
        scopes: u32,
        status: watch::Sender<Status>,
    ) -> Self {
        Self {
            engine,
            key,
            root,
            scopes,
            computer: Computer::available(scopes),
            programs: Arc::default(),
            providers: Default::default(),
            reports: Reports::Status(status),
            updates: crate::update::Runtime::new(false),
        }
    }

    /// Local Computer Use; its `Display` is the start-up summary line.
    pub fn computer(&self) -> &Computer {
        &self.computer
    }
}

/// Byte stream to the engine: TCP, optionally wrapped in TLS.
trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}
type Stream = Box<dyn Io>;
type Socket = WebSocketStream<Stream>;

/// Opens a transport to the engine under the policy in the module docs.
async fn open(engine: &Engine) -> Result<Stream, &'static str> {
    let host = engine.url.host().ok_or(BAD_ENGINE)?;
    let port = engine.url.port_or_known_default().ok_or(BAD_ENGINE)?;
    let connect = async {
        let addrs: Vec<SocketAddr> = match host {
            Host::Ipv4(ip) => vec![SocketAddr::new(IpAddr::V4(ip), port)],
            Host::Ipv6(ip) => vec![SocketAddr::new(IpAddr::V6(ip), port)],
            Host::Domain(name) => tokio::net::lookup_host((name, port))
                .await
                .map_err(|_| "could not resolve the engine host")?
                .collect(),
        };
        if !engine.tls() && !plain_stays_local(&host, &addrs) {
            return Err(PLAIN_HTTP);
        }
        for addr in addrs {
            if let Ok(tcp) = TcpStream::connect(addr).await {
                return Ok(tcp);
            }
        }
        Err::<TcpStream, &'static str>(UNREACHABLE)
    };
    let tcp = timeout(CONNECT_TIMEOUT, connect)
        .await
        .map_err(|_| UNREACHABLE)??;
    tcp.set_nodelay(true).map_err(|_| UNREACHABLE)?;
    if !engine.tls() {
        return Ok(Box::new(tcp));
    }
    let name = match host {
        Host::Domain(name) => ServerName::try_from(name.to_owned()).map_err(|_| BAD_ENGINE)?,
        Host::Ipv4(ip) => ServerName::from(IpAddr::V4(ip)),
        Host::Ipv6(ip) => ServerName::from(IpAddr::V6(ip)),
    };
    let tls = timeout(
        HANDSHAKE_TIMEOUT,
        TlsConnector::from(tls_config()?).connect(name, tcp),
    )
    .await
    .map_err(|_| UNREACHABLE)?
    .map_err(|_| "TLS handshake with the engine failed (is its certificate trusted?)")?;
    Ok(Box::new(tls))
}

/// Whether plain HTTP may connect to `addrs`, resolved from `host`: the name
/// `localhost` must stay on this machine. IP literals already passed
/// `trusted_plain` when the engine was checked.
fn plain_stays_local(host: &Host<&str>, addrs: &[SocketAddr]) -> bool {
    match host {
        Host::Domain(_) => addrs
            .iter()
            .all(|addr| addr.ip().to_canonical().is_loopback()),
        Host::Ipv4(_) | Host::Ipv6(_) => true,
    }
}

/// TLS client settings over the operating system trust store, loaded once.
pub(crate) fn tls_config() -> Result<Arc<rustls::ClientConfig>, &'static str> {
    static CONFIG: LazyLock<Option<Arc<rustls::ClientConfig>>> = LazyLock::new(|| {
        let mut roots = rustls::RootCertStore::empty();
        roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
        if roots.is_empty() {
            return None;
        }
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .ok()?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Some(Arc::new(config))
    });
    CONFIG
        .clone()
        .ok_or("no trusted root certificates are available for TLS")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Paired {
    id: i64,
    key: String,
    kind: String,
}

/// Redeems a pairing link for a node and returns the new identity. The request
/// names the expected kind `node`, so the engine refuses a device link (like an
/// invalid one) without spending it; only a successful redemption spends it.
pub async fn pair(link: &str) -> Result<State, &'static str> {
    let (engine, token) = parse_link(link)?;
    pair_token(engine, &token).await
}

/// [`pair`] with the parts of a link; `token` must pass [`is_secret`].
pub(crate) async fn pair_token(engine: Engine, token: &str) -> Result<State, &'static str> {
    timeout(PAIR_TIMEOUT, redeem(engine, token))
        .await
        .map_err(|_| "pairing timed out")?
}

async fn redeem(engine: Engine, token: &str) -> Result<State, &'static str> {
    let io = TokioIo::new(open(&engine).await?);
    let (mut sender, connection) = hyper::client::conn::http1::handshake::<_, Full<Bytes>>(io)
        .await
        .map_err(|_| PAIR_FAILED)?;
    let driver = tokio::spawn(connection);
    let request = Request::post("/api/pair")
        .header(header::HOST, engine.authority())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Full::new(Bytes::from(format!(
            "{{\"token\":\"{token}\",\"kind\":\"node\"}}"
        ))))
        .map_err(|_| PAIR_FAILED)?;
    let answer = async {
        sender.ready().await.map_err(|_| PAIR_FAILED)?;
        let response = sender
            .send_request(request)
            .await
            .map_err(|_| PAIR_FAILED)?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED => {
                return Err(
                    "the pairing link is invalid, expired, already used, or not for a node; \
                     create a new node link in the app and try again",
                );
            }
            StatusCode::TOO_MANY_REQUESTS => {
                return Err("too many pairing attempts; wait a minute");
            }
            _ => return Err("the engine refused pairing"),
        }
        let body = Limited::new(response.into_body(), MAX_RESPONSE_BYTES)
            .collect()
            .await
            .map_err(|_| BAD_RESPONSE)?
            .to_bytes();
        let paired: Paired = serde_json::from_slice(&body).map_err(|_| BAD_RESPONSE)?;
        // The engine was asked for a node; any other kind is a broken answer.
        if paired.kind != "node" {
            return Err(BAD_RESPONSE);
        }
        State::new(engine, paired.id, paired.key).map_err(|_| BAD_RESPONSE)
    }
    .await;
    driver.abort();
    answer
}

/// How one link ended.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    /// Shutdown was requested.
    Shutdown,
    /// The engine refused this node (close code 1008).
    Rejected,
    /// A link that reached `ready` ended; reconnect promptly.
    Ended,
    /// The link failed; reconnect with backoff.
    Failed(&'static str),
}

/// Keeps the engine link up until `shutdown` turns true (returns `Ok`) or the
/// engine rejects the node key (returns `Err`). Failures before `ready`
/// back off from [`BACKOFF_MIN`] doubling to [`BACKOFF_MAX`]; a link that
/// reached `ready` resets the backoff, so a grant change, which makes the
/// engine close the link, is picked up after [`BACKOFF_MIN`].
///
/// Background commands go on while the link is down and are killed before
/// this returns.
pub async fn run(config: Config, mut shutdown: watch::Receiver<bool>) -> Result<(), &'static str> {
    let config = Arc::new(config);
    let ended = keep_linked(&config, &mut shutdown).await;
    crate::ops::close(&config.root).await;
    ended
}

async fn keep_linked(
    config: &Arc<Config>,
    shutdown: &mut watch::Receiver<bool>,
) -> Result<(), &'static str> {
    let mut backoff = BACKOFF_MIN;
    loop {
        let delay = match session(config, shutdown).await {
            Outcome::Shutdown => return Ok(()),
            Outcome::Rejected => {
                config.reports.status(Status::Rejected);
                return Err(
                    "the engine rejected this node: its key is revoked or another \
                            process now uses it",
                );
            }
            Outcome::Ended => {
                backoff = BACKOFF_MIN;
                config.reports.log("disconnected; reconnecting");
                BACKOFF_MIN
            }
            Outcome::Failed(reason) => {
                let delay = backoff;
                backoff = (backoff * 2).min(BACKOFF_MAX);
                config
                    .reports
                    .log(&format!("{reason}; retrying in {}s", delay.as_secs()));
                delay
            }
        };
        config.reports.status(Status::Connecting);
        tokio::select! {
            () = sleep(delay) => {}
            () = stopped(shutdown) => return Ok(()),
        }
    }
}

/// Resolves once shutdown is requested or its sender is gone. The borrow
/// of the watched value ends here, so callers stay `Send`.
pub(crate) async fn stopped(shutdown: &mut watch::Receiver<bool>) {
    let _ = shutdown.wait_for(|stop| *stop).await;
}

/// One link: connect, authenticate, wait for `ready`, then serve.
async fn session(config: &Arc<Config>, shutdown: &mut watch::Receiver<bool>) -> Outcome {
    let connect = async {
        let io = open(&config.engine).await?;
        // Only outgoing `result` images and `mcp_result` texts are large;
        // nothing the engine sends needs that room.
        let inbound = wire::MAX_FRAME - wire::MAX_IMAGE;
        let limits = WebSocketConfig::default()
            .max_message_size(Some(inbound))
            .max_frame_size(Some(inbound));
        let handshake = tokio_tungstenite::client_async_with_config(
            config.engine.socket_url(),
            io,
            Some(limits),
        );
        let (mut socket, response) = timeout(HANDSHAKE_TIMEOUT, handshake)
            .await
            .map_err(|_| UNREACHABLE)?
            .map_err(|_| "the engine refused the node link")?;
        let offered = if response.headers().contains_key(wire::MCP_HEADER) {
            config.scopes
        } else {
            config.scopes & !wire::MCP
        };
        let auth = Frame {
            kind: "auth".to_owned(),
            text: config.key.clone(),
            scopes: offered,
            // Read anew for every link, so a renamed computer shows up.
            hostname: if response.headers().contains_key(wire::HOSTNAME_HEADER) {
                crate::host::name()
            } else {
                String::new()
            },
            ..Frame::default()
        };
        let auth = wire::encode(&auth).map_err(|_| PROTOCOL)?;
        socket
            .send(Message::Binary(auth.into()))
            .await
            .map_err(|_| LOST)?;
        let vault = providers::negotiated(&config.engine, response.headers());
        let updates = response
            .headers()
            .get(wire::UPDATE_HEADER)
            .is_some_and(|value| value == "1");
        Ok::<_, &'static str>((socket, offered, vault, updates))
    };
    let (mut socket, offered, vault, updates) = tokio::select! {
        connected = connect => match connected {
            Ok(connected) => connected,
            Err(reason) => return Outcome::Failed(reason),
        },
        () = stopped(shutdown) => return Outcome::Shutdown,
    };
    let granted = tokio::select! {
        granted = timeout(READY_TIMEOUT, ready(&mut socket)) => match granted {
            Ok(Ok(granted)) => granted,
            Ok(Err(outcome)) => return outcome,
            Err(_) => return Outcome::Failed("the engine did not answer"),
        },
        () = stopped(shutdown) => {
            // Best effort: the process is stopping either way.
            let _ = timeout(CLOSE_TIMEOUT, async {
                if socket.close(None).await.is_ok() {
                    while let Some(Ok(_)) = socket.next().await {}
                }
            })
            .await;
            return Outcome::Shutdown;
        }
    };
    if offered != config.scopes {
        config
            .reports
            .log("mcp is off: this engine does not support it; update the engine");
    }
    let effective = granted & offered;
    if effective & wire::SHELL == 0 {
        crate::ops::stop_all(&config.root);
    }
    if config.updates.authenticated().await.is_err() {
        // Never orphan a child after its supervising service parent dies.
        return Outcome::Shutdown;
    }
    config.reports.connected(&config.engine, effective);
    let (sink, mut stream) = socket.split();
    let (tx, rx) = mpsc::channel(OUTBOUND_QUEUE);
    let (stop, stopped) = oneshot::channel();
    let vault = vault && effective & wire::MCP != 0 && providers::announce(&config.providers, &tx);
    let mut writer = tokio::spawn(write(sink, rx, stopped));
    let outcome = serve(
        config,
        &mut stream,
        tx,
        Access {
            granted,
            effective,
            vault,
            updates,
        },
        shutdown,
        &mut writer,
    )
    .await;
    config.updates.interrupted();
    // The writer may already be gone; then there is nobody to stop.
    let _ = stop.send(());
    // A handle that `serve` already saw finish must not be polled again.
    if !writer.is_finished() && timeout(CLOSE_TIMEOUT, &mut writer).await.is_err() {
        writer.abort();
    }
    // Finish the closing handshake: read until the engine's close reply (or
    // its end of stream), so neither side sees a reset without a close.
    let _ = timeout(CLOSE_TIMEOUT, async {
        while let Some(Ok(_)) = stream.next().await {}
    })
    .await;
    outcome
}

/// Waits for `ready` and returns its granted scopes.
async fn ready(socket: &mut Socket) -> Result<u32, Outcome> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Binary(raw))) => {
                return match wire::decode(&raw) {
                    Ok(frame) if frame.kind == "ready" => Ok(frame.scopes),
                    _ => Err(Outcome::Failed(PROTOCOL)),
                };
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            Some(Ok(Message::Close(frame))) => return Err(closed(frame.as_ref(), false)),
            Some(Ok(Message::Text(_) | Message::Frame(_))) => {
                return Err(Outcome::Failed(PROTOCOL));
            }
            Some(Err(_)) | None => return Err(Outcome::Failed(LOST)),
        }
    }
}

fn closed(frame: Option<&CloseFrame>, ready: bool) -> Outcome {
    match frame {
        Some(frame) if frame.code == CloseCode::Policy => Outcome::Rejected,
        _ if ready => Outcome::Ended,
        _ => Outcome::Failed("the engine closed the link"),
    }
}

struct Access {
    granted: u32,
    effective: u32,
    vault: bool,
    updates: bool,
}

/// Serves one ready link until it ends.
async fn serve(
    config: &Arc<Config>,
    stream: &mut SplitStream<Socket>,
    tx: mpsc::Sender<Frame>,
    Access {
        granted,
        effective,
        vault,
        updates,
    }: Access,
    shutdown: &mut watch::Receiver<bool>,
    writer: &mut JoinHandle<()>,
) -> Outcome {
    let mut screen = Screen::new(tx.clone());
    let slots = Arc::new(Semaphore::new(MAX_TASKS));
    let watches = Arc::new(Semaphore::new(MAX_WATCHES));
    let relay = Relay::new(&config.root, &config.programs, effective);
    let mut acp = crate::acp::Workers::default();
    let mut reap = tokio::time::interval(Duration::from_secs(30));
    // Dropped with the link, which ends every task and MCP session of it.
    let mut tasks = JoinSet::new();
    let mut updating = JoinSet::new();
    let mut update_target = String::new();
    let mut status_tick = tokio::time::interval(Duration::from_secs(1));
    let mut deadline = Instant::now() + IDLE_TIMEOUT;
    let mut in_use = false;
    // When a link in use without tasks counts as ready again.
    let mut quiet = Instant::now();
    loop {
        let message = tokio::select! {
            () = stopped(shutdown) => return Outcome::Shutdown,
            _ = &mut *writer => return Outcome::Failed(LOST),
            () = sleep_until(deadline) => return Outcome::Failed("the engine stopped responding"),
            _ = reap.tick() => {
                acp.expire();
                continue;
            }
            _ = status_tick.tick() => {
                if config.updates.authenticated().await.is_err() {
                    return Outcome::Shutdown;
                }
                if updates {
                    config.updates.announce(&tx, !tasks.is_empty() || acp.busy() || crate::ops::busy(&config.root) || screen.busy());
                }
                continue;
            }
            Some(prepared) = updating.join_next() => {
                match prepared {
                    Ok(Ok(candidate)) => {
                        // Admission has been closed since before download. Abort and
                        // join link tasks, then drain work that outlives the link.
                        tasks.abort_all();
                        while tasks.join_next().await.is_some() {}
                        acp.close().await;
                        crate::ops::close(&config.root).await;
                        screen = Screen::new(tx.clone());
                        crate::mcp::close_browsers().await;
                        config.updates.set("restarting", &update_target, "");
                        config.updates.announce(&tx, false);
                        if let Err(error) = config.updates.restart(&update_target, candidate).await {
                            config.updates.set("failed", &update_target, &error);
                            config.updates.announce(&tx, false);
                        } else {
                            return Outcome::Shutdown;
                        }
                    }
                    failure => {
                        let error = match failure {
                            Ok(Err(error)) => error,
                            _ => "the update download failed".to_owned(),
                        };
                        config.updates.set("failed", &update_target, &error);
                        config.updates.announce(&tx, !tasks.is_empty() || acp.busy() || crate::ops::busy(&config.root));
                    }
                }
                continue;
            }
            Some(_) = tasks.join_next() => {
                quiet = Instant::now() + BUSY_LINGER;
                continue;
            }
            () = sleep_until(quiet), if in_use && tasks.is_empty() => {
                in_use = false;
                config.reports.status(Status::Ready);
                continue;
            }
            message = stream.next() => message,
        };
        let raw = match message {
            Some(Ok(Message::Binary(raw))) => raw,
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {
                deadline = Instant::now() + IDLE_TIMEOUT;
                continue;
            }
            Some(Ok(Message::Close(frame))) => return closed(frame.as_ref(), true),
            Some(Ok(Message::Text(_) | Message::Frame(_))) => return Outcome::Failed(PROTOCOL),
            Some(Err(_)) | None => return Outcome::Ended,
        };
        deadline = Instant::now() + IDLE_TIMEOUT;
        let Ok(frame) = wire::decode(&raw) else {
            return Outcome::Failed(PROTOCOL);
        };
        match frame.kind.as_str() {
            "update" if updates => {
                let Ok(request) = serde_json::from_str::<crate::update::Request>(&frame.text)
                else {
                    return Outcome::Failed(PROTOCOL);
                };
                if !updating.is_empty() {
                    config.updates.announce(&tx, true);
                    continue;
                }
                let busy = !tasks.is_empty()
                    || acp.busy()
                    || crate::ops::busy(&config.root)
                    || screen.busy();
                match config.updates.admit(&request, busy) {
                    Ok(()) => {
                        update_target = request.version;
                        config.updates.announce(&tx, busy);
                        let config = Arc::clone(config);
                        let tx = tx.clone();
                        let target = update_target.clone();
                        updating.spawn(async move { config.updates.prepare(&target, &tx).await });
                    }
                    Err(error) => {
                        let target = if request.version == "0.0.0"
                            || crate::release::validate_upgrade("0.0.0", &request.version).is_ok()
                        {
                            &request.version
                        } else {
                            ""
                        };
                        config.updates.set(
                            if busy && !request.force {
                                "busy"
                            } else {
                                "failed"
                            },
                            target,
                            &error,
                        );
                        config.updates.announce(&tx, busy);
                    }
                }
            }
            "task" if !updating.is_empty() => {
                let _ = tx.try_send(reply(frame.id, busy(frame.id), Vec::new()));
            }
            "vault" if vault && !updating.is_empty() => {
                let _ = tx.try_send(providers::reply(frame.id, None));
            }
            "open" if !updating.is_empty() => {
                let _ = tx.try_send(Frame {
                    kind: "close".to_owned(),
                    id: frame.id,
                    ..Frame::default()
                });
            }
            "task" => {
                if let Some(text) = acp.serve(&config.root, effective, frame.id, &frame.text) {
                    if tx.try_send(reply(frame.id, text, Vec::new())).is_err() {
                        return Outcome::Failed(LOST);
                    }
                    continue;
                }
                if relay.serve(frame.id, &frame.text, &tx, &mut tasks) {
                    continue;
                }
                let slots = if crate::mcp::watches(&frame.text) {
                    &watches
                } else {
                    &slots
                };
                let Ok(permit) = Arc::clone(slots).try_acquire_owned() else {
                    // Dropped when the queue is full; the engine times out.
                    let _ = tx.try_send(reply(frame.id, busy(frame.id), Vec::new()));
                    continue;
                };
                if effective != 0 {
                    in_use = true;
                    config.reports.status(Status::Busy);
                }
                let config = Arc::clone(config);
                let tx = tx.clone();
                tasks.spawn(async move {
                    let response = crate::mcp::handle(
                        &config.root,
                        effective,
                        frame.id,
                        &frame.text,
                        &config.computer,
                    )
                    .await;
                    // A closed queue means the link is gone; nothing to tell.
                    let reply = if response.file {
                        file_reply(frame.id, response.text, response.image)
                    } else {
                        reply(frame.id, response.text, response.image)
                    };
                    let _ = tx.send(reply).await;
                    drop(permit);
                });
            }
            "vault" if vault => {
                let Ok(permit) = Arc::clone(&slots).try_acquire_owned() else {
                    let _ = tx.try_send(providers::reply(frame.id, None));
                    continue;
                };
                let config = Arc::clone(config);
                let tx = tx.clone();
                tasks.spawn(async move {
                    let _permit = permit;
                    let value = providers::resolve(&config.providers, frame.data).await;
                    let _ = tx.send(providers::reply(frame.id, value)).await;
                });
            }
            "open" | "rfb" | "close" => screen.receive(frame, effective).await,
            // The engine closes the link on grant changes; a repeated
            // `ready` must therefore carry the same grant.
            "ready" if frame.scopes == granted => {}
            "ready" => return Outcome::Ended,
            _ => return Outcome::Failed(PROTOCOL),
        }
    }
}

/// A `file_result` frame carries raw bytes only for the dedicated file-read
/// tool; its task text remains a bounded JSON-RPC response.
fn file_reply(id: u64, text: String, data: Vec<u8>) -> Frame {
    let (text, data) =
        if text.is_empty() || text.len() > wire::MAX_TEXT || data.len() > wire::MAX_FILE_DATA {
            (error_response(id, "file result too large"), Vec::new())
        } else {
            (text, data)
        };
    Frame {
        kind: "file_result".to_owned(),
        id,
        text,
        data,
        ..Frame::default()
    }
}

/// A `result` frame with `image` as its data, replaced by a JSON-RPC error
/// without data when either would not fit.
fn reply(id: u64, text: String, image: Vec<u8>) -> Frame {
    let (text, data) =
        if text.is_empty() || text.len() > wire::MAX_TEXT || image.len() > wire::MAX_IMAGE {
            (error_response(id, "result too large"), Vec::new())
        } else {
            (text, image)
        };
    Frame {
        kind: "result".to_owned(),
        id,
        text,
        data,
        ..Frame::default()
    }
}

fn busy(id: u64) -> String {
    error_response(id, "node busy")
}

fn error_response(id: u64, message: &str) -> String {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": -32000, "message": message},
    })
    .to_string()
}

/// Sends queued frames and keepalive pings until stopped or until every
/// sender is gone, then starts the closing handshake.
async fn write(
    mut sink: SplitSink<Socket, Message>,
    mut rx: mpsc::Receiver<Frame>,
    mut stop: oneshot::Receiver<()>,
) {
    let mut ping = tokio::time::interval_at(Instant::now() + PING_INTERVAL, PING_INTERVAL);
    loop {
        let message = tokio::select! {
            biased;
            _ = &mut stop => break,
            frame = rx.recv() => match frame.map(|frame| wire::encode(&frame)) {
                Some(Ok(raw)) => Message::Binary(raw.into()),
                Some(Err(_)) => continue,
                // The session dropped its senders: it is over as well.
                None => break,
            },
            _ = ping.tick() => Message::Ping(Bytes::new()),
        };
        if sink.send(message).await.is_err() {
            return;
        }
    }
    // Best effort: the link is ending either way.
    let _ = sink.send(Message::Close(None)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn scopes_default_per_platform_and_parse_strictly() {
        let default = if cfg!(target_os = "macos") {
            wire::SHELL | wire::FILES | wire::MCP | wire::SCREEN
        } else {
            wire::SHELL | wire::FILES | wire::MCP
        };
        assert_eq!(parse_scopes(None), Ok(default));
        assert_eq!(parse_scopes(Some("none")), Ok(0));
        assert_eq!(parse_scopes(Some("screen")), Ok(wire::SCREEN));
        assert_eq!(parse_scopes(Some("files,shell,screen")), Ok(7));
        assert_eq!(parse_scopes(Some("browser")), Ok(wire::BROWSER));
        assert_eq!(parse_scopes(Some("mcp")), Ok(wire::MCP));
        assert_eq!(
            parse_scopes(Some("shell,files,screen,browser,mcp")),
            Ok(wire::ALL)
        );
        for bad in [
            "",
            "shell,",
            ",shell",
            "shell,shell",
            "browser,browser",
            "mcp,mcp",
            "Shell",
            "shell files",
            "all",
            "none,shell",
        ] {
            assert_eq!(parse_scopes(Some(bad)), Err(BAD_SCOPES), "{bad:?}");
        }
        assert_eq!(scope_names(0), "none");
        assert_eq!(scope_names(wire::ALL), "shell,files,screen,browser,mcp");
    }

    #[test]
    fn links_need_a_bare_trusted_origin_and_a_canonical_token() {
        let private = std::net::Ipv4Addr::new(10, 1, 2, 3);
        for (origin, socket) in [
            (
                "https://engine.example.com",
                "wss://engine.example.com/node",
            ),
            (
                "https://engine.example.com:8443",
                "wss://engine.example.com:8443/node",
            ),
            ("http://localhost:8080", "ws://localhost:8080/node"),
            ("http://127.0.0.1:8080", "ws://127.0.0.1:8080/node"),
            ("http://[::1]:8080", "ws://[::1]:8080/node"),
        ] {
            let (engine, token) = parse_link(&format!("{origin}/#pair={KEY}")).expect(origin);
            assert_eq!(engine.origin(), origin);
            assert_eq!(engine.socket_url(), socket);
            assert_eq!(token, KEY);
        }
        let lan = format!("http://{private}:8080/#pair={KEY}");
        assert!(parse_link(&lan).is_ok());

        let public = std::net::Ipv4Addr::new(192, 0, 2, 1);
        for bad in [
            format!("http://engine.example.com/#pair={KEY}"),
            format!("http://{public}/#pair={KEY}"),
            format!("https://user:pass@engine.example.com/#pair={KEY}"),
            format!("https://engine.example.com/app/#pair={KEY}"),
            format!("https://engine.example.com/?a=b#pair={KEY}"),
            format!("ws://localhost:8080/#pair={KEY}"),
            format!("https://engine.example.com/#pair={}", KEY.to_uppercase()),
            format!("https://engine.example.com/#pair={}", &KEY[1..]),
            format!("https://engine.example.com/#token={KEY}"),
            "https://engine.example.com/".to_owned(),
        ] {
            assert!(parse_link(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn plain_http_keeps_localhost_on_this_machine_and_admits_local_literals() {
        use std::net::{Ipv4Addr, Ipv6Addr};
        let admits = |origin: &str, ips: &[IpAddr]| {
            let engine = Engine::parse(origin).expect(origin);
            let addrs: Vec<SocketAddr> = ips.iter().map(|&ip| SocketAddr::new(ip, 8080)).collect();
            plain_stays_local(&engine.url.host().expect(origin), &addrs)
        };
        let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let loopback6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
        let mapped = IpAddr::V6(Ipv4Addr::LOCALHOST.to_ipv6_mapped());
        let home = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20));
        let office = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
        let unique_local = IpAddr::V6(Ipv6Addr::new(0xfd00, 0, 0, 0, 0, 0, 0, 1));

        for ips in [
            &[loopback][..],
            &[loopback6],
            &[mapped],
            &[loopback, loopback6],
        ] {
            assert!(admits("http://localhost:8080", ips), "{ips:?}");
        }
        for ips in [
            &[home][..],
            &[unique_local],
            &[loopback, office],
            &[office, loopback6],
        ] {
            assert!(!admits("http://localhost:8080", ips), "{ips:?}");
        }
        for ip in [loopback, loopback6, home, office, unique_local] {
            let origin = format!("http://{}", SocketAddr::new(ip, 8080));
            assert!(admits(&origin, &[ip]), "{origin}");
        }

        let public = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 7));
        let public6 = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1));
        for origin in [
            format!("http://{}", SocketAddr::new(public, 8080)),
            format!("http://{}", SocketAddr::new(public6, 8080)),
            "http://engine.example.com:8080".to_owned(),
        ] {
            assert_eq!(Engine::parse(&origin), Err(PLAIN_HTTP), "{origin}");
        }
    }

    #[test]
    fn stdin_takes_exactly_one_link_line() {
        let link = format!("https://engine.example.com/#pair={KEY}");
        for input in [
            link.clone(),
            format!("{link}\n"),
            format!("{link}\r\n"),
            format!(" {link}\r\n\r\n"),
            format!("\t{link}\n\n"),
        ] {
            assert_eq!(read_link(input.as_bytes()).as_deref(), Ok(link.as_str()));
        }
        for input in [
            String::new(),
            "\n".to_owned(),
            format!("{link}\n{link}\n"),
            format!("{link}\nx\n"),
            format!("{link} x"),
            format!("{link}\u{a0}"),
            "x".repeat(MAX_LINK_BYTES + 1),
            format!("{}{link}", " ".repeat(MAX_LINK_BYTES)),
        ] {
            assert_eq!(
                read_link(input.as_bytes()),
                Err(UNREADABLE_LINK),
                "{input:?}"
            );
        }
        assert!(read_link(&[0xff, b'\n'][..]).is_err());
    }

    /// A terminal: the typed line, then input that never ends.
    struct Terminal(std::io::Cursor<Vec<u8>>);

    impl Read for Terminal {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let read = self.0.read(buf)?;
            assert!(read > 0, "read past the line; a terminal would block here");
            Ok(read)
        }
    }

    fn terminal(typed: &str) -> std::io::BufReader<Terminal> {
        // A one-byte buffer, so no read reaches past the line break.
        std::io::BufReader::with_capacity(1, Terminal(std::io::Cursor::new(typed.into())))
    }

    #[test]
    fn a_terminal_takes_one_line_without_waiting_for_the_end() {
        let link = format!("https://engine.example.com/#pair={KEY}");
        for typed in [
            format!("{link}\nrest that is never read"),
            format!("  {link} \r\nrest"),
        ] {
            assert_eq!(
                read_link_line(terminal(&typed)).as_deref(),
                Ok(link.as_str())
            );
        }
        assert_eq!(
            read_link_line(std::io::BufReader::new(link.as_bytes())).as_deref(),
            Ok(link.as_str()),
            "the end of input also ends the line"
        );
        for typed in [
            "\nrest".to_owned(),
            format!("{link} {link}\n"),
            format!("{}\n", "x".repeat(MAX_LINK_BYTES + 1)),
        ] {
            assert_eq!(
                read_link_line(terminal(&typed)),
                Err(UNREADABLE_LINK),
                "{typed:?}"
            );
        }
        // An endless line stops at the bound instead of growing.
        let endless = "x".repeat(MAX_LINK_BYTES * 4);
        assert_eq!(
            read_link_line(std::io::BufReader::new(endless.as_bytes())),
            Err(UNREADABLE_LINK)
        );
    }

    #[test]
    fn state_debug_never_shows_the_key() {
        let engine = Engine::parse("https://engine.example.com").expect("engine");
        let state = State::new(engine, 3, KEY.to_owned()).expect("state");
        assert!(!format!("{state:?}").contains(KEY));
        let engine = Engine::parse("https://engine.example.com").expect("engine");
        assert!(State::new(engine.clone(), 0, KEY.to_owned()).is_err());
        assert!(State::new(engine, 1, "secret".to_owned()).is_err());
    }

    #[test]
    fn replies_stay_within_the_wire_bound() {
        let frame = reply(9, "x".repeat(wire::MAX_TEXT + 1), Vec::new());
        let error: serde_json::Value = serde_json::from_str(&frame.text).expect("json");
        assert_eq!(error["id"], 9);
        assert_eq!(error["error"]["message"], "result too large");
        assert!(wire::encode(&frame).is_ok());
        assert_eq!(reply(9, "{}".to_owned(), Vec::new()).text, "{}");
    }

    #[test]
    fn replies_carry_an_image_only_beside_text_that_fits() {
        let mut png =
            b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89"
                .to_vec();
        png.extend_from_slice(b"\0\0\0\0IEND\xae\x42\x60\x82");
        let frame = reply(9, "{}".to_owned(), png.clone());
        assert_eq!((frame.text.as_str(), &frame.data), ("{}", &png));
        let raw = wire::encode(&frame).expect("result with image encodes");
        assert_eq!(wire::decode(&raw).map(|frame| frame.data), Ok(png.clone()));
        // Text too large: the error replaces it and the image is dropped.
        let frame = reply(9, "x".repeat(wire::MAX_TEXT + 1), png);
        assert!(frame.data.is_empty());
        assert!(frame.text.contains("result too large"));
        // An image over the cap is never sent.
        let frame = reply(9, "{}".to_owned(), vec![0; wire::MAX_IMAGE + 1]);
        assert!(frame.data.is_empty());
        assert!(frame.text.contains("result too large"));
        assert!(wire::encode(&frame).is_ok());
    }
}
