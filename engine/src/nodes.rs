//! Paired nodes: approval scopes, the `/node` link, task relay, screen
//! streams, and the bots' browsers.
//!
//! A node pairs like a device (see [`crate::auth`]) and starts pending: it
//! may use nothing until a device approves it in the app
//! (`POST /api/nodes/{id}/scopes`) or the operator runs `grant`. Scopes
//! are the bits [`SHELL`], [`FILES`], [`SCREEN`], and
//! [`BROWSER`](node_wire::BROWSER); 0 withdraws them.
//!
//! - `GET /node` is the node link; its upgrade response carries
//!   [`HOSTNAME_HEADER`]. The first binary frame must be `auth`
//!   with an active node key and the scopes the node offers, within
//!   [`AUTH_TIMEOUT`]. The engine answers `ready` with the effective scopes:
//!   granted ∩ offered, 0 while pending, after recording the connection's
//!   admitted address and time and the host name in `auth` for the device
//!   list ([`Auth::connected`]). The link stays open while pending.
//!   Every [`POLL_INTERVAL`] the engine re-reads the node and its grant and
//!   closes the link when the node was revoked (1008) or the grant changed
//!   (1013), so the node re-authenticates with fresh scopes; an approval in
//!   the app closes it at once. A newer link of the same node supersedes the
//!   older one (1008). The engine pings every [`PING_INTERVAL`] and drops a
//!   link silent for [`IDLE_TIMEOUT`].
//! - `GET /api/nodes` answers every active node, pending ones included, as
//!   `[{"id":n,"scopes":n,"effective":n,"online":bool,"name":"…"|null,
//!   "hostname":"…"|null}]` with the granted scopes and those the node's
//!   link may use now (0 while offline). `name` is the user's
//!   name for the node and `hostname` what the node last reported; the app
//!   shows the first of them that is set, else the ID. Neither is unique or
//!   selects a node anywhere.
//! - `POST /api/nodes/{id}/scopes` `{"scopes":n}` (0..=15) stores the grant
//!   and answers the node in the same form.
//! - `POST /api/nodes/{id}/name` `{"name":"…"|null}` names the node, or with
//!   `null` goes back to its host name, and answers the node in the same
//!   form. A name is trimmed and must be 1 to [`MAX_NAME_CHARS`] characters
//!   without control characters. The link stays open.
//!
//! [`Hub::execute`] turns a chat action into an MCP `tools/call` request
//! for one node and waits for its reply; [`Hub::open`] tunnels one screen
//! stream to a node. Both check the database first, so revocation and
//! withdrawn scopes apply to the next call even before the link closes.
//! [`Hub::execute_for_agent`] does the same for the agent and also routes
//! the screen observations of [`observe`] to the node's `computer_observe`
//! tool; [`Hub::execute`] refuses them before dispatch, so only the agent
//! can ask for one. For Computer Use, input and observation alike, it also
//! names the node that runs it as soon as the `task` frame is on that
//! node's socket, never for a call refused or lost before.
//! An observation's result is released only after the device, the node's
//! [`SCREEN`] grant, and the very link that answered are confirmed again;
//! a successful screenshot, window state, or zoom must carry one PNG or
//! JPEG image in the `result` frame's `data`, and every
//! other reply, including a tool error, `list_windows`, and a window state
//! asked for without its screenshot, must carry none.
//! [`browser`] runs the agent's and the viewers' actions in the bots'
//! browsers, one side at a time.
//! [`Hub::approved`] and [`Hub::tools`] tell the agent which approved
//! nodes it can reach and which known [`TOOLS`] they offer, the latter by
//! an MCP `tools/list` task with the same checks and bounds as a
//! `tools/call`; nothing else of the node's answer is kept.
//! Every queue and wait is bounded. The hub lives in one engine process: a
//! node linked to another instance is offline here. Nothing here logs keys,
//! frame contents, commands, results, or images.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::Extension;
use axum::extract::rejection::PathRejection;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket, WebSocketUpgrade, close_code};
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{self, Instant, MissedTickBehavior};

use crate::Fault;
use crate::api;
use crate::auth::{Auth, Kind};
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::node_wire::{
    self, ALL, BROWSER, FILES, Frame, HOSTNAME_HEADER, MAX_DATA, MAX_FRAME, MAX_IMAGE, MAX_TEXT,
    SCREEN, SHELL,
};
use crate::risk::{self, Op};

pub(crate) mod browser;
pub(crate) mod observe;

use observe::{Action, Observation};

/// Time a node has to send its `auth` frame.
pub const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
/// Interval of the database check of a linked node and its grant.
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);
/// Interval of the engine's WebSocket pings.
pub const PING_INTERVAL: Duration = Duration::from_secs(15);
/// A link that sent nothing for this long is dropped.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(45);
/// Time one frame may wait for queue space or the socket.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(10);
/// Time a node has to answer a task.
pub const TASK_TIMEOUT: Duration = Duration::from_secs(30);
/// Time a node has to answer `open` with `opened`.
pub const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// Tasks in flight per node; more are `Limited`.
pub const MAX_TASKS: usize = 4;
/// Longest name a user can give a node, in characters.
pub const MAX_NAME_CHARS: usize = 64;
/// Longest result text kept from a node reply, in bytes.
pub const MAX_RESULT_TEXT: usize = 12 * 1024;

/// The MCP tools a node may offer, with the scopes each needs, in the
/// order [`Hub::tools`] answers them. Other tool names are ignored.
pub const TOOLS: [(&str, u32); 6] = [
    ("shell", SHELL),
    ("read_file", FILES),
    ("write_file", FILES),
    ("computer", SCREEN),
    ("computer_observe", SCREEN),
    ("browser", BROWSER),
];

/// Frames queued towards one node.
const FRAME_QUEUE: usize = 64;
/// Bound of one frame the engine sends; none of them carries an image.
const MAX_SENT_FRAME: usize = 131_072;
/// Screen chunks queued towards one viewer.
const STREAM_QUEUE: usize = 32;

/// Stores `scopes` (0 withdraws, at most [`ALL`]) as the grant of `node`.
/// `Invalid` when `node` is not an active node.
pub async fn grant(pool: &PgPool, node: i64, scopes: u32) -> Result<(), Fault> {
    store(pool, node, scopes, None).await
}

async fn store(pool: &PgPool, node: i64, scopes: u32, by: Option<i64>) -> Result<(), Fault> {
    if scopes & !ALL != 0 {
        return Err(Fault::Invalid);
    }
    let scopes = i32::try_from(scopes).map_err(|_| Fault::Invalid)?;
    let stored = sqlx::query(
        "INSERT INTO croffle.node_grants (node_id, scopes, granted_by) \
         SELECT id, $2, $3 FROM croffle.devices \
         WHERE id = $1 AND kind = 'node' FOR KEY SHARE \
         ON CONFLICT (node_id) DO UPDATE \
         SET scopes = EXCLUDED.scopes, granted_by = EXCLUDED.granted_by, granted_at = now()",
    )
    .bind(node)
    .bind(scopes)
    .bind(by)
    .execute(pool)
    .await?
    .rows_affected();
    if stored == 0 {
        Err(Fault::Invalid)
    } else {
        Ok(())
    }
}

/// What an agent tool call answered: the tool's text (prefixed with
/// `error: ` when the tool failed) and, for a screen observation or a
/// browser action, whether it was one and the image it captured. `Debug`
/// shows sizes only.
#[derive(Clone, PartialEq, Eq)]
pub struct ToolOutput {
    pub text: String,
    pub image: Option<Image>,
    /// Whether this answers a screen observation or a browser action; its
    /// text and image are for the agent only.
    pub observation: bool,
}

/// An image a screen observation or the browser captured.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    /// `image/png` or `image/jpeg`, from the image bytes.
    pub mime: &'static str,
    /// The image bytes in standard base64.
    pub data: String,
}

impl From<String> for ToolOutput {
    fn from(text: String) -> Self {
        Self {
            text,
            image: None,
            observation: false,
        }
    }
}

impl fmt::Debug for ToolOutput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ToolOutput")
            .field("text_len", &self.text.len())
            .field("image", &self.image)
            .field("observation", &self.observation)
            .finish()
    }
}

