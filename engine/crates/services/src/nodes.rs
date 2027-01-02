//! Paired nodes: approval scopes, the `/node` link, task relay, screen
//! streams, and the bots' browsers.
//!
//! A node pairs like a device (see [`crate::auth`]) and starts pending: it
//! may use nothing until a device approves it in the app
//! (`POST /api/nodes/{id}/scopes`) or the operator runs `grant`. A node
//! linked to a device (see [`crate::auth`]) is no exception. Scopes
//! are the bits [`SHELL`], [`FILES`], [`SCREEN`], [`BROWSER`], and
//! [`MCP`]; 0 withdraws them. A grant also says which bots may use the
//! node: every bot, including bots created later (`bot_ids` `null`, the
//! default), or the listed ones (none when empty). That limits what runs
//! for a bot, never what a device does itself, such as viewing the screen.
//!
//! - `GET /node` is the node link; its upgrade response carries
//!   [`HOSTNAME_HEADER`] and [`MCP_HEADER`]. The first binary frame must be
//!   `auth` with an active node key and the scopes the node offers, within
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
//!   "hostname":"…"|null,"bot_ids":[n]|null}]` with the granted scopes and
//!   those the node's link may use now (0 while offline). `bot_ids` are the
//!   node's bots in ascending order. `name` is the user's
//!   name for the node and `hostname` what the node last reported; the app
//!   shows the first of them that is set, else the ID. Neither is unique or
//!   selects a node anywhere. The answer carries [`BROWSER_HEADER`] only
//!   while the engine's default browser is available.
//! - `POST /api/nodes/{id}/scopes` `{"scopes":n,"bot_ids"?:[n]|null}`
//!   (scopes 0..=31) stores the grant and answers the node in the same form.
//!   Without `bot_ids` the node keeps its bots, also when 0 withdraws the
//!   scopes; a list is checked as for an MCP server ([`crate::mcp`]), and a
//!   refused one stores nothing. With `expected:{"scopes":n,"bot_ids":[n]|null}`
//!   both bot fields are required. The grant must still match that review
//!   (403 otherwise); a pending node, even one with a retained list, counts
//!   as scopes 0 and no bots. A change of the bots alone leaves the link open.
//! - `POST /api/nodes/{id}/name` `{"name":"…"|null}` names the node, or with
//!   `null` goes back to its host name, and answers the node in the same
//!   form. A name is trimmed and must be 1 to [`MAX_NAME_CHARS`] characters
//!   without control characters. The link stays open.
//!
//! Apps from before [`MCP`] refuse a node list with a bit they do not know,
//! so these three routes show it only to a request whose [`SCOPES_HEADER`]
//! has that bit; each node then also ends with `"supported":31`, the scopes
//! this engine knows. For any other request the bit is left out of `scopes`
//! and `effective`, and a new grant that is not 0 keeps a stored one, which
//! such an app could not show.
//!
//! `POST /api/nodes/{id}/bot-import` lists or reads recognized files
//! for preview by a device with access to the node's [`FILES`] scope.
//! History requires explicit opt-in.
//!
//! [`Hub::execute`] turns a chat action into an MCP `tools/call` request
//! for one node and waits for its reply; [`Hub::open`] tunnels one screen
//! stream to a node. Both check the database first, so revocation and
//! withdrawn scopes apply to the next call even before the link closes. A
//! chat action runs for the bot of its chat and only on a node open to it.
//! [`Hub::execute_for_agent`] does the same for the agent and also routes
//! the screen observations of [`observe`] to the node's `computer_observe`
//! tool; [`Hub::execute`] refuses them before dispatch, so only the agent
//! can ask for one. For Computer Use, input and observation alike, it also
//! names the node that runs it as soon as the `task` frame is on that
//! node's socket, never for a call refused or lost before.
//! An observation's result is released only after the device, the node's
//! [`SCREEN`] grant for the bot, and the very link that answered are
//! confirmed again;
//! a successful screenshot, window state, or zoom must carry one PNG or
//! JPEG image in the `result` frame's `data`, and every
//! other reply, including a tool error, `list_windows`, and a window state
//! asked for without its screenshot, must carry none.
//! [`browser`] runs the agent's and the viewers' actions in the bots'
//! browsers, one side at a time, on a named node or in the engine's own
//! browser service. That default browser is not a node: it is never listed,
//! paired, or granted anything.
//! [`mcp`] has a node call the MCP servers registered for it. Only the
//! final answer of such a call may be an `mcp_result` frame; one for any
//! other task ends the link.
//! [`commands`] starts, reads, and stops commands that a node runs in the
//! background; stopping one is the only call that needs no grant.
//! [`Hub::approved`] and [`Hub::tools`] tell the agent which approved
//! nodes its bot can reach and which known [`TOOLS`] they offer, the latter by
//! an MCP `tools/list` task with the same checks and bounds as a
//! `tools/call`; nothing else of the node's answer is kept.
//! Every queue and wait is bounded. The hub lives in one engine process: a
//! node linked to another instance is offline here. Nothing here logs keys,
//! frame contents, commands, results, or images.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::db::PgPool;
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
use sqlx::PgExecutor;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{self, Instant, MissedTickBehavior};
use zeroize::{Zeroize, Zeroizing};

use crate::Fault;
use crate::api;
use crate::auth::{Auth, Kind};
use crate::http;
use crate::ingress::ClientAddr;
use crate::node_wire::{
    self, ALL, BROWSER, FILES, Frame, HOSTNAME_HEADER, MAX_DATA, MAX_FRAME, MAX_IMAGE,
    MAX_MCP_RESULT, MAX_TEXT, MCP, MCP_HEADER, SCREEN, SHELL,
};
pub use crate::node_wire::{Image, ToolOutput};
use crate::risk::{self, Op};
use crate::services::{Route, Services};
use crate::settings;
use crate::vault::Inventory;

mod import;
pub use import::bot_import;

mod acp;
pub mod browser;
pub mod commands;
pub mod mcp;
pub mod observe;
mod providers;
mod releases;
pub mod update;

use observe::{Action, Observation};

enum FileSource<'a> {
    Path(&'a str),
    BotImport {
        folder: &'a str,
        path: &'a str,
        history: bool,
        snapshot: Option<&'a str>,
    },
}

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
/// Time a link has to start writing a Vault value to its node. The caller
/// holds locks that a Vault lock waits for, whose request must not time out
/// ([`http::REQUEST_TIMEOUT`]) because a link hangs.
const SECRET_TIMEOUT: Duration = Duration::from_secs(3);
/// Time a node has to answer a task.
pub const TASK_TIMEOUT: Duration = Duration::from_secs(30);
/// Time a node has to answer `open` with `opened`.
pub const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// Tasks in flight per node; more are `Limited`. Those of [`mcp`], which
/// may take minutes, count apart, up to [`MAX_MCP_TASKS`].
pub const MAX_TASKS: usize = 4;
/// Tasks of [`mcp`] in flight per node; more are `Limited`. The node itself
/// allows fewer sessions, so its aliases can be read while all are in use.
const MAX_MCP_TASKS: usize = 8;
/// Longest name a user can give a node, in characters.
pub const MAX_NAME_CHARS: usize = 64;
/// Longest result text kept from a node reply, in bytes.
pub const MAX_RESULT_TEXT: usize = 12 * 1024;
/// Header of `GET /api/nodes`, with the value `1`, that says the engine's
/// default browser is available; left out otherwise.
pub const BROWSER_HEADER: &str = "x-croffle-browser";
/// Header of a device's request with the scope bits it knows, in decimal.
pub const SCOPES_HEADER: &str = "x-croffle-scopes";

