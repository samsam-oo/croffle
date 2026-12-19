//! Paired nodes: approval scopes, the `/node` link, task relay, and screen
//! streams.
//!
//! A node pairs like a device (see [`crate::auth`]) and starts pending: it
//! may use nothing until a device approves it in the app
//! (`POST /api/nodes/{id}/scopes`) or the operator runs `grant`. Scopes
//! are the bits [`SHELL`], [`FILES`], and [`SCREEN`]; 0 withdraws them.
//!
//! - `GET /node` is the node link. The first binary frame must be `auth`
//!   with an active node key and the scopes the node offers, within
//!   [`AUTH_TIMEOUT`]. The engine answers `ready` with the effective scopes:
//!   granted ∩ offered, 0 while pending. The link stays open while pending.
//!   Every [`POLL_INTERVAL`] the engine re-reads the node and its grant and
//!   closes the link when the node was revoked (1008) or the grant changed
//!   (1013), so the node re-authenticates with fresh scopes; an approval in
//!   the app closes it at once. A newer link of the same node supersedes the
//!   older one (1008). The engine pings every [`PING_INTERVAL`] and drops a
//!   link silent for [`IDLE_TIMEOUT`].
//! - `GET /api/nodes` answers every active node, pending ones included, as
//!   `[{"id":n,"scopes":n,"online":bool}]` with the granted scopes.
//! - `POST /api/nodes/{id}/scopes` `{"scopes":n}` (0..=7) stores the grant
//!   and answers the node in the same form.
//!
//! [`Hub::execute`] turns a chat action into an MCP `tools/call` request
//! for one node and waits for its reply; [`Hub::open`] tunnels one screen
//! stream to a node. Both check the database first, so revocation and
//! withdrawn scopes apply to the next call even before the link closes.
//! Every queue and wait is bounded. The hub lives in one engine process: a
//! node linked to another instance is offline here. Nothing here logs keys,
//! frame contents, commands, or results.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::extract::rejection::PathRejection;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket, WebSocketUpgrade, close_code};
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{self, Instant, MissedTickBehavior};

use crate::Fault;
use crate::api;
use crate::auth::{Auth, Kind};
use crate::http::{self, AppState};
use crate::node_wire::{self, ALL, FILES, Frame, MAX_DATA, MAX_FRAME, MAX_TEXT, SCREEN, SHELL};
use crate::risk::{self, Op};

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
/// Longest result text kept from a node reply, in bytes.
pub const MAX_RESULT_TEXT: usize = 12 * 1024;

/// Frames queued towards one node.
const FRAME_QUEUE: usize = 64;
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
         WHERE id = $1 AND kind = 'node' AND revoked_at IS NULL \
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

/// Granted scopes of an active node; `Invalid` for anything else.
async fn granted(pool: &PgPool, node: i64) -> Result<u32, Fault> {
    let scopes: i32 = sqlx::query_scalar(
        "SELECT coalesce(g.scopes, 0) FROM croffle.devices d \
         LEFT JOIN croffle.node_grants g ON g.node_id = d.id \
         WHERE d.id = $1 AND d.kind = 'node' AND d.revoked_at IS NULL",
    )
    .bind(node)
    .fetch_optional(pool)
    .await?
    .ok_or(Fault::Invalid)?;
    u32::try_from(scopes).map_err(|_| Fault::Unavailable)
}