impl fmt::Debug for Image {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Image")
            .field("mime", &self.mime)
            .field("data_len", &self.data.len())
            .finish()
    }
}

/// Granted scopes of an active node; `Invalid` for anything else.
async fn granted(pool: &PgPool, node: i64) -> Result<u32, Fault> {
    let scopes: i32 = sqlx::query_scalar(
        "SELECT coalesce(g.scopes, 0) FROM croffle.devices d \
         LEFT JOIN croffle.node_grants g ON g.node_id = d.id \
         WHERE d.id = $1 AND d.kind = 'node'",
    )
    .bind(node)
    .fetch_optional(pool)
    .await?
    .ok_or(Fault::Invalid)?;
    u32::try_from(scopes).map_err(|_| Fault::Unavailable)
}

/// ID, granted scopes (0 while pending), name, and host name of a node.
type NodeRow = (i64, i32, Option<String>, Option<String>);

/// Every active node, oldest first, or only `node`; empty when that is not
/// an active node.
async fn rows(pool: &PgPool, node: Option<i64>) -> Result<Vec<NodeRow>, Fault> {
    Ok(sqlx::query_as(
        "SELECT d.id, coalesce(g.scopes, 0), d.name, d.hostname FROM croffle.devices d \
         LEFT JOIN croffle.node_grants g ON g.node_id = d.id \
         WHERE d.kind = 'node' AND ($1::bigint IS NULL OR d.id = $1) ORDER BY d.id",
    )
    .bind(node)
    .fetch_all(pool)
    .await?)
}

/// A node as listed to devices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NodeInfo {
    pub id: i64,
    /// Granted scopes; 0 while pending.
    pub scopes: u32,
    /// Scopes the node's link may use now, as [`Reach::effective`].
    pub effective: u32,
    /// Whether the node is linked to this engine process.
    pub online: bool,
    /// Name the user gave the node.
    pub name: Option<String>,
    /// Host name the node reported on its last connection.
    pub hostname: Option<String>,
}

impl NodeInfo {
    fn of(table: &Table, (id, scopes, name, hostname): NodeRow) -> Result<Self, Fault> {
        let scopes = u32::try_from(scopes).map_err(|_| Fault::Unavailable)?;
        let reach = Reach::of(table, id, scopes);
        Ok(Self {
            id,
            scopes,
            effective: reach.effective,
            online: reach.online,
            name,
            hostname,
        })
    }
}

/// An approved node as the agent sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reach {
    pub id: i64,
    /// Granted scopes; never 0.
    pub granted: u32,
    /// Scopes the node's link may use now: the current grant ∩ the link's
    /// scopes (its grant at authentication ∩ what the node offered); 0
    /// while offline.
    pub effective: u32,
    /// Whether the node is linked to this engine process.
    pub online: bool,
}