/// The MCP tools a node may offer, with the scopes each needs, in the
/// order [`Hub::tools`] answers them. Other tool names are ignored.
pub const TOOLS: [(&str, u32); 9] = [
    ("shell", SHELL),
    ("shell_start", SHELL),
    ("shell_poll", SHELL),
    ("shell_stop", SHELL),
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

/// Stores `scopes` (0 withdraws, at most [`ALL`]) as the grant of `node`,
/// which keeps its bots. `Invalid` when `node` is not an active node.
pub async fn grant(pool: &PgPool, node: i64, scopes: u32) -> Result<(), Fault> {
    let grant = SetScopes {
        scopes,
        bot_ids: None,
        expected: None,
    };
    store(pool, node, 0, None, grant).await
}

/// Stores the requested grant together with those of the bits `kept` that
/// the node already has. An omitted bot list preserves the stored one.
async fn store(
    pool: &PgPool,
    node: i64,
    kept: u32,
    by: Option<i64>,
    grant: SetScopes,
) -> Result<(), Fault> {
    let SetScopes {
        scopes,
        bot_ids,
        expected,
    } = grant;
    if scopes & !ALL != 0 {
        return Err(Fault::Invalid);
    }
    let scopes = i32::try_from(scopes).map_err(|_| Fault::Invalid)?;
    let kept = i32::try_from(kept).map_err(|_| Fault::Invalid)?;
    let mut tx = pool.begin().await?;
    let replaced = bot_ids.is_some();
    let bot_ids = match bot_ids {
        Some(bot_ids) => crate::mcp::bots(&mut tx, bot_ids).await?,
        None => None,
    };
    let (expected_scopes, expected_bots) = match expected {
        Some(expected) => {
            if !replaced || expected.scopes & !ALL != 0 {
                return Err(Fault::Invalid);
            }
            let ids = crate::mcp::bots(&mut tx, expected.bot_ids).await?;
            if expected.scopes == 0 && ids.as_deref() != Some(&[]) {
                return Err(Fault::Forbidden);
            }
            let scopes = i32::try_from(expected.scopes).map_err(|_| Fault::Invalid)?;
            (Some(scopes), ids)
        }
        None => (None, None),
    };
    // Only a pending review (or no review) may create a grant. Lock the
    // node first, then keep an expected grant from disappearing. ON CONFLICT
    // checks the locked grant itself, including a concurrent insert or update.
    let stored = sqlx::query(
        "INSERT INTO croffle.node_grants (node_id, scopes, granted_by, bot_ids) \
         SELECT d.id, $2, $3, $5 FROM \
             (SELECT id FROM croffle.devices WHERE id = $1 AND kind = 'node' FOR KEY SHARE) d \
         WHERE coalesce($7::integer, 0) = 0 OR EXISTS \
             (SELECT 1 FROM croffle.node_grants WHERE node_id = d.id FOR KEY SHARE) \
         ON CONFLICT (workspace_id, node_id) DO UPDATE \
         SET scopes = EXCLUDED.scopes | (node_grants.scopes & $4), \
             bot_ids = CASE WHEN $6 THEN EXCLUDED.bot_ids ELSE node_grants.bot_ids END, \
             granted_by = EXCLUDED.granted_by, granted_at = now() \
         WHERE $7 IS NULL OR (node_grants.scopes = $7 AND \
               ($7 = 0 OR node_grants.bot_ids IS NOT DISTINCT FROM $8))",
    )
    .bind(node)
    .bind(scopes)
    .bind(by)
    .bind(kept)
    .bind(bot_ids)
    .bind(replaced)
    .bind(expected_scopes)
    .bind(expected_bots)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if stored == 0 {
        return Err(if expected_scopes.is_some() {
            Fault::Forbidden
        } else {
            Fault::Invalid
        });
    }
    tx.commit().await?;
    crate::changes::publish(pool, croffle_proto::v1::RpcMethod::NodeSetScopes);
    Ok(())
}

/// Granted scopes of an active node, or with `bot` those it may use there:
/// 0 when the node is not open to it. `Invalid` for anything but an active
/// node.
async fn granted<'e>(db: impl PgExecutor<'e>, node: i64, bot: Option<i64>) -> Result<u32, Fault> {
    let scopes: i32 = sqlx::query_scalar(
        "SELECT CASE WHEN $2::bigint IS NULL OR g.bot_ids IS NULL OR $2 = ANY(g.bot_ids) \
                THEN coalesce(g.scopes, 0) ELSE 0 END \
         FROM croffle.devices d \
         LEFT JOIN croffle.node_grants g ON g.node_id = d.id \
         WHERE d.id = $1 AND d.kind = 'node'",
    )
    .bind(node)
    .bind(bot)
    .fetch_optional(db)
    .await?
    .ok_or(Fault::Invalid)?;
    u32::try_from(scopes).map_err(|_| Fault::Unavailable)
}

/// `Ok` when `node` is an active node whose grant includes every bit of
/// `scope`, for `bot` if there is one; faults as for [`Hub::allowed`] and
/// [`Hub::allowed_for`].
async fn permitted<'e>(
    db: impl PgExecutor<'e>,
    node: i64,
    scope: u32,
    bot: Option<i64>,
) -> Result<(), Fault> {
    if scope == 0 || scope & !ALL != 0 {
        return Err(Fault::Invalid);
    }
    if granted(db, node, bot).await? & scope == scope {
        Ok(())
    } else {
        Err(Fault::Forbidden)
    }
}

/// ID, granted scopes (0 while pending), name, host name, and bots of a
/// node.
type NodeRow = (i64, i32, Option<String>, Option<String>, Option<Vec<i64>>);