/// A node as listed to devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct NodeInfo {
    pub id: i64,
    /// Granted scopes; 0 while pending.
    pub scopes: u32,
    /// Whether the node is linked to this engine process.
    pub online: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetScopes {
    scopes: u32,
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

/// A task waiting for its `result`.
struct Task {
    node: i64,
    conn: u64,
    reply: oneshot::Sender<String>,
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

    /// Every active node, oldest first, with its granted scopes.
    pub async fn nodes(&self, pool: &PgPool) -> Result<Vec<NodeInfo>, Fault> {
        let rows: Vec<(i64, i32)> = sqlx::query_as(
            "SELECT d.id, coalesce(g.scopes, 0) FROM croffle.devices d \
             LEFT JOIN croffle.node_grants g ON g.node_id = d.id \
             WHERE d.kind = 'node' AND d.revoked_at IS NULL ORDER BY d.id",
        )
        .fetch_all(pool)
        .await?;
        let table = self.table();
        rows.into_iter()
            .map(|(id, scopes)| {
                Ok(NodeInfo {
                    id,
                    scopes: u32::try_from(scopes).map_err(|_| Fault::Unavailable)?,
                    online: table.links.contains_key(&id),
                })
            })
            .collect()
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
        let mut table = self.table();
        let online = match table.links.get_mut(&node) {
            Some(link) => {
                if link.granted != scopes
                    && let Some(kick) = link.kick.take()
                {
                    let _ = kick.send(Kick::Rescope);
                }
                true
            }
            None => false,
        };
        Ok(NodeInfo {
            id: node,
            scopes,
            online,
        })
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
    /// linked node with the needed scope runs it.
    ///
    /// Faults: `Invalid` for a malformed action, a channel command, or an
    /// oversized request, `Unauthorized` for an inactive device,
    /// `Forbidden` when the named node's grant or link lacks the scope,
    /// `Conflict` when several nodes qualify, `Limited` at [`MAX_TASKS`],
    /// and `Unavailable` when no node qualifies or the node is offline,
    /// disconnects, times out after [`TASK_TIMEOUT`], or answers malformed
    /// or with a JSON-RPC error.
    pub async fn execute(&self, pool: &PgPool, device: i64, text: &str) -> Result<String, Fault> {
        let request = risk::parse(text)?.ok_or(Fault::Invalid)?;
        let (scope, tool, arguments) = match request.op {
            Op::Run { command } => (SHELL, "shell", json!({ "command": command })),
            Op::Read { path } => (FILES, "read_file", json!({ "path": path })),
            Op::Write { path, contents } => (
                FILES,
                "write_file",
                json!({ "path": path, "content": contents }),
            ),
            Op::Computer { action } => {
                let action: Value = serde_json::from_str(action).map_err(|_| Fault::Invalid)?;
                if !action.is_object() {
                    return Err(Fault::Invalid);
                }
                (SCREEN, "computer", json!({ "action": action }))
            }
            // Channel commands go to the linked room, never to a node.
            Op::Say { .. } | Op::React { .. } => return Err(Fault::Invalid),
        };
        Auth::new(pool.clone()).check(device, Kind::Device).await?;
        let node = match request.node {
            Some(node) => {
                self.allowed(pool, node, scope).await?;
                node
            }
            None => self.choose(pool, scope).await?,
        };
        let id = self.next_id();
        let call = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": tool, "arguments": arguments },
        })
        .to_string();
        if call.len() > MAX_TEXT {
            return Err(Fault::Invalid);
        }
        let (reply, replied) = oneshot::channel();
        let frames = {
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
            table.tasks.insert(id, Task { node, conn, reply });
            frames
        };
        let _pending = Pending { hub: self, id };
        let frame = Frame {
            kind: "task".to_owned(),
            id,
            text: call,
            ..Frame::default()
        };
        match time::timeout(SEND_TIMEOUT, frames.send(frame)).await {
            Ok(Ok(())) => {}
            _ => return Err(Fault::Unavailable),
        }
        match time::timeout(TASK_TIMEOUT, replied).await {
            Ok(Ok(text)) => outcome(id, &text),
            _ => Err(Fault::Unavailable),
        }
    }

    /// The only linked node whose link has `scope`, checked against its
    /// current grant.
    async fn choose(&self, pool: &PgPool, scope: u32) -> Result<i64, Fault> {
        let node = {
            let table = self.table();
            let mut eligible = table
                .links
                .iter()
                .filter(|(_, link)| link.scopes & scope == scope)
                .map(|(node, _)| *node);
            match (eligible.next(), eligible.next()) {
                (Some(node), None) => node,
                (None, _) => return Err(Fault::Unavailable),
                (Some(_), Some(_)) => return Err(Fault::Conflict),
            }
        };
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
                    let _ = task.reply.send(frame.text);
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
struct Reply {
    jsonrpc: String,
    id: u64,
    result: Option<ToolResult>,
    error: Option<RpcError>,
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
    if text.len() > MAX_TEXT {
        return Err(Fault::Unavailable);
    }
    let reply: Reply = serde_json::from_str(text).map_err(|_| Fault::Unavailable)?;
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
    let content = result
        .content
        .into_iter()
        .next()
        .filter(|content| content.kind == "text")
        .ok_or(Fault::Unavailable)?;
    let mut text = content.text;
    text.truncate(text.floor_char_boundary(MAX_RESULT_TEXT));
    Ok(if result.is_error {
        format!("error: {text}")
    } else {
        text
    })
}

/// Upgrades `GET /node` to a node link. Requests carrying an `Origin`
/// come from a browser and are refused.
pub async fn upgrade(
    State(state): State<AppState>,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    if headers.contains_key(header::ORIGIN) {
        return http::fault(Fault::Forbidden);
    }
    let Ok(upgrade) = upgrade else {
        return http::fault(Fault::Invalid);
    };
    upgrade
        .max_message_size(MAX_FRAME)
        .max_frame_size(MAX_FRAME)
        .max_write_buffer_size(4 * MAX_FRAME)
        .on_upgrade(move |socket| async move {
            let mut link = Connection {
                socket,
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
        })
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
        let principal = Auth::new(pool.clone()).verify(&auth.text).await?;
        if principal.kind != Kind::Node {
            return Err(Fault::Forbidden.into());
        }
        let node = principal.id;
        let grant = granted(pool, node).await.map_err(|fault| match fault {
            // Revoked between the two reads.
            Fault::Invalid => Fault::Unauthorized,
            other => other,
        })?;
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
                Some(frame) = outgoing.recv() => self.send(frame).await?,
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
}