impl Reach {
    fn of(table: &Table, id: i64, granted: u32) -> Self {
        let link = table.links.get(&id);
        Self {
            id,
            granted,
            effective: link.map_or(0, |link| link.scopes & granted),
            online: link.is_some(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetScopes {
    scopes: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetName {
    /// `null` clears the name; leaving the field out is refused.
    #[serde(deserialize_with = "Option::deserialize")]
    name: Option<String>,
}

/// `GET /api/nodes`.
pub async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let listed = async {
        api::device(&state, &headers).await?;
        state.nodes.nodes(&state.pool).await
    };
    match listed.await {
        Ok(nodes) => api::respond(StatusCode::OK, &nodes),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/nodes/{id}/scopes`.
pub async fn set_scopes(
    State(state): State<AppState>,
    node: Result<Path<i64>, PathRejection>,
    request: Request,
) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let Ok(Path(node)) = node else {
        return http::fault(Fault::Invalid);
    };
    let body: SetScopes = match api::read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match state
        .nodes
        .set_scopes(&state.pool, device, node, body.scopes)
        .await
    {
        Ok(info) => api::respond(StatusCode::OK, &info),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/nodes/{id}/name`.
pub async fn set_name(
    State(state): State<AppState>,
    node: Result<Path<i64>, PathRejection>,
    request: Request,
) -> Response {
    if let Err(fault) = api::device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let Ok(Path(node)) = node else {
        return http::fault(Fault::Invalid);
    };
    let body: SetName = match api::read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match state
        .nodes
        .set_name(&state.pool, node, body.name.as_deref())
        .await
    {
        Ok(info) => api::respond(StatusCode::OK, &info),
        Err(fault) => http::fault(fault),
    }
}

/// Connected nodes and their in-flight tasks and screen streams. Cheap to
/// clone; every clone shares the same state.
#[derive(Clone, Default)]
pub struct Hub {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    /// Last issued link, task, or stream ID.
    next: AtomicU64,
    table: Mutex<Table>,
}

#[derive(Default)]
struct Table {
    links: HashMap<i64, Link>,
    tasks: HashMap<u64, Task>,
    streams: HashMap<u64, Channel>,
    /// The browser session of each node and bot used so far.
    browsers: HashMap<(i64, i64), Arc<browser::Session>>,
    /// Browser frames that viewers await, by node.
    watching: HashMap<i64, usize>,
}

/// The current link of one node.
struct Link {
    conn: u64,
    /// Scopes granted when the link authenticated.
    granted: u32,
    /// Effective scopes of the link: granted ∩ offered.
    scopes: u32,
    frames: mpsc::Sender<Frame>,
    kick: Option<oneshot::Sender<Kick>>,
}

/// A task waiting for its `result`: the frame's text and data.
struct Task {
    node: i64,
    conn: u64,
    /// Told once the link wrote the `task` frame to the node's socket.
    written: Option<oneshot::Sender<()>>,
    reply: oneshot::Sender<(String, Vec<u8>)>,
}

/// A task queued to the link `conn` of `node`; dropping it forgets the
/// task.
struct Sent<'a> {
    pending: Pending<'a>,
    node: i64,
    conn: u64,
    reply: oneshot::Receiver<(String, Vec<u8>)>,
}

impl Sent<'_> {
    /// Waits up to `limit` for the node's raw `result`; `Unavailable`
    /// without one.
    async fn answer(self, limit: Duration) -> Result<Answer, Fault> {
        let Self {
            pending,
            node,
            conn,
            reply,
        } = self;
        match time::timeout(limit, reply).await {
            Ok(Ok((text, data))) => Ok(Answer {
                id: pending.id,
                node,
                conn,
                text,
                data,
            }),
            _ => Err(Fault::Unavailable),
        }
    }

    /// [`Sent::answer`] within [`TASK_TIMEOUT`], meanwhile running `used`
    /// with the node once
    /// `written` tells that the node's link carried the task; never when
    /// the link ended or the task was given up before that.
    async fn announced<F, Fut>(
        self,
        written: oneshot::Receiver<()>,
        used: F,
    ) -> Result<Answer, Fault>
    where
        F: FnOnce(i64) -> Fut,
        Fut: Future<Output = ()>,
    {
        let node = self.node;
        let announce = async {
            if written.await.is_ok() {
                used(node).await;
            }
        };
        let (answer, ()) = tokio::join!(self.answer(TASK_TIMEOUT), announce);
        answer
    }
}

/// A node's `result` to one task, read on the link `conn` of `node`.
struct Answer {
    id: u64,
    node: i64,
    conn: u64,
    text: String,
    data: Vec<u8>,
}

impl Answer {
    /// The text of an answer that must not carry data; `Unavailable` when
    /// it does.
    fn plain(self) -> Result<(u64, String), Fault> {
        if self.data.is_empty() {
            Ok((self.id, self.text))
        } else {
            Err(Fault::Unavailable)
        }
    }
}

/// Where a node action goes.
enum Call {
    /// A `tools/call` of `tool` with `arguments`, needing `scope`.
    Tool {
        scope: u32,
        tool: &'static str,
        arguments: Value,
    },
    /// A screen observation, for the agent only.
    Observe(Observation),
}

impl Call {
    /// Faults: `Invalid` for a channel command or a malformed `/computer`
    /// action (see [`observe`]).
    fn of(op: Op<'_>) -> Result<Self, Fault> {
        let (scope, tool, arguments) = match op {
            Op::Run { command } => (SHELL, "shell", json!({ "command": command })),
            Op::Read { path } => (FILES, "read_file", json!({ "path": path })),
            Op::Write { path, contents } => (
                FILES,
                "write_file",
                json!({ "path": path, "content": contents }),
            ),
            Op::Computer { action } => match observe::classify(action)? {
                Action::Input { action, .. } => (SCREEN, "computer", json!({ "action": action })),
                Action::Observe(observation) => return Ok(Self::Observe(observation)),
            },
            // Channel commands go to the linked room, never to a node.
            Op::Say { .. } | Op::React { .. } => return Err(Fault::Invalid),
        };
        Ok(Self::Tool {
            scope,
            tool,
            arguments,
        })
    }
}

/// An open or opening screen stream.
struct Channel {
    node: i64,
    conn: u64,
    opened: Option<oneshot::Sender<()>>,
    data: mpsc::Sender<Vec<u8>>,
}

/// Why the hub ends a link.
enum Kick {
    /// The grant changed; the node should re-authenticate.
    Rescope,
    /// A newer link of the same node took over.
    Replaced,
}

impl Hub {
    fn table(&self) -> MutexGuard<'_, Table> {
        self.shared
            .table
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn next_id(&self) -> u64 {
        self.shared.next.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Every active node, oldest first, with its granted scopes and names.
    pub async fn nodes(&self, pool: &PgPool) -> Result<Vec<NodeInfo>, Fault> {
        let rows = rows(pool, None).await?;
        let table = self.table();
        rows.into_iter()
            .map(|row| NodeInfo::of(&table, row))
            .collect()
    }

    /// Names `node`, or with `None` clears its name so that its host name
    /// shows again. The name is trimmed; `Invalid` when it is not 1 to
    /// [`MAX_NAME_CHARS`] characters without control characters, or when
    /// `node` is not an active node. Links and grants are left alone.
    pub async fn set_name(
        &self,
        pool: &PgPool,
        node: i64,
        name: Option<&str>,
    ) -> Result<NodeInfo, Fault> {
        let name = name.map(str::trim);
        if name.is_some_and(|name| {
            !(1..=MAX_NAME_CHARS).contains(&name.chars().count())
                || name.chars().any(char::is_control)
        }) {
            return Err(Fault::Invalid);
        }
        sqlx::query("UPDATE croffle.devices SET name = $2 WHERE id = $1 AND kind = 'node'")
            .bind(node)
            .bind(name)
            .execute(pool)
            .await?;
        let row = rows(pool, Some(node)).await?.pop().ok_or(Fault::Invalid)?;
        NodeInfo::of(&self.table(), row)
    }

    /// Approved nodes (active, with a non-zero grant) by ID, skipping
    /// `offset` and answering at most `limit`. Pending and revoked nodes
    /// are left out.
    pub async fn approved(
        &self,
        pool: &PgPool,
        offset: i64,
        limit: i64,
    ) -> Result<Vec<Reach>, Fault> {
        let rows: Vec<(i64, i32)> = sqlx::query_as(
            "SELECT d.id, g.scopes FROM croffle.devices d \
             JOIN croffle.node_grants g ON g.node_id = d.id \
             WHERE d.kind = 'node' AND g.scopes <> 0 \
             ORDER BY d.id OFFSET $1 LIMIT $2",
        )
        .bind(offset)
        .bind(limit)
        .fetch_all(pool)
        .await?;
        let table = self.table();
        rows.into_iter()
            .map(|(id, scopes)| {
                let granted = u32::try_from(scopes).map_err(|_| Fault::Unavailable)?;
                Ok(Reach::of(&table, id, granted))
            })
            .collect()
    }

    /// One approved node; `Invalid` for an unknown, revoked, pending, or
    /// non-node ID.
    async fn reach(&self, pool: &PgPool, node: i64) -> Result<Reach, Fault> {
        match granted(pool, node).await? {
            0 => Err(Fault::Invalid),
            scopes => Ok(Reach::of(&self.table(), node, scopes)),
        }
    }

    /// The approved `node` and the [`TOOLS`] its link lists in an MCP
    /// `tools/list` within the effective scopes, in [`TOOLS`] order; no
    /// task is sent while the node is offline or has no effective scope.
    /// Tool schemas, descriptions, and unknown names are dropped.
    ///
    /// Faults: `Invalid` for an unknown, revoked, pending, or non-node ID,
    /// `Limited` at [`MAX_TASKS`], and
    /// `Unavailable` when the node disconnects, times out after
    /// [`TASK_TIMEOUT`], or answers malformed or with a JSON-RPC error.
    pub async fn tools(
        &self,
        pool: &PgPool,
        node: i64,
    ) -> Result<(Reach, Vec<&'static str>), Fault> {
        let reach = self.reach(pool, node).await?;
        if reach.effective == 0 {
            return Ok((reach, Vec::new()));
        }
        let (id, text) = self.task(node, 0, "tools/list", None).await?.plain()?;
        Ok((reach, offered(id, &text, reach.effective)?))
    }

    /// Grant from an approving `device` (already authenticated): stores
    /// it and, when it differs from what the node's link holds, closes the
    /// link so the node re-authenticates.
    pub async fn set_scopes(
        &self,
        pool: &PgPool,
        device: i64,
        node: i64,
        scopes: u32,
    ) -> Result<NodeInfo, Fault> {
        store(pool, node, scopes, Some(device)).await?;
        // Read before the link closes, which would show the node offline.
        let row = rows(pool, Some(node)).await?.pop().ok_or(Fault::Invalid)?;
        let mut table = self.table();
        let info = NodeInfo::of(&table, row)?;
        if let Some(link) = table.links.get_mut(&node)
            && link.granted != scopes
            && let Some(kick) = link.kick.take()
        {
            let _ = kick.send(Kick::Rescope);
        }
        Ok(info)
    }

    /// `Ok` when `node` is an active node whose grant includes every bit of
    /// `scope` (non-zero): `Invalid` for an unknown, revoked, or non-node
    /// ID, `Forbidden` when the grant lacks the scope. Reads the database
    /// only; the node may be offline.
    pub async fn allowed(&self, pool: &PgPool, node: i64, scope: u32) -> Result<(), Fault> {
        if scope == 0 || scope & !ALL != 0 {
            return Err(Fault::Invalid);
        }
        if granted(pool, node).await? & scope == scope {
            Ok(())
        } else {
            Err(Fault::Forbidden)
        }
    }

    /// Runs the chat action `text` (`/run`, `/read`, `/write`, or
    /// `/computer`, optionally `@<node-id>`) for the active `device` on one
    /// node as an MCP `tools/call`, and answers the tool's text, prefixed
    /// with `error: ` when the tool failed. Without `@<node-id>` the only
    /// linked node with the needed scope runs it. Screen observations are
    /// for the agent only ([`Hub::execute_for_agent`]) and refused here.
    ///
    /// Faults: `Invalid` for a malformed action, an observation, a channel
    /// command, or an oversized request, `Unauthorized` for an inactive
    /// device, `Forbidden` when the named node's grant or link lacks the
    /// scope, `Conflict` when several nodes qualify, `Limited` at
    /// [`MAX_TASKS`], and `Unavailable` when no node qualifies or the node
    /// is offline, disconnects, times out after [`TASK_TIMEOUT`], or
    /// answers malformed, with a JSON-RPC error, or with data.
    pub async fn execute(&self, pool: &PgPool, device: i64, text: &str) -> Result<String, Fault> {
        let request = risk::parse(text)?.ok_or(Fault::Invalid)?;
        let Call::Tool {
            scope,
            tool,
            arguments,
        } = Call::of(request.op)?
        else {
            return Err(Fault::Invalid);
        };
        let (sent, _) = self
            .call(pool, device, request.node, scope, tool, arguments)
            .await?;
        let (id, text) = sent.answer(TASK_TIMEOUT).await?.plain()?;
        outcome(id, &text)
    }

    /// [`Hub::execute`] for the agent: also runs the screen observations of
    /// [`observe`] on the node's `computer_observe` tool, needing
    /// [`SCREEN`]. An observation's output is released only once the
    /// device is still active, the node's grant still holds [`SCREEN`],
    /// and the link that answered is still the node's link with
    /// [`SCREEN`]. A successful screenshot, window state, or zoom carries
    /// its image; a tool error, `list_windows`, or a window state asked for
    /// without its screenshot carries none.
    ///
    /// `used` runs once for a `/computer` action, input or observation,
    /// with the ID of the node that runs it, right after that node's link
    /// carried the task and while its answer is awaited. It has ended when
    /// this answers and cannot change the answer. It never runs for other
    /// actions or for a call that did not reach the node.
    ///
    /// Faults as for [`Hub::execute`], except that observations run;
    /// `Unavailable` also when an observation's reply carries a missing,
    /// unrecognized, or unsolicited image, or its link changed meanwhile.
    pub(crate) async fn execute_for_agent<F, Fut>(
        &self,
        pool: &PgPool,
        device: i64,
        text: &str,
        used: F,
    ) -> Result<ToolOutput, Fault>
    where
        F: FnOnce(i64) -> Fut,
        Fut: Future<Output = ()>,
    {
        let request = risk::parse(text)?.ok_or(Fault::Invalid)?;
        match Call::of(request.op)? {
            Call::Tool {
                scope,
                tool,
                arguments,
            } => {
                let (sent, written) = self
                    .call(pool, device, request.node, scope, tool, arguments)
                    .await?;
                let answer = if scope == SCREEN {
                    sent.announced(written, used).await?
                } else {
                    sent.answer(TASK_TIMEOUT).await?
                };
                let (id, text) = answer.plain()?;
                outcome(id, &text).map(ToolOutput::from)
            }
            Call::Observe(observation) => {
                let arguments = json!({ "action": observation.action() });
                let (sent, written) = self
                    .call(
                        pool,
                        device,
                        request.node,
                        SCREEN,
                        "computer_observe",
                        arguments,
                    )
                    .await?;
                let answer = sent.announced(written, used).await?;
                let (node, conn) = (answer.node, answer.conn);
                let output = observed(answer.id, &answer.text, answer.data, observation.imaged())?;
                // Release the observation only to a device and through a
                // link that may still see the screen.
                Auth::new(pool.clone()).check(device, Kind::Device).await?;
                self.allowed(pool, node, SCREEN).await?;
                self.current(node, conn, SCREEN)?;
                Ok(output)
            }
        }
    }

    /// Checks `device` and the node (`node`, or the only linked one with
    /// `scope`), then sends it a call of `tool` with `arguments` as
    /// [`Hub::send`] does.
    async fn call(
        &self,
        pool: &PgPool,
        device: i64,
        node: Option<i64>,
        scope: u32,
        tool: &str,
        arguments: Value,
    ) -> Result<(Sent<'_>, oneshot::Receiver<()>), Fault> {
        Auth::new(pool.clone()).check(device, Kind::Device).await?;
        let node = match node {
            Some(node) => {
                self.allowed(pool, node, scope).await?;
                node
            }
            None => self.choose(pool, scope).await?,
        };
        let params = json!({ "name": tool, "arguments": arguments });
        self.send(node, scope, "tools/call", Some(params)).await
    }

    /// `Ok` while `conn` is still the link of `node` and holds every bit of
    /// `scope`; `Unavailable` otherwise.
    fn current(&self, node: i64, conn: u64, scope: u32) -> Result<(), Fault> {
        match self.table().links.get(&node) {
            Some(link) if link.conn == conn && link.scopes & scope == scope => Ok(()),
            _ => Err(Fault::Unavailable),
        }
    }

    /// [`Hub::send`], then the node's raw `result` with the request ID and
    /// the link it came on. Faults as for [`Hub::execute`].
    async fn task(
        &self,
        node: i64,
        scope: u32,
        method: &str,
        params: Option<Value>,
    ) -> Result<Answer, Fault> {
        let (sent, _) = self.send(node, scope, method, params).await?;
        sent.answer(TASK_TIMEOUT).await
    }

    /// Queues the MCP request `method`, with `params` if any, to the link
    /// of `node`, which must hold every bit of `scope`. The receiver is
    /// told once the link wrote it to the node's socket and closes when
    /// that can no longer happen.
    async fn send(
        &self,
        node: i64,
        scope: u32,
        method: &str,
        params: Option<Value>,
    ) -> Result<(Sent<'_>, oneshot::Receiver<()>), Fault> {
        let id = self.next_id();
        let mut call = json!({ "jsonrpc": "2.0", "id": id, "method": method });
        if let Some(params) = params {
            call["params"] = params;
        }
        let call = call.to_string();
        if call.len() > MAX_TEXT {
            return Err(Fault::Invalid);
        }
        let (reply, replied) = oneshot::channel();
        let (write, written) = oneshot::channel();
        let (conn, frames) = {
            let mut table = self.table();
            let link = table.links.get(&node).ok_or(Fault::Unavailable)?;
            if link.scopes & scope != scope {
                return Err(Fault::Forbidden);
            }
            let (conn, frames) = (link.conn, link.frames.clone());
            if table
                .tasks
                .values()
                .filter(|task| task.node == node)
                .count()
                >= MAX_TASKS
            {
                return Err(Fault::Limited);
            }
            table.tasks.insert(
                id,
                Task {
                    node,
                    conn,
                    written: Some(write),
                    reply,
                },
            );
            (conn, frames)
        };
        let sent = Sent {
            pending: Pending { hub: self, id },
            node,
            conn,
            reply: replied,
        };
        let frame = Frame {
            kind: "task".to_owned(),
            id,
            text: call,
            ..Frame::default()
        };
        match time::timeout(SEND_TIMEOUT, frames.send(frame)).await {
            Ok(Ok(())) => Ok((sent, written)),
            _ => Err(Fault::Unavailable),
        }
    }

    /// Notes that the link wrote the frame of task `id` to its socket.
    fn written(&self, id: u64) {
        if let Some(task) = self.table().tasks.get_mut(&id)
            && let Some(written) = task.written.take()
        {
            let _ = written.send(());
        }
    }

    /// The only linked node whose link has every bit of `scope`;
    /// `Unavailable` for none, `Conflict` for several. Reads no grant.
    pub(crate) fn only(&self, scope: u32) -> Result<i64, Fault> {
        let table = self.table();
        let mut eligible = table
            .links
            .iter()
            .filter(|(_, link)| link.scopes & scope == scope)
            .map(|(node, _)| *node);
        match (eligible.next(), eligible.next()) {
            (Some(node), None) => Ok(node),
            (None, _) => Err(Fault::Unavailable),
            (Some(_), Some(_)) => Err(Fault::Conflict),
        }
    }

    /// [`Hub::only`], checked against the node's current grant.
    async fn choose(&self, pool: &PgPool, scope: u32) -> Result<i64, Fault> {
        let node = self.only(scope)?;
        self.allowed(pool, node, scope).await?;
        Ok(node)
    }

    /// Opens a screen stream to `node`, which must be active, granted and
    /// linked with [`SCREEN`], and answer `opened` within
    /// [`OPEN_TIMEOUT`]. Faults: `Invalid` or `Forbidden` as for
    /// [`Hub::allowed`], `Conflict` while the node already has a stream,
    /// `Unavailable` otherwise.
    pub async fn open(&self, pool: &PgPool, node: i64) -> Result<Stream, Fault> {
        self.allowed(pool, node, SCREEN).await?;
        let id = self.next_id();
        let (opened, confirmed) = oneshot::channel();
        let (data, received) = mpsc::channel(STREAM_QUEUE);
        let frames = {
            let mut table = self.table();
            let link = table
                .links
                .get(&node)
                .filter(|link| link.scopes & SCREEN != 0)
                .ok_or(Fault::Unavailable)?;
            let (conn, frames) = (link.conn, link.frames.clone());
            if table.streams.values().any(|channel| channel.node == node) {
                return Err(Fault::Conflict);
            }
            table.streams.insert(
                id,
                Channel {
                    node,
                    conn,
                    opened: Some(opened),
                    data,
                },
            );
            frames
        };
        // From here on, dropping the stream on failure unregisters it and
        // tells the node to close.
        let stream = Stream {
            id,
            hub: self.clone(),
            frames,
            data: received,
        };
        let frame = Frame {
            kind: "open".to_owned(),
            id,
            ..Frame::default()
        };
        match time::timeout(SEND_TIMEOUT, stream.frames.send(frame)).await {
            Ok(Ok(())) => {}
            _ => return Err(Fault::Unavailable),
        }
        match time::timeout(OPEN_TIMEOUT, confirmed).await {
            Ok(Ok(())) => Ok(stream),
            _ => Err(Fault::Unavailable),
        }
    }

    /// Registers a new link of `node`, superseding an older one.
    fn attach(
        &self,
        node: i64,
        granted: u32,
        scopes: u32,
        frames: mpsc::Sender<Frame>,
    ) -> Attached {
        let conn = self.next_id();
        let (kick, kicked) = oneshot::channel();
        let link = Link {
            conn,
            granted,
            scopes,
            frames,
            kick: Some(kick),
        };
        if let Some(old) = self.table().links.insert(node, link)
            && let Some(kick) = old.kick
        {
            let _ = kick.send(Kick::Replaced);
        }
        Attached {
            hub: self.clone(),
            node,
            conn,
            kicked,
        }
    }

    /// Routes one frame a node sent after `ready`. Answers a frame to send
    /// back, if any; `Invalid` for a kind a node may not send.
    async fn inbound(&self, node: i64, conn: u64, frame: Frame) -> Result<Option<Frame>, Fault> {
        let mine = |owner: i64, link: u64| owner == node && link == conn;
        match frame.kind.as_str() {
            "result" => {
                let mut table = self.table();
                if table
                    .tasks
                    .get(&frame.id)
                    .is_some_and(|task| mine(task.node, task.conn))
                    && let Some(task) = table.tasks.remove(&frame.id)
                {
                    let _ = task.reply.send((frame.text, frame.data));
                }
                // A late result of a task that timed out is dropped.
                Ok(None)
            }
            "opened" => {
                let mut table = self.table();
                let opened = table
                    .streams
                    .get_mut(&frame.id)
                    .filter(|channel| mine(channel.node, channel.conn))
                    .map(|channel| channel.opened.take());
                match opened {
                    Some(Some(opened)) => {
                        let _ = opened.send(());
                        Ok(None)
                    }
                    Some(None) => Err(Fault::Invalid),
                    // The stream is gone already: ask the node to close.
                    None => Ok(Some(close(frame.id))),
                }
            }
            "close" => {
                let mut table = self.table();
                if table
                    .streams
                    .get(&frame.id)
                    .is_some_and(|channel| mine(channel.node, channel.conn))
                {
                    table.streams.remove(&frame.id);
                }
                Ok(None)
            }
            "rfb" => {
                let data = {
                    let table = self.table();
                    match table.streams.get(&frame.id) {
                        Some(channel) if mine(channel.node, channel.conn) => {
                            if channel.opened.is_some() {
                                return Err(Fault::Invalid);
                            }
                            channel.data.clone()
                        }
                        // Bytes of a stream the engine closed already.
                        _ => return Ok(None),
                    }
                };
                match time::timeout(SEND_TIMEOUT, data.send(frame.data)).await {
                    Ok(Ok(())) => Ok(None),
                    // The viewer is gone or stalled: end the stream.
                    _ => {
                        self.table().streams.remove(&frame.id);
                        Ok(Some(close(frame.id)))
                    }
                }
            }
            _ => Err(Fault::Invalid),
        }
    }

    /// Unregisters stream `id`; whether it was still registered.
    fn forget(&self, id: u64) -> bool {
        self.table().streams.remove(&id).is_some()
    }

    fn live(&self, id: u64) -> bool {
        self.table().streams.contains_key(&id)
    }
}

fn close(id: u64) -> Frame {
    Frame {
        kind: "close".to_owned(),
        id,
        ..Frame::default()
    }
}

/// Removes a task's entry however its wait ends.
struct Pending<'a> {
    hub: &'a Hub,
    id: u64,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.hub.table().tasks.remove(&self.id);
    }
}

/// A node's registration in the hub for the lifetime of its link.
struct Attached {
    hub: Hub,
    node: i64,
    conn: u64,
    kicked: oneshot::Receiver<Kick>,
}

impl Drop for Attached {
    /// Unregisters the link and ends its tasks and streams: their waiters
    /// see the channels close.
    fn drop(&mut self) {
        let conn = self.conn;
        let mut table = self.hub.table();
        if table
            .links
            .get(&self.node)
            .is_some_and(|link| link.conn == conn)
        {
            table.links.remove(&self.node);
        }
        table.tasks.retain(|_, task| task.conn != conn);
        table.streams.retain(|_, channel| channel.conn != conn);
    }
}

/// One screen stream to a node: raw RFB bytes in both directions. Dropping
/// it closes the stream on the node.
pub struct Stream {
    id: u64,
    hub: Hub,
    frames: mpsc::Sender<Frame>,
    data: mpsc::Receiver<Vec<u8>>,
}

impl Stream {
    /// Sends 1..=[`MAX_DATA`] bytes to the node (`Invalid` otherwise);
    /// `Unavailable` once the stream or the link closed.
    pub async fn send(&self, bytes: Vec<u8>) -> Result<(), Fault> {
        if bytes.is_empty() || bytes.len() > MAX_DATA {
            return Err(Fault::Invalid);
        }
        if !self.hub.live(self.id) {
            return Err(Fault::Unavailable);
        }
        let frame = Frame {
            kind: "rfb".to_owned(),
            id: self.id,
            data: bytes,
            ..Frame::default()
        };
        match time::timeout(SEND_TIMEOUT, self.frames.send(frame)).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(Fault::Unavailable),
        }
    }

    /// Next bytes from the node; `None` once the node closed the stream,
    /// the link ended, or the node's grant or device was withdrawn.
    pub async fn recv(&mut self) -> Option<Vec<u8>> {
        self.data.recv().await
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if !self.hub.forget(self.id) {
            return;
        }
        if let Err(mpsc::error::TrySendError::Full(frame)) = self.frames.try_send(close(self.id))
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let frames = self.frames.clone();
            runtime.spawn(async move {
                let _ = time::timeout(SEND_TIMEOUT, frames.send(frame)).await;
            });
        }
    }
}

#[derive(Deserialize)]
struct Reply<T> {
    jsonrpc: String,
    id: u64,
    result: Option<T>,
    error: Option<RpcError>,
}

#[derive(Deserialize)]
struct ToolList {
    tools: Vec<Listed>,
}

/// One tool of a `tools/list` answer; only its name is read.
#[derive(Deserialize)]
struct Listed {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToolResult {
    content: Vec<Content>,
    #[serde(default)]
    is_error: bool,
}

#[derive(Deserialize)]
struct Content {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
struct RpcError {
    code: i64,
}

/// The tool text of the MCP response `text` to request `id`, bounded to
/// [`MAX_RESULT_TEXT`]. JSON-RPC errors become a bare fault: `Invalid` for
/// a request the node rejected as malformed, `Unavailable` otherwise.
fn outcome(id: u64, text: &str) -> Result<String, Fault> {
    let (text, failed) = tool_text(id, text)?;
    Ok(shown(text, failed))
}

/// Tool text bounded to [`MAX_RESULT_TEXT`], prefixed with `error: ` when
/// the tool `failed`.
fn shown(mut text: String, failed: bool) -> String {
    text.truncate(text.floor_char_boundary(MAX_RESULT_TEXT));
    if failed {
        format!("error: {text}")
    } else {
        text
    }
}

/// The tool text of the MCP response `text` to request `id` and whether
/// the tool failed. Faults as for [`outcome`].
fn tool_text(id: u64, text: &str) -> Result<(String, bool), Fault> {
    if text.len() > MAX_TEXT {
        return Err(Fault::Unavailable);
    }
    let reply: Reply<ToolResult> = serde_json::from_str(text).map_err(|_| Fault::Unavailable)?;
    if reply.jsonrpc != "2.0" || reply.id != id {
        return Err(Fault::Unavailable);
    }
    let result = match (reply.result, reply.error) {
        (Some(result), None) => result,
        (None, Some(error)) if matches!(error.code, -32602..=-32600) => {
            return Err(Fault::Invalid);
        }
        _ => return Err(Fault::Unavailable),
    };
    result
        .content
        .into_iter()
        .next()
        .filter(|content| content.kind == "text")
        .map(|content| (content.text, result.is_error))
        .ok_or(Fault::Unavailable)
}

/// What an observation or a browser action answered.
struct Captured {
    /// The tool's whole text.
    text: String,
    /// Whether the tool failed.
    failed: bool,
    /// The image with its MIME type.
    image: Option<(&'static str, Vec<u8>)>,
}

impl From<Captured> for ToolOutput {
    fn from(captured: Captured) -> Self {
        Self {
            text: shown(captured.text, captured.failed),
            image: captured.image.map(|(mime, data)| Image {
                mime,
                data: STANDARD.encode(data),
            }),
            observation: true,
        }
    }
}

/// The MCP response `text` to request `id` with the `result` frame's
/// `data`. A successful answer that is `imaged` must carry one PNG or JPEG
/// of at most [`MAX_IMAGE`] bytes; a tool error, a JSON-RPC error, and an
/// answer that is not `imaged` must carry none. Anything else is
/// `Unavailable`; other faults as for [`outcome`].
fn captured(id: u64, text: &str, data: Vec<u8>, imaged: bool) -> Result<Captured, Fault> {
    let (text, failed) = match tool_text(id, text) {
        Ok(answer) => answer,
        Err(_) if !data.is_empty() => return Err(Fault::Unavailable),
        Err(fault) => return Err(fault),
    };
    let image = match (failed || !imaged, data.is_empty()) {
        (true, true) => None,
        (false, false) if data.len() <= MAX_IMAGE => {
            let mime = node_wire::image_mime(&data).ok_or(Fault::Unavailable)?;
            Some((mime, data))
        }
        _ => return Err(Fault::Unavailable),
    };
    Ok(Captured {
        text,
        failed,
        image,
    })
}

/// The agent's output of an observation; see [`captured`].
fn observed(id: u64, text: &str, data: Vec<u8>, imaged: bool) -> Result<ToolOutput, Fault> {
    captured(id, text, data, imaged).map(ToolOutput::from)
}

/// The [`TOOLS`] within `scopes` that the MCP `tools/list` response `text`
/// to request `id` lists, in [`TOOLS`] order. A response that is too long,
/// malformed, for another request, or a JSON-RPC error is `Unavailable`.
fn offered(id: u64, text: &str, scopes: u32) -> Result<Vec<&'static str>, Fault> {
    if text.len() > MAX_TEXT {
        return Err(Fault::Unavailable);
    }
    let reply: Reply<ToolList> = serde_json::from_str(text).map_err(|_| Fault::Unavailable)?;
    if reply.jsonrpc != "2.0" || reply.id != id || reply.error.is_some() {
        return Err(Fault::Unavailable);
    }
    let listed = reply.result.ok_or(Fault::Unavailable)?.tools;
    Ok(TOOLS
        .into_iter()
        .filter(|&(name, scope)| {
            scopes & scope == scope && listed.iter().any(|tool| tool.name == name)
        })
        .map(|(name, _)| name)
        .collect())
}

/// Upgrades `GET /node` to a node link. Requests carrying an `Origin`
/// come from a browser and are refused.
pub async fn upgrade(
    State(state): State<AppState>,
    Extension(address): Extension<ClientAddr>,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    if headers.contains_key(header::ORIGIN) {
        return http::fault(Fault::Forbidden);
    }
    let Ok(upgrade) = upgrade else {
        return http::fault(Fault::Invalid);
    };
    let mut response = upgrade
        .max_message_size(MAX_FRAME)
        .max_frame_size(MAX_FRAME)
        .max_write_buffer_size(4 * MAX_SENT_FRAME)
        .on_upgrade(move |socket| async move {
            let mut link = Connection {
                socket,
                address,
                last_seen: Instant::now(),
            };
            let code = match link.run(&state.nodes, &state.pool).await {
                Stop::Gone => return,
                Stop::Rescope => close_code::AGAIN,
                Stop::Close(fault) => {
                    tracing::debug!(fault = fault.code(), "node link closed");
                    match fault {
                        Fault::Invalid => close_code::INVALID,
                        Fault::Limited => close_code::AGAIN,
                        Fault::Unavailable => close_code::ERROR,
                        Fault::Unauthorized | Fault::Forbidden | Fault::Conflict => {
                            close_code::POLICY
                        }
                    }
                }
            };
            link.close(code).await;
        });
    response
        .headers_mut()
        .insert(HOSTNAME_HEADER, HeaderValue::from_static("1"));
    response
}

/// Why a link ends.
enum Stop {
    /// The node closed, vanished, or broke the transport.
    Gone,
    /// The grant changed: the node should reconnect at once.
    Rescope,
    /// The engine ends the link.
    Close(Fault),
}

impl From<Fault> for Stop {
    fn from(fault: Fault) -> Self {
        Self::Close(fault)
    }
}

struct Connection {
    socket: WebSocket,
    /// Admitted client of the upgrade request.
    address: ClientAddr,
    last_seen: Instant,
}

impl Connection {
    async fn run(&mut self, hub: &Hub, pool: &PgPool) -> Stop {
        match self.serve(hub, pool).await {
            Ok(never) => match never {},
            Err(stop) => stop,
        }
    }