/// Every active node, oldest first, or only `node`; empty when that is not
/// an active node.
async fn rows(pool: &PgPool, node: Option<i64>) -> Result<Vec<NodeRow>, Fault> {
    Ok(sqlx::query_as(
        "SELECT d.id, coalesce(g.scopes, 0), d.name, d.hostname, g.bot_ids \
         FROM croffle.devices d \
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
    /// Bots that may use the node, in ascending order; `None` for every
    /// bot.
    pub bot_ids: Option<Vec<i64>>,
}

impl NodeInfo {
    fn of(table: &Table, (id, scopes, name, hostname, bot_ids): NodeRow) -> Result<Self, Fault> {
        let scopes = u32::try_from(scopes).map_err(|_| Fault::Unavailable)?;
        let reach = Reach::of(table, id, scopes);
        Ok(Self {
            id,
            scopes,
            effective: reach.effective,
            online: reach.online,
            name,
            hostname,
            bot_ids,
        })
    }
}

/// A node as a device's request may see it.
#[derive(Serialize)]
struct Shown {
    #[serde(flatten)]
    node: NodeInfo,
    /// Every scope this engine knows, only for a request that knows [`MCP`].
    #[serde(skip_serializing_if = "Option::is_none")]
    supported: Option<u32>,
}

impl Shown {
    fn new(mut node: NodeInfo, knows_mcp: bool) -> Self {
        if !knows_mcp {
            node.scopes &= !MCP;
            node.effective &= !MCP;
        }
        Self {
            node,
            supported: knows_mcp.then_some(ALL),
        }
    }
}

/// Whether the app that sent `headers` knows the scope [`MCP`].
fn knows_mcp(headers: &HeaderMap) -> bool {
    headers
        .get(SCOPES_HEADER)
        .and_then(|value| value.to_str().ok()?.parse::<u32>().ok())
        .is_some_and(|scopes| scopes & MCP != 0)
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
    /// `None` when left out, which keeps the node's bots.
    #[serde(default, deserialize_with = "settings::present")]
    bot_ids: Option<Option<Vec<i64>>>,
    #[serde(default, deserialize_with = "api::optional_object")]
    expected: Option<ExpectedGrant>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpectedGrant {
    scopes: u32,
    #[serde(deserialize_with = "Option::deserialize")]
    bot_ids: Option<Vec<i64>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetName {
    /// `null` clears the name; leaving the field out is refused.
    #[serde(deserialize_with = "Option::deserialize")]
    name: Option<String>,
}

/// What [`list`] answers, and whether there is a default browser, to who
/// knows [`MCP`] or not.
pub async fn listed(state: &Services, knows_mcp: bool) -> Result<(impl Serialize, bool), Fault> {
    let (nodes, browser) = tokio::join!(
        state.nodes.nodes(&state.pool),
        state.nodes.default_browser()
    );
    let nodes: Vec<Shown> = nodes?
        .into_iter()
        .map(|node| Shown::new(node, knows_mcp))
        .collect();
    Ok((nodes, browser))
}

/// `GET /api/nodes`.
pub async fn list(State(state): State<Services>, headers: HeaderMap) -> Response {
    if let Err(fault) = api::device(&state, &headers).await {
        return http::fault(fault);
    }
    let (nodes, browser) = match listed(&state, knows_mcp(&headers)).await {
        Ok(listed) => listed,
        Err(fault) => return http::fault(fault),
    };
    let mut response = api::respond(StatusCode::OK, &nodes);
    if browser {
        response
            .headers_mut()
            .insert(BROWSER_HEADER, HeaderValue::from_static("1"));
    }
    response
}

/// `POST /api/nodes/{id}/scopes`.
pub async fn set_scopes(
    State(state): State<Services>,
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
    let knows_mcp = knows_mcp(request.headers());
    let body: SetScopes = match api::read_json_within(request, http::MAX_NODE_GRANT_BYTES).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let kept = if knows_mcp || body.scopes == 0 {
        0
    } else {
        MCP
    };
    match state
        .nodes
        .set_grant(&state.pool, device, node, kept, body)
        .await
    {
        Ok(info) => api::respond(StatusCode::OK, &Shown::new(info, knows_mcp)),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/nodes/{id}/name`.
pub async fn set_name(
    State(state): State<Services>,
    node: Result<Path<i64>, PathRejection>,
    request: Request,
) -> Response {
    if let Err(fault) = api::device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let Ok(Path(node)) = node else {
        return http::fault(Fault::Invalid);
    };
    let knows_mcp = knows_mcp(request.headers());
    let body: SetName = match api::read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match state
        .nodes
        .set_name(&state.pool, node, body.name.as_deref())
        .await
    {
        Ok(info) => api::respond(StatusCode::OK, &Shown::new(info, knows_mcp)),
        Err(fault) => http::fault(fault),
    }
}

/// Connected nodes and their in-flight tasks and screen streams. Cheap to
/// clone; every clone shares the same state.
#[derive(Clone, Default)]
pub struct Hub {
    shared: Arc<Shared>,
    drain: croffle_engine_core::drain::Drain,
}

#[derive(Default)]
struct Shared {
    /// Additional workspaces may use readers only with their own pool.
    member_pool: Option<PgPool>,
    /// Last issued link, task, or stream ID.
    next: AtomicU64,
    table: Mutex<Table>,
    /// The default browser.
    service: browser::Service,
    /// Names of live logins found lately.
    login_names: Inventory,
}

#[derive(Default)]
struct Table {
    links: HashMap<i64, Link>,
    tasks: HashMap<u64, Task>,
    provider_outcomes: providers::Outcomes,
    updates: HashMap<i64, update::Tracked>,
    streams: HashMap<u64, Channel>,
    /// The browser session of each target and bot used so far.
    browsers: HashMap<(browser::Target, i64), Arc<browser::Session>>,
    /// Turns of the viewers that look at a browser, by target.
    looks: HashMap<browser::Target, browser::Looks>,
}

impl Table {
    /// Check and enqueue under the same lock as the update request.
    fn admit_work(&mut self, node: i64, conn: u64) -> Result<(), Fault> {
        if self
            .updates
            .get_mut(&node)
            .is_some_and(|update| update.updating(conn))
        {
            return Err(Fault::Conflict);
        }
        Ok(())
    }
}

/// The current link of one node.
struct Link {
    conn: u64,
    /// Scopes granted when the link authenticated.
    granted: u32,
    /// Effective scopes of the link: granted ∩ offered.
    scopes: u32,
    /// This link answered a bot import listing, so it supports the
    /// import file checks (including SQLite journals).
    import_capable: bool,
    providers: Option<providers::Catalog>,
    frames: mpsc::Sender<Frame>,
    kick: Option<oneshot::Sender<Kick>>,
}

/// A task waiting for its `result`: the frame's text and data.
struct Task {
    node: i64,
    conn: u64,
    /// Scopes the task needs.
    scope: u32,
    expected: Expected,
    /// Told once the link wrote the `task` frame to the node's socket.
    written: Option<oneshot::Sender<()>>,
    reply: oneshot::Sender<(String, Vec<u8>)>,
}

/// A private value must never satisfy a tool, file or MCP waiter (or vice versa).
#[derive(Clone, Copy)]
enum Expected {
    Tool,
    /// A viewer's look at a browser, which mostly waits. It takes no place
    /// from the other tasks: [`browser::MAX_WATCHES`] bounds it.
    Watch,
    Mcp,
    File,
    Vault(providers::Dispatch),
}

/// A task queued to the link `conn` of `node`; dropping it forgets the
/// task.
struct Sent<'a> {
    pending: Pending<'a>,
    node: i64,
    conn: u64,
    /// Longest text of its answer, in bytes.
    max_text: usize,
    reply: oneshot::Receiver<(String, Vec<u8>)>,
}

impl Sent<'_> {
    /// Waits up to `limit` for the node's raw `result`; `Unavailable`
    /// without one whose text is within the task's bound.
    async fn answer(self, limit: Duration) -> Result<Answer, Fault> {
        let Self {
            pending,
            node,
            conn,
            max_text,
            reply,
        } = self;
        match time::timeout(limit, reply).await {
            Ok(Ok((text, data))) if text.len() <= max_text => Ok(Answer {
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

/// Why a node file was not read. Only bot previews and pictures from a node
/// ([`Hub::bot_file`]) tell these apart.
#[derive(Debug, PartialEq, Eq)]
pub enum FileError {
    Fault(Fault),
    TooLarge,
    /// Nothing is there, or something that is no file.
    Missing,
    /// No path a node takes: absolute, with `..`, or otherwise malformed.
    BadPath,
    /// The node keeps the file from bots or cannot open it itself.
    Closed,
    /// The node is not linked, or offers no files.
    Offline,
    InvalidDatabase,
    Expired,
}

impl From<Fault> for FileError {
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

impl FileError {
    pub fn fault(self) -> Fault {
        match self {
            Self::Fault(fault) => fault,
            Self::TooLarge
            | Self::Missing
            | Self::BadPath
            | Self::Closed
            | Self::Offline
            | Self::InvalidDatabase
            | Self::Expired => Fault::Unavailable,
        }
    }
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

    /// The text and data of a file result; the JSON-RPC tool must have
    /// succeeded, though empty file data is valid.
    fn file(self) -> Result<(u64, Vec<u8>, u64), FileError> {
        let (text, failed) = tool_text(self.id, &self.text)?;
        if failed {
            return Err(match text.as_str() {
                "state.db has an active journal" => Fault::Conflict.into(),
                "invalid Hermes database" => FileError::InvalidDatabase,
                "Hermes preview expired" => FileError::Expired,
                "state.db is larger than 8 GiB"
                | "state.db is larger than 64 MiB"
                | "file is larger than 10 MiB"
                | "bot import manifest exceeds 512 KiB"
                | "bot import exceeds 16384 directory entries"
                | "bot import exceeds 4096 files" => FileError::TooLarge,
                "not found" | "not a directory" | "not a regular file" => FileError::Missing,
                "invalid path"
                | "absolute paths are not allowed"
                | "parent directory references are not allowed" => FileError::BadPath,
                "permission denied"
                | "symlinks are not allowed"
                | "files with several hard links are not allowed"
                | "files scope is not granted on this node" => FileError::Closed,
                text if text.starts_with("hidden files, settings, keys, and programs") => {
                    FileError::Closed
                }
                _ => Fault::Unavailable.into(),
            });
        }
        let size = text.parse().map_err(|_| Fault::Unavailable)?;
        Ok((self.id, self.data, size))
    }
}

/// Where a node action goes.
enum Call {
    /// A call of `tool` with `arguments`, needing `scope`.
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
    /// Share the installation's admission gate with coding workers.
    #[must_use]
    pub fn with_drain(mut self, drain: croffle_engine_core::drain::Drain) -> Self {
        self.drain = drain;
        self
    }

    pub fn drain(&self) -> &croffle_engine_core::drain::Drain {
        &self.drain
    }

    fn table(&self) -> MutexGuard<'_, Table> {
        self.shared
            .table
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn login_names(&self) -> &Inventory {
        &self.shared.login_names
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
        crate::changes::publish(pool, croffle_proto::v1::RpcMethod::NodeSetName);
        NodeInfo::of(&self.table(), row)
    }

    /// Approved nodes (active, with a non-zero grant) open to `bot` by ID,
    /// skipping `offset` of them and answering at most `limit`. Pending and
    /// revoked nodes are left out.
    pub async fn approved(
        &self,
        pool: &PgPool,
        bot: i64,
        offset: i64,
        limit: i64,
    ) -> Result<Vec<Reach>, Fault> {
        let rows: Vec<(i64, i32)> = sqlx::query_as(
            "SELECT d.id, g.scopes FROM croffle.devices d \
             JOIN croffle.node_grants g ON g.node_id = d.id \
             WHERE d.kind = 'node' AND g.scopes <> 0 \
               AND (g.bot_ids IS NULL OR $1 = ANY(g.bot_ids)) \
             ORDER BY d.id OFFSET $2 LIMIT $3",
        )
        .bind(bot)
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

    /// One approved node open to `bot`; `Invalid` for an unknown, revoked,
    /// pending, or non-node ID and for a node not open to it.
    async fn reach(&self, pool: &PgPool, node: i64, bot: i64) -> Result<Reach, Fault> {
        match granted(pool, node, Some(bot)).await? {
            0 => Err(Fault::Invalid),
            scopes => Ok(Reach::of(&self.table(), node, scopes)),
        }
    }

    /// The approved `node` and the [`TOOLS`] its link lists in an MCP
    /// `tools/list` within the effective scopes, in [`TOOLS`] order; no
    /// task is sent while the node is offline or has no effective scope.
    /// Tool schemas, descriptions, and unknown names are dropped.
    ///
    /// Faults: `Invalid` for an unknown, revoked, pending, or non-node ID
    /// or a node not open to `bot`, `Limited` at [`MAX_TASKS`], and
    /// `Unavailable` when the node disconnects, times out after
    /// [`TASK_TIMEOUT`], or answers malformed or with a JSON-RPC error.
    pub async fn tools(
        &self,
        pool: &PgPool,
        node: i64,
        bot: i64,
    ) -> Result<(Reach, Vec<&'static str>), Fault> {
        let reach = self.reach(pool, node, bot).await?;
        if reach.effective == 0 {
            return Ok((reach, Vec::new()));
        }
        let (id, text) = self.task(node, 0, "tools/list", None).await?.plain()?;
        Ok((reach, offered(id, &text, reach.effective)?))
    }

    /// Grant from an approving `device` (already authenticated): stores
    /// `scopes` and those of the bits `kept` that the node already has,
    /// together with `bot_ids` (`None` keeps the node's bots), and, when the
    /// scopes differ from what the node's link holds, closes the link so the
    /// node re-authenticates. `Invalid`, storing nothing, for bots that
    /// [`crate::mcp::bots`] refuses.
    pub async fn set_scopes(
        &self,
        pool: &PgPool,
        device: i64,
        node: i64,
        scopes: u32,
        kept: u32,
        bot_ids: Option<Option<Vec<i64>>>,
    ) -> Result<NodeInfo, Fault> {
        let grant = SetScopes {
            scopes,
            bot_ids,
            expected: None,
        };
        self.set_grant(pool, device, node, kept, grant).await
    }

    async fn set_grant(
        &self,
        pool: &PgPool,
        device: i64,
        node: i64,
        kept: u32,
        grant: SetScopes,
    ) -> Result<NodeInfo, Fault> {
        store(pool, node, kept, Some(device), grant).await?;
        // Read before the link closes, which would show the node offline.
        let row = rows(pool, Some(node)).await?.pop().ok_or(Fault::Invalid)?;
        let mut table = self.table();
        let info = NodeInfo::of(&table, row)?;
        if let Some(link) = table.links.get_mut(&node)
            && link.granted != info.scopes
            && let Some(kick) = link.kick.take()
        {
            let _ = kick.send(Kick::Rescope);
        }
        Ok(info)
    }

    /// `Ok` when `node` is an active node whose grant includes every bit of
    /// `scope` (non-zero): `Invalid` for an unknown, revoked, or non-node
    /// ID, `Forbidden` when the grant lacks the scope. Reads the database
    /// only; the node may be offline. For what a device does itself;
    /// anything that runs for a bot needs [`Hub::allowed_for`].
    pub async fn allowed(&self, pool: &PgPool, node: i64, scope: u32) -> Result<(), Fault> {
        permitted(pool, node, scope, None).await
    }

    /// [`Hub::allowed`] for what runs for `bot`: `Forbidden` also when the
    /// node is not open to it.
    pub async fn allowed_for<'e>(
        &self,
        db: impl PgExecutor<'e>,
        node: i64,
        scope: u32,
        bot: i64,
    ) -> Result<(), Fault> {
        permitted(db, node, scope, Some(bot)).await
    }

    /// The bytes of the file at `path` on `node`, for `bot` and `device`, in
    /// bounded chunks; `TooLarge` past `limit` bytes, which are never read. The
    /// path is one that `/read` takes. The device must stay active, and the node
    /// open to the bot with [`FILES`] and connected, for the full read.
    pub async fn bot_file(
        &self,
        pool: &PgPool,
        (device, bot): (i64, i64),
        node: i64,
        path: &str,
        limit: usize,
    ) -> Result<Vec<u8>, FileError> {
        let auth = Auth::new(pool.clone());
        auth.check(device, Kind::Device).await?;
        self.allowed_for(pool, node, FILES, bot).await?;
        let conn = self.file_conn(node).map_err(|_| FileError::Offline)?;
        let source = FileSource::Path(path);
        let read = self.file_chunks(node, conn, source, limit).await;
        self.current(node, conn, FILES)
            .map_err(|_| FileError::Offline)?;
        let bytes = read?;
        auth.check(device, Kind::Device).await?;
        self.allowed_for(pool, node, FILES, bot).await?;
        // The link may have gone while the grant was read.
        self.current(node, conn, FILES)
            .map_err(|_| FileError::Offline)?;
        Ok(bytes)
    }

    async fn file_link(&self, pool: &PgPool, node: i64) -> Result<u64, Fault> {
        self.allowed(pool, node, FILES).await?;
        self.file_conn(node)
    }

    /// The link of `node` that may take file tasks now.
    fn file_conn(&self, node: i64) -> Result<u64, Fault> {
        self.table()
            .links
            .get(&node)
            .filter(|link| link.scopes & FILES != 0)
            .map(|link| link.conn)
            .ok_or(Fault::Unavailable)
    }

    /// Reassembles a node file from bounded binary `file_result` frames.
    async fn file_chunks(
        &self,
        node: i64,
        conn: u64,
        source: FileSource<'_>,
        limit: usize,
    ) -> Result<Vec<u8>, FileError> {
        let mut bytes = Vec::new();
        let mut file_size = None;
        loop {
            let length = node_wire::MAX_FILE_DATA.min(limit - bytes.len());
            let offset = bytes.len();
            let params = match source {
                FileSource::Path(path) => json!({
                    "name": "read_file_chunk",
                    "arguments": {"path": path, "offset": offset, "length": length},
                }),
                FileSource::BotImport {
                    folder,
                    path,
                    history,
                    snapshot,
                } => {
                    let mut params = json!({
                        "name": "read_bot_import_chunk",
                        "arguments": {
                            "folder": folder, "path": path, "history": history,
                            "offset": offset, "length": length,
                        },
                    });
                    if let Some(token) = snapshot {
                        params["arguments"]["snapshot"] = json!(token);
                    }
                    params
                }
            };
            let (sent, _) = self
                .send_on(node, Some(conn), FILES, "tools/call", Some(params))
                .await?;
            let (_, chunk, size) = sent.answer(TASK_TIMEOUT).await?.file()?;
            if size > limit as u64 {
                return Err(match source {
                    FileSource::Path(_) => FileError::TooLarge,
                    FileSource::BotImport { .. } => Fault::Invalid.into(),
                });
            }
            if file_size.is_some_and(|previous| previous != size) {
                return Err(Fault::Invalid.into());
            }
            file_size = Some(size);
            let remaining = usize::try_from(size)
                .map_err(|_| Fault::Invalid)?
                .checked_sub(bytes.len())
                .ok_or(Fault::Invalid)?;
            if chunk.len() > length || chunk.len() > remaining {
                return Err(Fault::Invalid.into());
            }
            if chunk.len() != remaining.min(length) {
                return Err(Fault::Unavailable.into());
            }
            if bytes.is_empty() && chunk.len() == remaining {
                return Ok(chunk);
            }
            bytes.extend_from_slice(&chunk);
            if bytes.len() == size as usize {
                return Ok(bytes);
            }
        }
    }

    /// Runs the chat action `text` (`/run`, `/read`, `/write`, or
    /// `/computer`, optionally `@<node-id>`) of a chat with `bot` for the
    /// active `device` on one node as an MCP `tools/call`, and answers the
    /// tool's text, prefixed with `error: ` when the tool failed. Without
    /// `@<node-id>` the only linked node with the needed scope that is open
    /// to `bot` runs it. Screen observations are for the agent only
    /// ([`Hub::execute_for_agent`]) and refused here.
    ///
    /// Faults: `Invalid` for a malformed action, an observation, a channel
    /// command, or an oversized request, `Unauthorized` for an inactive
    /// device, `Forbidden` when the named node's grant or link lacks the
    /// scope or it is not open to `bot`, `Conflict` when several nodes
    /// qualify, `Limited` at [`MAX_TASKS`], and `Unavailable` when no node
    /// qualifies or the node is offline, disconnects, times out after
    /// [`TASK_TIMEOUT`], or answers malformed, with a JSON-RPC error, or
    /// with data.
    pub async fn execute(
        &self,
        pool: &PgPool,
        device: i64,
        bot: i64,
        text: &str,
    ) -> Result<String, Fault> {
        let request = risk::parse(text)?.ok_or(Fault::Invalid)?;
        let Call::Tool {
            scope,
            tool,
            arguments,
        } = Call::of(request.op)?
        else {
            return Err(Fault::Invalid);
        };
        let params = json!({ "name": tool, "arguments": arguments });
        let (sent, _) = self
            .call(pool, device, bot, request.node, scope, params)
            .await?;
        let (id, text) = sent.answer(TASK_TIMEOUT).await?.plain()?;
        outcome(id, &text)
    }

    /// [`Hub::execute`] for the agent: also runs the screen observations of
    /// [`observe`] on the node's `computer_observe` tool, needing
    /// [`SCREEN`]. An observation's output is released only once the
    /// device is still active, the node's grant still holds [`SCREEN`] and
    /// is open to `bot`, and the link that answered is still the node's
    /// link with [`SCREEN`]. A successful screenshot, window state, or zoom
    /// carries its image; a tool error, `list_windows`, or a window state
    /// asked for without its screenshot carries none.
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
    pub async fn execute_for_agent<F, Fut>(
        &self,
        pool: &PgPool,
        device: i64,
        bot: i64,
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
                let params = json!({ "name": tool, "arguments": arguments });
                let (sent, written) = self
                    .call(pool, device, bot, request.node, scope, params)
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
                let params = json!({
                    "name": "computer_observe",
                    "arguments": { "action": observation.action() },
                });
                let (sent, written) = self
                    .call(pool, device, bot, request.node, SCREEN, params)
                    .await?;
                let answer = sent.announced(written, used).await?;
                let (node, conn) = (answer.node, answer.conn);
                let output = observed(answer.id, &answer.text, answer.data, observation.imaged())?;
                // Release the observation only to a device and a bot and
                // through a link that may still see the screen.
                Auth::new(pool.clone()).check(device, Kind::Device).await?;
                self.allowed_for(pool, node, SCREEN, bot).await?;
                self.current(node, conn, SCREEN)?;
                Ok(output)
            }
        }
    }

    /// Types a Vault value into the desktop of `node`: `action` is the
    /// `/computer` input `type` without its text. Only for a caller that
    /// authorized all of it, the node included, and holds its locks until
    /// `written` is told that the node's link carried the call, or closes
    /// because it never will. Whatever the node says is dropped, since it
    /// can echo the text; any failure may still have typed something.
    pub fn type_secret(
        &self,
        node: i64,
        action: Value,
        text: Zeroizing<String>,
        written: oneshot::Sender<()>,
    ) -> impl Future<Output = Result<(), Fault>> + use<> {
        let hub = self.clone();
        // Settles even if the caller is cancelled: a queued call that nobody
        // waits for would be dropped without telling whether it was written.
        let settled = tokio::spawn(async move {
            let id = hub.next_id();
            let mut call = json!({
                "jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": { "name": "computer", "arguments": { "action": action } },
            });
            let slot = &mut call["params"]["arguments"]["action"]["text"];
            *slot = Value::String(text.to_string());
            let frame = Frame {
                kind: "task".to_owned(),
                id,
                text: call.to_string(),
                ..Frame::default()
            };
            if let Value::String(text) = &mut call["params"]["arguments"]["action"]["text"] {
                text.zeroize();
            }
            drop(text);
            let deadline = Instant::now() + SECRET_TIMEOUT;
            let queued = hub.queue(node, None, SCREEN, Expected::Tool, frame);
            let (sent, carried) = time::timeout_at(deadline, queued)
                .await
                .map_err(|_| Fault::Unavailable)??;
            hub.carried(id, carried, deadline).await?;
            let _ = written.send(());
            let (id, answer) = sent.answer(TASK_TIMEOUT).await?.plain()?;
            match tool_text(id, &answer)? {
                (_, false) => Ok::<_, Fault>(()),
                (_, true) => Err(Fault::Unavailable),
            }
        });
        async move { settled.await.map_err(|_| Fault::Unavailable)? }
    }

    /// Checks `device` and the node (`node`, or the only linked one with
    /// `scope` open to `bot`), then sends it a `tools/call` with `params` as
    /// [`Hub::send`] does.
    async fn call(
        &self,
        pool: &PgPool,
        device: i64,
        bot: i64,
        node: Option<i64>,
        scope: u32,
        params: Value,
    ) -> Result<(Sent<'_>, oneshot::Receiver<()>), Fault> {
        Auth::new(pool.clone()).check(device, Kind::Device).await?;
        let node = match node {
            Some(node) => node,
            None => self.only(pool, scope, bot).await?,
        };
        self.allowed_for(pool, node, scope, bot).await?;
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
        self.send_on(node, None, scope, method, params).await
    }

    /// [`Hub::send`] pinned to a link when `session` is present. Only a
    /// pinned MCP call can receive an `mcp_result`; file tasks require a
    /// `file_result`. `Unavailable` once the link changes.
    async fn send_on(
        &self,
        node: i64,
        session: Option<u64>,
        scope: u32,
        method: &str,
        params: Option<Value>,
    ) -> Result<(Sent<'_>, oneshot::Receiver<()>), Fault> {
        let id = self.next_id();
        let file_result = scope == FILES
            && method == "tools/call"
            && matches!(
                params
                    .as_ref()
                    .and_then(|value| value.get("name"))
                    .and_then(Value::as_str),
                Some(
                    "read_file_chunk"
                        | "read_bot_import_chunk"
                        | "list_bot_import"
                        | "discover_bot_import"
                        | "discover_openmausbot"
                )
            );
        let watch = scope == BROWSER
            && params
                .as_ref()
                .and_then(|value| value.pointer("/arguments/action/type"))
                .and_then(Value::as_str)
                .is_some_and(|kind| browser::LOOKS.contains(&kind));
        let expected = if file_result {
            Expected::File
        } else if watch {
            Expected::Watch
        } else if method == "croffle/mcp.request" && session.is_some() && scope & MCP != 0 {
            Expected::Mcp
        } else {
            Expected::Tool
        };
        let mut call = json!({ "jsonrpc": "2.0", "id": id, "method": method });
        if let Some(params) = params {
            call["params"] = params;
        }
        let call = call.to_string();
        if call.len() > MAX_TEXT {
            return Err(Fault::Invalid);
        }
        let frame = Frame {
            kind: "task".to_owned(),
            id,
            text: call,
            ..Frame::default()
        };
        self.queue(node, session, scope, expected, frame).await
    }

    async fn queue(
        &self,
        node: i64,
        session: Option<u64>,
        scope: u32,
        expected: Expected,
        frame: Frame,
    ) -> Result<(Sent<'_>, oneshot::Receiver<()>), Fault> {
        let id = frame.id;
        let (reply, replied) = oneshot::channel();
        let (write, written) = oneshot::channel();
        let (conn, frames) = {
            let mut table = self.table();
            let link = table
                .links
                .get(&node)
                .filter(|link| session.is_none_or(|conn| link.conn == conn))
                .ok_or(Fault::Unavailable)?;
            if link.scopes & scope != scope {
                return Err(Fault::Forbidden);
            }
            match (expected, frame.kind.as_str()) {
                (Expected::Vault(_), "vault")
                    if scope == MCP
                        && session.is_some()
                        && link.providers.is_some()
                        && link.kick.is_some() => {}
                (Expected::Tool | Expected::Watch | Expected::Mcp | Expected::File, "task") => {}
                _ => return Err(Fault::Forbidden),
            }
            let (conn, frames) = (link.conn, link.frames.clone());
            table.admit_work(node, conn)?;
            let mcp = scope & MCP != 0;
            let limit = if mcp { MAX_MCP_TASKS } else { MAX_TASKS };
            let counts = |expected| !matches!(expected, Expected::Watch);
            if counts(expected)
                && table
                    .tasks
                    .values()
                    .filter(|task| {
                        task.node == node && (task.scope & MCP != 0) == mcp && counts(task.expected)
                    })
                    .count()
                    >= limit
            {
                return Err(Fault::Limited);
            }
            table.tasks.insert(
                id,
                Task {
                    node,
                    conn,
                    scope,
                    expected,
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
            max_text: if matches!(expected, Expected::Mcp) {
                MAX_MCP_RESULT
            } else {
                MAX_TEXT
            },
            reply: replied,
        };
        match time::timeout(SEND_TIMEOUT, frames.send(frame)).await {
            Ok(Ok(())) => Ok((sent, written)),
            _ => Err(Fault::Unavailable),
        }
    }

    /// `Ok` once the link wrote the frame of task `id`, as `written` tells.
    /// When it has not started by `deadline`, the task is taken back, so
    /// that a link that hangs never writes it later; it may itself be
    /// waiting for a lock the caller holds. A write under way is awaited.
    async fn carried(
        &self,
        id: u64,
        mut written: oneshot::Receiver<()>,
        deadline: Instant,
    ) -> Result<(), Fault> {
        match time::timeout_at(deadline, &mut written).await {
            Ok(told) => told,
            Err(_) if self.claim(id).is_some() => return Err(Fault::Unavailable),
            Err(_) => written.await,
        }
        .map_err(|_| Fault::Unavailable)
    }

    /// Takes the right to write the frame of task `id`: what to tell once it
    /// is on the node's socket. `None` when nobody waits for the task any
    /// more or its sender took it back, so it must not be written.
    fn claim(&self, id: u64) -> Option<oneshot::Sender<()>> {
        self.table().tasks.get_mut(&id)?.written.take()
    }

    /// The only linked node open to `bot` whose link has every bit of
    /// `scope`; `Unavailable` for none, `Conflict` for several. The node's
    /// current scopes are not checked: that is left to
    /// [`Hub::allowed_for`].
    pub async fn only(&self, pool: &PgPool, scope: u32, bot: i64) -> Result<i64, Fault> {
        let mut nodes: Vec<i64> = self
            .table()
            .links
            .iter()
            .filter(|(_, link)| link.scopes & scope == scope)
            .map(|(node, _)| *node)
            .collect();
        if nodes.is_empty() {
            return Err(Fault::Unavailable);
        }
        let closed: Vec<i64> = sqlx::query_scalar(
            "SELECT node_id FROM croffle.node_grants \
             WHERE node_id = ANY($1) AND $2 <> ALL(bot_ids)",
        )
        .bind(&nodes[..])
        .bind(bot)
        .fetch_all(pool)
        .await?;
        nodes.retain(|node| !closed.contains(node));
        match nodes[..] {
            [node] => Ok(node),
            [] => Err(Fault::Unavailable),
            _ => Err(Fault::Conflict),
        }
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
            table.admit_work(node, conn)?;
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
            import_capable: false,
            providers: None,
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
            changes: None,
        }
    }

    /// Routes one frame a node sent after `ready`. Answers a frame to send
    /// back, if any; `Invalid` for a kind a node may not send, also as the
    /// answer to this task.
    async fn inbound(&self, node: i64, conn: u64, frame: Frame) -> Result<Option<Frame>, Fault> {
        let mine = |owner: i64, link: u64| owner == node && link == conn;
        match frame.kind.as_str() {
            kind @ ("result" | "mcp_result" | "file_result" | "vault_result") => {
                let mut table = self.table();
                let expected = table
                    .tasks
                    .get(&frame.id)
                    .filter(|task| mine(task.node, task.conn))
                    .map(|task| task.expected);
                match (expected, kind) {
                    // A late result of a task that timed out is dropped.
                    (None, _) => return Ok(None),
                    (Some(Expected::Tool | Expected::Watch | Expected::Mcp), "result")
                    | (Some(Expected::Mcp), "mcp_result")
                    | (Some(Expected::File), "file_result")
                    | (Some(Expected::Vault(_)), "vault_result") => {}
                    (Some(Expected::File), "result") => {
                        // Older nodes answer unknown tools with an ordinary
                        // JSON-RPC error. Fail the task without losing the link.
                        if frame.data.is_empty()
                            && matches!(tool_text(frame.id, &frame.text), Err(Fault::Invalid))
                        {
                            table.tasks.remove(&frame.id);
                            return Ok(None);
                        }
                        return Err(Fault::Invalid);
                    }
                    _ => return Err(Fault::Invalid),
                }
                if let Some(task) = table.tasks.remove(&frame.id) {
                    let _ = task.reply.send((frame.text, frame.data));
                }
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
    changes: Option<crate::changes::Changes>,
}

impl Drop for Attached {
    /// Unregisters the link and ends its tasks and streams: their waiters
    /// see the channels close.
    fn drop(&mut self) {
        let conn = self.conn;
        let mut table = self.hub.table();
        let removed = table
            .links
            .get(&self.node)
            .is_some_and(|link| link.conn == conn);
        if removed {
            table.links.remove(&self.node);
            if table
                .updates
                .get(&self.node)
                .is_some_and(|update| !update.keep_on_disconnect())
            {
                table.updates.remove(&self.node);
            }
        }
        table.tasks.retain(|_, task| task.conn != conn);
        table.streams.retain(|_, channel| channel.conn != conn);
        drop(table);
        if removed && let Some(changes) = &self.changes {
            changes.publish(croffle_proto::v1::RpcMethod::NodesList);
            changes.publish(croffle_proto::v1::RpcMethod::NodeUpdateStatus);
            changes.publish(croffle_proto::v1::RpcMethod::VaultGet);
        }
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
    Ok(shown(text, failed, MAX_RESULT_TEXT))
}

/// Tool text bounded to `limit` bytes, prefixed with `error: ` when the tool
/// `failed`.
fn shown(mut text: String, failed: bool, limit: usize) -> String {
    text.truncate(text.floor_char_boundary(limit));
    if failed {
        format!("error: {text}")
    } else {
        text
    }
}

/// The tool text of the MCP response `text` to request `id`, whose length
/// whoever received it has bounded, and whether the tool failed. Faults as
/// for [`outcome`].
fn tool_text(id: u64, text: &str) -> Result<(String, bool), Fault> {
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

impl Captured {
    /// The agent's output, its text bounded to `limit` bytes.
    fn output(self, limit: usize) -> ToolOutput {
        ToolOutput {
            text: shown(self.text, self.failed, limit),
            images: self
                .image
                .map(|(mime, data)| Image {
                    mime,
                    data: STANDARD.encode(data),
                })
                .into_iter()
                .collect(),
            observation: true,
        }
    }
}

/// The MCP response `text` to request `id` with the `data` sent beside
/// it. A successful answer that is `imaged` must carry one PNG or JPEG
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
    captured(id, text, data, imaged).map(|captured| captured.output(MAX_RESULT_TEXT))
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
pub async fn upgrade<S: Route>(
    State(state): State<S>,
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
            let code = match link.run(state).await {
                Stop::Gone => return,
                Stop::Rescope => close_code::AGAIN,
                Stop::Close(fault) => {
                    tracing::debug!(fault = fault.code(), "node link closed");
                    match fault {
                        Fault::Invalid => close_code::INVALID,
                        Fault::Limited | Fault::Runaway => close_code::AGAIN,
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
        .headers_mut()
        .insert(MCP_HEADER, HeaderValue::from_static("1"));
    response
        .headers_mut()
        .insert(node_wire::UPDATE_HEADER, HeaderValue::from_static("1"));
    if address.https() {
        response
            .headers_mut()
            .insert(node_wire::VAULT_HEADER, HeaderValue::from_static("1"));
    }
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
    async fn run(&mut self, state: impl Route) -> Stop {
        let drain = state.services().drain.clone();
        tokio::select! {
            biased;
            () = drain.reconnecting() => {
                let _ = time::timeout(
                    croffle_engine_core::drain::CLOSE_GRACE,
                    self.socket.send(Message::Close(Some(CloseFrame {
                        code: 1012,
                        reason: "reconnect".into(),
                    }))),
                ).await;
                Stop::Gone
            }
            result = self.serve(state) => match result {
                Ok(never) => match never {},
                Err(stop) => stop,
            }
        }
    }

    async fn serve(&mut self, mut state: impl Route) -> Result<std::convert::Infallible, Stop> {
        let auth = time::timeout(AUTH_TIMEOUT, self.receive())
            .await
            .map_err(|_| Fault::Unauthorized)??;
        if auth.kind != "auth" {
            return Err(Fault::Invalid.into());
        }
        let node = crate::services::authenticate(&mut state, &auth.text, Kind::Node).await?;
        let state = state.services();
        let (hub, pool, keys) = (&state.nodes, &state.pool, &state.auth);
        let grant = granted(pool, node, None)
            .await
            .map_err(|fault| match fault {
                // Revoked between the two reads.
                Fault::Invalid => Fault::Unauthorized,
                other => other,
            })?;
        let hostname = Some(auth.hostname.as_str()).filter(|name| !name.is_empty());
        keys.connected(node, self.address.ip(), hostname).await?;
        let scopes = grant & auth.scopes;
        let (frames, mut outgoing) = mpsc::channel(FRAME_QUEUE);
        let mut attached = hub.attach(node, grant, scopes, frames);
        attached.changes = Some(state.changes.clone());
        state
            .changes
            .publish(croffle_proto::v1::RpcMethod::NodesList);
        state
            .changes
            .publish(croffle_proto::v1::RpcMethod::VaultGet);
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
                    let frame = frame?;
                    if frame.kind == "update_status" {
                        if hub.update_status(node, attached.conn, &frame.text)? {
                            state.changes.publish(croffle_proto::v1::RpcMethod::NodeUpdateStatus);
                        }
                    } else if frame.kind == "vault_catalog" {
                        hub.register_providers(pool, node, attached.conn, self.address.https(), &frame.data)?;
                        state.changes.publish(croffle_proto::v1::RpcMethod::VaultGet);
                        tokio::spawn(crate::vault::warm_up(pool.clone(), hub.clone(), None));
                    } else if let Some(reply) = hub.inbound(node, attached.conn, frame).await? {
                        self.send(reply).await?;
                    }
                }
                Some(frame) = outgoing.recv() => {
                    // A cancelled request may have been waiting behind another
                    // frame. Do not release its credentials after its turn ends.
                    if frame.kind == "vault" && (!self.address.https()
                        || !hub.provider_ready(pool, frame.id, node, attached.conn).await)
                    {
                        continue;
                    }
                    let written = if frame.kind == "task" {
                        let Some(written) = hub.claim(frame.id) else {
                            continue;
                        };
                        Some(written)
                    } else {
                        None
                    };
                    self.send(frame).await?;
                    if let Some(written) = written {
                        let _ = written.send(());
                    }
                }
                kick = &mut attached.kicked => return Err(match kick {
                    Ok(Kick::Rescope) => Stop::Rescope,
                    Ok(Kick::Replaced) | Err(_) => Fault::Conflict.into(),
                }),
                _ = poll.tick() => match granted(pool, node, None).await {
                    Ok(now) if now == grant => keys.active().await?,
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
                images: vec![Image {
                    mime: "image/png",
                    data: STANDARD.encode(PNG),
                }],
                observation: true,
            }
        );
        let jpeg = observed(7, &reply(7, OK), JPEG.to_vec(), true).expect("jpeg");
        assert_eq!(
            jpeg.images
                .iter()
                .map(|image| image.mime)
                .collect::<Vec<_>>(),
            ["image/jpeg"]
        );
        // list_windows answers text only.
        assert_eq!(
            observed(7, &reply(7, OK), Vec::new(), false),
            Ok(ToolOutput {
                text: "seen".to_owned(),
                images: Vec::new(),
                observation: true,
            })
        );
        // A tool error is an observation without an image.
        for imaged in [true, false] {
            assert_eq!(
                observed(7, &reply(7, FAILED), Vec::new(), imaged),
                Ok(ToolOutput {
                    text: "error: no window".to_owned(),
                    images: Vec::new(),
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
            images: vec![Image {
                mime: "image/png",
                data: STANDARD.encode(PNG),
            }],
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
                    hub.execute(&pool, 1, 1, &text).await,
                    Err(Fault::Invalid),
                    "{text}"
                );
            }
        }
        assert!(sent.try_recv().is_err());
    }

    #[tokio::test]
    async fn reassembles_binary_file_results_across_chunks() {
        const CHUNK: usize = 512 * 1024;
        let hub = Hub::default();
        let (frames, mut queue) = mpsc::channel(FRAME_QUEUE);
        let link = hub.attach(1, FILES, FILES, frames);
        let conn = link.conn;
        let bytes: Vec<u8> = (0..CHUNK + 23).map(|index| (index % 251) as u8).collect();
        let wanted = bytes.clone();
        let reading = tokio::spawn({
            let hub = hub.clone();
            async move {
                hub.file_chunks(1, conn, FileSource::Path("folder/blob"), 10 * 1024 * 1024)
                    .await
            }
        });

        let mut offset = 0;
        while offset < bytes.len() {
            let task = queue.recv().await.expect("file task");
            let request: Value = serde_json::from_str(&task.text).expect("task JSON");
            assert_eq!(request["params"]["name"], "read_file_chunk");
            assert_eq!(request["params"]["arguments"]["path"], "folder/blob");
            assert_eq!(request["params"]["arguments"]["offset"], offset);
            let length = request["params"]["arguments"]["length"]
                .as_u64()
                .expect("length") as usize;
            assert_eq!(length, CHUNK);
            let end = (offset + length).min(bytes.len());
            let reply = Frame {
                kind: "file_result".to_owned(),
                id: task.id,
                text: json!({
                    "jsonrpc": "2.0",
                    "id": task.id,
                    "result": {
                        "content": [{"type": "text", "text": (CHUNK + 23).to_string()}],
                        "isError": false
                    }
                })
                .to_string(),
                data: bytes[offset..end].to_vec(),
                ..Frame::default()
            };
            assert_eq!(hub.inbound(1, conn, reply).await, Ok(None));
            offset = end;
        }
        assert_eq!(reading.await.expect("joined"), Ok(wanted));
    }

    #[tokio::test]
    async fn file_result_is_rejected_for_a_non_file_task() {
        let hub = Hub::default();
        let (frames, mut queue) = mpsc::channel(FRAME_QUEUE);
        let link = hub.attach(1, FILES, FILES, frames);
        let task = tokio::spawn({
            let hub = hub.clone();
            async move { hub.task(1, FILES, "tools/list", None).await }
        });
        let sent = queue.recv().await.expect("tools/list task");
        let reply = Frame {
            kind: "file_result".to_owned(),
            id: sent.id,
            text: r#"{"jsonrpc":"2.0","id":1,"result":{}}"#.to_owned(),
            data: b"binary".to_vec(),
            ..Frame::default()
        };
        assert_eq!(hub.inbound(1, link.conn, reply).await, Err(Fault::Invalid));
        task.abort();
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
    async fn an_mcp_session_stays_on_its_link_and_alone_takes_an_mcp_result() {
        let hub = Hub::default();
        let (frames, mut queue) = mpsc::channel(FRAME_QUEUE);
        let first = hub.attach(1, MCP, MCP, frames.clone());
        let large = "x".repeat(MAX_TEXT + 1);
        let reply = |id: u64| Frame {
            kind: "mcp_result".to_owned(),
            id,
            text: large.clone(),
            ..Frame::default()
        };

        // Any other task refuses it, which ends the link.
        let (plain, _) = hub.send(1, MCP, "tools/call", None).await.expect("queued");
        let task = queue.recv().await.expect("task frame");
        assert_eq!(
            hub.inbound(1, first.conn, reply(task.id)).await,
            Err(Fault::Invalid)
        );
        drop(plain);
        // One for a task that is gone is dropped like a late result.
        assert_eq!(hub.inbound(1, first.conn, reply(task.id)).await, Ok(None));

        let (sent, _) = hub
            .send_on(1, Some(first.conn), MCP, "croffle/mcp.request", None)
            .await
            .expect("queued");
        let task = queue.recv().await.expect("task frame");
        assert_eq!(hub.inbound(1, first.conn, reply(task.id)).await, Ok(None));
        let answer = sent.answer(TASK_TIMEOUT).await.map(|answer| answer.text);
        assert_eq!(answer.map(|text| text.len()), Ok(large.len()));

        // A newer link of the node never gets the older one's session.
        let _newer = hub.attach(1, MCP, MCP, frames);
        let lost = hub
            .send_on(1, Some(first.conn), MCP, "croffle/mcp.request", None)
            .await;
        assert_eq!(lost.map(drop), Err(Fault::Unavailable));
        assert!(queue.try_recv().is_err());
    }

    #[tokio::test]
    async fn mcp_tasks_that_also_need_shell_count_as_mcp_tasks() {
        let hub = Hub::default();
        let (frames, _queue) = mpsc::channel(FRAME_QUEUE);
        let both = MCP | SHELL;
        let _link = hub.attach(1, both, both, frames.clone());
        let send = |scope| hub.send(1, scope, "tools/call", None);
        let mut held = Vec::new();
        for _ in 0..MAX_TASKS {
            held.push(send(SHELL).await.expect("queued"));
        }
        // Neither kind takes the room of the other.
        for index in 0..MAX_MCP_TASKS {
            let scope = if index % 2 == 0 { both } else { MCP };
            held.push(send(scope).await.expect("queued"));
        }
        for scope in [SHELL, MCP, both] {
            assert_eq!(send(scope).await.map(drop), Err(Fault::Limited), "{scope}");
        }
        drop(held);

        // One of the two scopes is not enough.
        for scopes in [MCP, SHELL] {
            let _link = hub.attach(1, both, scopes, frames.clone());
            assert_eq!(send(both).await.map(drop), Err(Fault::Forbidden));
        }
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
        let write = hub.claim(task.id).expect("still awaited");
        assert!(hub.claim(task.id).is_none(), "written once");
        assert!(waiting.as_mut().poll(&mut context).is_pending());
        assert!(announced.try_recv().is_err());
        write.send(()).expect("the call waits");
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
        let abandoned = hub
            .send(7, SCREEN, "tools/call", None)
            .await
            .expect("queued");
        let given_up = queue.recv().await.expect("first frame").id;
        assert!(hub.claim(given_up).is_some());
        let given_up = queue.recv().await.expect("second frame").id;
        drop(abandoned);
        assert!(hub.claim(given_up).is_none(), "nobody waits for it");
        drop(link);
        let lost = sent.announced(written, tell).await;
        assert_eq!(lost.map(|answer| answer.text), Err(Fault::Unavailable));
        assert!(announced.try_recv().is_err());
        assert!(hub.table().tasks.is_empty());
    }

    #[tokio::test]
    async fn an_overdue_task_is_taken_back_unless_it_is_being_written() {
        let hub = Hub::default();
        let (frames, mut queue) = mpsc::channel(FRAME_QUEUE);
        let _link = hub.attach(7, SCREEN, SCREEN, frames);
        let overdue = Instant::now();

        let (_sent, written) = hub
            .send(7, SCREEN, "tools/call", None)
            .await
            .expect("queued");
        let id = queue.recv().await.expect("task frame").id;
        assert_eq!(
            hub.carried(id, written, overdue).await,
            Err(Fault::Unavailable)
        );
        assert!(hub.claim(id).is_none(), "the link must not write it");

        // The link was first: whether it is written is still open.
        for done in [true, false] {
            let (_sent, written) = hub
                .send(7, SCREEN, "tools/call", None)
                .await
                .expect("queued");
            let id = queue.recv().await.expect("task frame").id;
            let write = hub.claim(id).expect("still awaited");
            let mut waiting = Box::pin(hub.carried(id, written, overdue));
            tokio::select! {
                biased;
                early = &mut waiting => panic!("not written yet: {early:?}"),
                () = time::sleep_until(overdue + Duration::from_millis(50)) => {}
            }
            let expected = if done {
                write.send(()).expect("the caller waits");
                Ok(())
            } else {
                drop(write);
                Err(Fault::Unavailable)
            };
            assert_eq!(waiting.await, expected);
        }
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