    async fn serve(&mut self, hub: &Hub, pool: &PgPool) -> Result<std::convert::Infallible, Stop> {
        let auth = time::timeout(AUTH_TIMEOUT, self.receive())
            .await
            .map_err(|_| Fault::Unauthorized)??;
        if auth.kind != "auth" {
            return Err(Fault::Invalid.into());
        }
        let keys = Auth::new(pool.clone());
        let principal = keys.verify(&auth.text).await?;
        if principal.kind != Kind::Node {
            return Err(Fault::Forbidden.into());
        }
        let node = principal.id;
        let grant = granted(pool, node).await.map_err(|fault| match fault {
            // Revoked between the two reads.
            Fault::Invalid => Fault::Unauthorized,
            other => other,
        })?;
        let hostname = Some(auth.hostname.as_str()).filter(|name| !name.is_empty());
        keys.connected(node, self.address.ip(), hostname).await?;
        let scopes = grant & auth.scopes;
        let (frames, mut outgoing) = mpsc::channel(FRAME_QUEUE);
        let mut attached = hub.attach(node, grant, scopes, frames);
        self.send(Frame {
            kind: "ready".to_owned(),
            scopes,
            ..Frame::default()
        })
        .await?;
        let mut poll = time::interval(POLL_INTERVAL);
        poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
        poll.reset();
        let mut ping = time::interval(PING_INTERVAL);
        ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
        ping.reset();
        loop {
            tokio::select! {
                frame = self.receive() => {
                    if let Some(reply) = hub.inbound(node, attached.conn, frame?).await? {
                        self.send(reply).await?;
                    }
                }
                Some(frame) = outgoing.recv() => {
                    let task = (frame.kind == "task").then_some(frame.id);
                    self.send(frame).await?;
                    if let Some(id) = task {
                        hub.written(id);
                    }
                }
                kick = &mut attached.kicked => return Err(match kick {
                    Ok(Kick::Rescope) => Stop::Rescope,
                    Ok(Kick::Replaced) | Err(_) => Fault::Conflict.into(),
                }),
                _ = poll.tick() => match granted(pool, node).await {
                    Ok(now) if now == grant => {}
                    Ok(_) => return Err(Stop::Rescope),
                    Err(Fault::Invalid) => return Err(Fault::Unauthorized.into()),
                    Err(fault) => return Err(fault.into()),
                },
                _ = ping.tick() => {
                    if self.last_seen.elapsed() >= IDLE_TIMEOUT {
                        return Err(Stop::Gone);
                    }
                    self.transmit(Message::Ping(Default::default())).await?;
                }
            }
        }
    }

    /// Next node frame. Text frames and frames that fail validation are
    /// `Invalid`; a close, a transport error (including an oversized
    /// frame), or the end of the stream ends the link silently.
    async fn receive(&mut self) -> Result<Frame, Stop> {
        loop {
            let message = self.socket.recv().await;
            self.last_seen = Instant::now();
            match message {
                Some(Ok(Message::Binary(bytes))) => {
                    return node_wire::decode(&bytes).map_err(|_| Fault::Invalid.into());
                }
                Some(Ok(Message::Text(_))) => return Err(Fault::Invalid.into()),
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                Some(Ok(Message::Close(_)) | Err(_)) | None => return Err(Stop::Gone),
            }
        }
    }

    async fn send(&mut self, frame: Frame) -> Result<(), Stop> {
        let bytes = node_wire::encode(&frame).map_err(|_| Fault::Unavailable)?;
        self.transmit(Message::Binary(bytes.into())).await
    }

    async fn transmit(&mut self, message: Message) -> Result<(), Stop> {
        match time::timeout(SEND_TIMEOUT, self.socket.send(message)).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(Stop::Gone),
        }
    }

    async fn close(&mut self, code: u16) {
        let frame = Message::Close(Some(CloseFrame {
            code,
            reason: Utf8Bytes::default(),
        }));
        let _ = time::timeout(SEND_TIMEOUT, self.socket.send(frame)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(id: u64, result: &str) -> String {
        format!(r#"{{"jsonrpc":"2.0","id":{id},{result}}}"#)
    }

    #[test]
    fn reads_tool_text_and_tool_errors() {
        let ok = reply(
            7,
            r#""result":{"content":[{"type":"text","text":"hi"}],"isError":false}"#,
        );
        assert_eq!(outcome(7, &ok), Ok("hi".to_owned()));
        let failed = reply(
            7,
            r#""result":{"content":[{"type":"text","text":"denied"}],"isError":true}"#,
        );
        assert_eq!(outcome(7, &failed), Ok("error: denied".to_owned()));
        let long = "é".repeat(MAX_RESULT_TEXT);
        let big = reply(
            7,
            &format!(r#""result":{{"content":[{{"type":"text","text":"{long}"}}]}}"#),
        );
        let text = outcome(7, &big).expect("bounded text");
        assert!(text.len() <= MAX_RESULT_TEXT && text.chars().all(|c| c == 'é'));
    }

    #[test]
    fn refuses_mismatched_or_malformed_replies() {
        let text = r#""result":{"content":[{"type":"text","text":"hi"}]}"#;
        assert_eq!(outcome(8, &reply(7, text)), Err(Fault::Unavailable));
        assert_eq!(
            outcome(7, &reply(7, text).replace("2.0", "1.0")),
            Err(Fault::Unavailable)
        );
        for bad in [
            r#""result":{"content":[]}"#,
            r#""result":{"content":[{"type":"image","data":"x"}]}"#,
            r#""result":{"content":[{"type":"text","text":"hi"}]},"error":{"code":1}"#,
            r#""error":{"code":-32000,"message":"node busy"}"#,
        ] {
            assert_eq!(outcome(7, &reply(7, bad)), Err(Fault::Unavailable), "{bad}");
        }
        assert_eq!(
            outcome(7, &reply(7, r#""error":{"code":-32602,"message":"x"}"#)),
            Err(Fault::Invalid)
        );
        assert_eq!(outcome(7, "not json"), Err(Fault::Unavailable));
    }

    #[test]
    fn keeps_only_known_offered_tools_within_scopes() {
        let listed = reply(
            3,
            r#""result":{"tools":[{"name":"computer_observe"},{"name":"computer","inputSchema":{}},
            {"name":"rm_rf"},{"name":"write_file","description":"x"},{"name":"shell"},
            {"name":"shell"},{"name":"read_file"},{"name":"get_desktop_state"}],"nextCursor":"c"}"#,
        );
        assert_eq!(
            offered(3, &listed, ALL),
            Ok(vec![
                "shell",
                "read_file",
                "write_file",
                "computer",
                "computer_observe"
            ])
        );
        assert_eq!(
            offered(3, &listed, SCREEN),
            Ok(vec!["computer", "computer_observe"])
        );
        assert_eq!(
            offered(3, &listed, FILES),
            Ok(vec!["read_file", "write_file"])
        );
        assert_eq!(
            offered(3, &reply(3, r#""result":{"tools":[]}"#), ALL),
            Ok(vec![])
        );
        for bad in [
            r#""result":{"tools":[{"title":"shell"}]}"#,
            r#""result":{"tools":[{"name":7}]}"#,
            r#""result":{"tools":{}}"#,
            r#""result":{}"#,
            r#""error":{"code":-32601,"message":"no"}"#,
            r#""result":{"tools":[]},"error":{"code":1}"#,
        ] {
            assert_eq!(
                offered(3, &reply(3, bad), ALL),
                Err(Fault::Unavailable),
                "{bad}"
            );
        }
        assert_eq!(offered(4, &listed, ALL), Err(Fault::Unavailable));
        assert_eq!(offered(3, "[]", ALL), Err(Fault::Unavailable));
    }

    /// 1×1 grayscale PNG.
    const PNG: [u8; 67] = *b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01\x08\0\0\0\0\x3a\x7e\x9b\x55\
        \0\0\0\x0aIDAT\x78\x9c\x63\x00\x01\x00\x00\x05\x00\x01\x0d\x0a\x2d\xb4\0\0\0\0IEND\xae\x42\x60\x82";
    /// Start of image, an APP0 marker, end of image.
    const JPEG: [u8; 8] = [0xff, 0xd8, 0xff, 0xe0, 0x00, 0x02, 0xff, 0xd9];
    const OK: &str = r#""result":{"content":[{"type":"text","text":"seen"}],"isError":false}"#;
    const FAILED: &str =
        r#""result":{"content":[{"type":"text","text":"no window"}],"isError":true}"#;

    #[test]
    fn releases_one_recognized_image_with_a_successful_capture() {
        let png = observed(7, &reply(7, OK), PNG.to_vec(), true).expect("png");
        assert_eq!(
            png,
            ToolOutput {
                text: "seen".to_owned(),
                image: Some(Image {
                    mime: "image/png",
                    data: STANDARD.encode(PNG),
                }),
                observation: true,
            }
        );
        let jpeg = observed(7, &reply(7, OK), JPEG.to_vec(), true).expect("jpeg");
        assert_eq!(jpeg.image.map(|image| image.mime), Some("image/jpeg"));
        // list_windows answers text only.
        assert_eq!(
            observed(7, &reply(7, OK), Vec::new(), false),
            Ok(ToolOutput {
                text: "seen".to_owned(),
                image: None,
                observation: true,
            })
        );
        // A tool error is an observation without an image.
        for imaged in [true, false] {
            assert_eq!(
                observed(7, &reply(7, FAILED), Vec::new(), imaged),
                Ok(ToolOutput {
                    text: "error: no window".to_owned(),
                    image: None,
                    observation: true,
                })
            );
        }
    }

    #[test]
    fn a_capture_without_a_valid_image_is_never_a_success() {
        let truncated = PNG[..PNG.len() - 1].to_vec();
        // A well-formed PNG one IEND chunk past the bound.
        let mut oversized = PNG[..PNG.len() - 12].to_vec();
        oversized.resize(MAX_IMAGE, 0);
        oversized.extend_from_slice(&PNG[PNG.len() - 12..]);
        for data in [
            Vec::new(),
            b"not an image".to_vec(),
            truncated,
            oversized,
            b"GIF89a\x01\0\x01\0;".to_vec(),
        ] {
            assert_eq!(
                observed(7, &reply(7, OK), data, true),
                Err(Fault::Unavailable)
            );
        }
    }

    #[test]
    fn refuses_unsolicited_images() {
        // On list_windows, on a tool error, on a JSON-RPC error, and on a
        // reply to another request.
        assert_eq!(
            observed(7, &reply(7, OK), PNG.to_vec(), false),
            Err(Fault::Unavailable)
        );
        for imaged in [true, false] {
            assert_eq!(
                observed(7, &reply(7, FAILED), PNG.to_vec(), imaged),
                Err(Fault::Unavailable)
            );
        }
        let rejected = reply(7, r#""error":{"code":-32602,"message":"x"}"#);
        assert_eq!(
            observed(7, &rejected, Vec::new(), true),
            Err(Fault::Invalid)
        );
        assert_eq!(
            observed(7, &rejected, PNG.to_vec(), true),
            Err(Fault::Unavailable)
        );
        assert_eq!(
            observed(8, &reply(7, OK), PNG.to_vec(), true),
            Err(Fault::Unavailable)
        );
        // Any other tool, and tools/list, never takes data.
        let answer = Answer {
            id: 7,
            node: 1,
            conn: 1,
            text: reply(7, OK),
            data: PNG.to_vec(),
        };
        assert!(matches!(answer.plain(), Err(Fault::Unavailable)));
    }

    #[test]
    fn debug_never_shows_tool_text_or_image_bytes() {
        let output = ToolOutput {
            text: "secret window title".to_owned(),
            image: Some(Image {
                mime: "image/png",
                data: STANDARD.encode(PNG),
            }),
            observation: true,
        };
        let shown = format!("{output:?}");
        assert!(!shown.contains("secret") && !shown.contains(&STANDARD.encode(PNG)));
        assert!(shown.contains("image/png"));
    }

    #[test]
    fn routes_the_original_screenshot_request_to_the_observe_tool() {
        let request = risk::parse(r#"/computer@7 {"action":"screenshot"}"#)
            .expect("parsed")
            .expect("node action");
        assert_eq!(request.node, Some(7));
        assert!(matches!(
            Call::of(request.op),
            Ok(Call::Observe(Observation::Screenshot))
        ));
        let request = risk::parse(r#"/computer {"type":"key","key":"enter"}"#)
            .expect("parsed")
            .expect("node action");
        match Call::of(request.op) {
            Ok(Call::Tool {
                scope,
                tool,
                arguments,
            }) => {
                assert_eq!((scope, tool), (SCREEN, "computer"));
                assert_eq!(
                    arguments,
                    json!({ "action": { "type": "key", "key": "enter" } })
                );
            }
            _ => panic!("input action"),
        }
    }

    #[test]
    fn a_window_input_keeps_its_window_and_half_a_window_is_refused() {
        let route = |text: &str| {
            let request = risk::parse(text).expect("parsed").expect("node action");
            Call::of(request.op)
        };
        match route(r#"/computer@7 {"type":"type","pid":42,"window_id":9,"text":"hi"}"#) {
            Ok(Call::Tool {
                scope,
                tool,
                arguments,
            }) => {
                assert_eq!((scope, tool), (SCREEN, "computer"));
                assert_eq!(
                    arguments,
                    json!({
                        "action": { "type": "type", "pid": 42, "window_id": 9, "text": "hi" },
                    })
                );
            }
            _ => panic!("window input"),
        }
        assert!(matches!(
            route(r#"/computer@7 {"type":"type","pid":42,"text":"hi"}"#),
            Err(Fault::Invalid)
        ));
    }

    #[tokio::test]
    async fn plain_execute_refuses_observations_before_dispatch() {
        let hub = Hub::default();
        let (frames, mut sent) = mpsc::channel(FRAME_QUEUE);
        let _link = hub.attach(7, SCREEN, SCREEN, frames);
        let pool = PgPool::connect_lazy("postgres://croffle@127.0.0.1:1/croffle").expect("lazy");
        for action in [
            r#"{"action":"screenshot"}"#,
            r#"{"type":"screenshot"}"#,
            r#"{"type":"get_desktop_state"}"#,
            r#"{"type":"list_windows","app":"Notes"}"#,
            r#"{"type":"get_window_state","pid":1,"window_id":2}"#,
            r#"{"type":"get_window_state","pid":1,"window_id":2,"screenshot":false}"#,
            r#"{"type":"zoom","pid":1,"window_id":2,"x1":0,"y1":0,"x2":9,"y2":9}"#,
        ] {
            for text in [
                format!("/computer@7 {action}"),
                format!("/computer {action}"),
            ] {
                assert_eq!(
                    hub.execute(&pool, 1, &text).await,
                    Err(Fault::Invalid),
                    "{text}"
                );
            }
        }
        assert!(sent.try_recv().is_err());
    }

    #[tokio::test]
    async fn binds_a_result_to_its_task_node_and_link() {
        let hub = Hub::default();
        let (frames, mut sent) = mpsc::channel(FRAME_QUEUE);
        let link = hub.attach(1, SCREEN, SCREEN, frames);
        let (other, _other_sent) = mpsc::channel(FRAME_QUEUE);
        let intruder = hub.attach(2, SCREEN, SCREEN, other);
        let waiting = tokio::spawn({
            let hub = hub.clone();
            async move {
                hub.task(1, SCREEN, "tools/call", None).await.map(|answer| {
                    (
                        answer.id,
                        answer.node,
                        answer.conn,
                        answer.text,
                        answer.data,
                    )
                })
            }
        });
        let task = sent.recv().await.expect("task frame");
        let result = |text: &str, data: &[u8]| Frame {
            kind: "result".to_owned(),
            id: task.id,
            text: text.to_owned(),
            data: data.to_vec(),
            ..Frame::default()
        };
        // Another node, or a stale link of the same node, cannot answer it.
        assert_eq!(
            hub.inbound(2, intruder.conn, result("forged", &JPEG)).await,
            Ok(None)
        );
        assert_eq!(
            hub.inbound(1, link.conn + 1_000, result("stale", &JPEG))
                .await,
            Ok(None)
        );
        assert!(hub.table().tasks.contains_key(&task.id));
        assert_eq!(
            hub.inbound(1, link.conn, result("real", &PNG)).await,
            Ok(None)
        );
        let answer = waiting.await.expect("joined").map_err(|fault| fault.code());
        assert_eq!(
            answer,
            Ok((task.id, 1, link.conn, "real".to_owned(), PNG.to_vec()))
        );
        // A second answer to the finished task goes nowhere.
        assert_eq!(
            hub.inbound(1, link.conn, result("again", &PNG)).await,
            Ok(None)
        );
        assert!(hub.table().tasks.is_empty());
    }

    #[tokio::test]
    async fn announces_a_task_only_once_its_link_wrote_it() {
        let hub = Hub::default();
        let (frames, mut queue) = mpsc::channel(FRAME_QUEUE);
        let link = hub.attach(7, SCREEN, SCREEN, frames);

        // Queued is not written: nothing is announced until the link says so,
        // and then before the node answers.
        let (sent, written) = hub
            .send(7, SCREEN, "tools/call", None)
            .await
            .expect("queued");
        let task = queue.recv().await.expect("task frame");
        let (used, mut announced) = mpsc::unbounded_channel();
        let tell = |node| {
            used.send(node).expect("test listens");
            std::future::ready(())
        };
        let mut waiting = Box::pin(sent.announced(written, tell));
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(waiting.as_mut().poll(&mut context).is_pending());
        assert!(announced.try_recv().is_err());
        hub.written(task.id);
        hub.written(task.id);
        assert!(waiting.as_mut().poll(&mut context).is_pending());
        assert_eq!(announced.try_recv(), Ok(7));
        let result = Frame {
            kind: "result".to_owned(),
            id: task.id,
            text: "done".to_owned(),
            ..Frame::default()
        };
        assert_eq!(hub.inbound(7, link.conn, result).await, Ok(None));
        assert_eq!(
            waiting.await.map(|answer| answer.text),
            Ok("done".to_owned())
        );
        assert!(announced.try_recv().is_err());

        // A link that ends with the task still queued announces nothing.
        let (sent, written) = hub
            .send(7, SCREEN, "tools/call", None)
            .await
            .expect("queued");
        drop(link);
        let lost = sent.announced(written, tell).await;
        assert_eq!(lost.map(|answer| answer.text), Err(Fault::Unavailable));
        assert!(announced.try_recv().is_err());
        assert!(hub.table().tasks.is_empty());
    }

    #[test]
    fn releases_only_through_the_current_link_with_the_scope() {
        let hub = Hub::default();
        let (frames, _sent) = mpsc::channel(FRAME_QUEUE);
        let first = hub.attach(1, SCREEN, SCREEN, frames.clone());
        assert_eq!(hub.current(1, first.conn, SCREEN), Ok(()));
        assert_eq!(hub.current(2, first.conn, SCREEN), Err(Fault::Unavailable));
        let newer = hub.attach(1, SCREEN, SCREEN, frames.clone());
        assert_eq!(hub.current(1, first.conn, SCREEN), Err(Fault::Unavailable));
        assert_eq!(hub.current(1, newer.conn, SCREEN), Ok(()));
        let rescoped = hub.attach(1, ALL, FILES, frames);
        assert_eq!(
            hub.current(1, rescoped.conn, SCREEN),
            Err(Fault::Unavailable)
        );
        let conn = rescoped.conn;
        drop(rescoped);
        assert_eq!(hub.current(1, conn, FILES), Err(Fault::Unavailable));
    }
}
