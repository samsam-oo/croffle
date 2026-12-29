//! MCP servers that bots may use through the croffle agent tool.
//!
//! The registry lives in the settings table under `mcp` (see
//! [`McpServers`]); this module is its only writer. A server is an
//! endpoint, or a stdio program of a node, with a display name, its caller,
//! and the bots it is assigned to: every bot, including bots created later
//! (`bot_ids` `null`), or the listed existing bots (none when empty). The
//! caller is the engine, or the paired node `node_id` names; neither ever
//! stands in for the other. A node that is itself for some bots only keeps
//! its servers from every other bot, whatever their `bot_ids` say.
//! Everything but its random ID can be changed; its place in the list stays.
//! No header or credential is part of a registration; the only credential
//! ever sent is the access token of an optional OAuth grant (see
//! [`oauth`]), never stored in PostgreSQL and never for a node's server.
//! The endpoint rules are [`transport::validate`]'s for the engine and
//! [`settings::mcp_node_url`]'s for a node, whose operator decides which
//! endpoints it really calls. A program is only stored here: the engine
//! never starts one, and its node does only for a request to the server.
//!
//! - `GET /api/mcp` answers `{"servers":[{"id":"…","name":"…","url":"…",
//!   "node_id"?:n,"bot_ids":[n]|null}]}` in registration order, with
//!   `bot_ids` in ascending order and `node_id` only when a node calls. A
//!   program has `"stdio":{"command":"…","args":["…"]}` instead of `url`.
//! - `POST /api/mcp` takes one change and answers the registry as `GET`
//!   does, after it:
//!   - `{"op":"add","name":"…","url":"…","node_id"?:n,"bot_ids":[n]|null}`
//!     registers a server under a new random ID of
//!     [`MCP_ID_DIGITS`](settings::MCP_ID_DIGITS) lowercase hex digits;
//!   - `{"op":"add","name":"…","stdio":{"command":"…","args"?:["…"]},
//!     "node_id":n,"bot_ids":[n]|null}` registers a program likewise;
//!   - `{"op":"update","id":"…","name":"…","url":"…","node_id"?:n}`, or
//!     with `stdio` in place of `url`, replaces its name, its URL or
//!     program, and its caller, the engine without `node_id`; its bots stay.
//!     One that changes more than the name forgets, in the same
//!     transaction, its OAuth grant and flow (see [`oauth`]), so that no
//!     token ever goes to another address;
//!   - `{"op":"assign","id":"…","bot_ids":[n]|null}` replaces its bots;
//!   - `{"op":"remove","id":"…"}` unregisters it and likewise forgets its
//!     OAuth grant and flow.
//!
//!   Names are trimmed and must be 1 to
//!   [`MAX_MCP_NAME_BYTES`](settings::MAX_MCP_NAME_BYTES) bytes without
//!   control characters, unique without regard to case (`conflict`
//!   otherwise). A URL is at most
//!   [`MAX_MCP_URL_BYTES`](settings::MAX_MCP_URL_BYTES) bytes and must pass
//!   its caller's rules; a program must pass
//!   [`McpStdio::validate`](settings::McpStdio::validate). `node_id`, never
//!   `null`, must be an active node (`invalid` otherwise) granted [`MCP`],
//!   and for a program also [`SHELL`] (`forbidden` otherwise), online
//!   or not; a node that is revoked or loses a grant later keeps its
//!   registrations, whose calls then fail. An `update` that leaves the URL
//!   or program and the caller as they are checks neither them nor the node
//!   again, so such a server can still be renamed. `bot_ids` is required
//!   where shown, `null` or at most
//!   [`MAX_MCP_BOTS`](settings::MAX_MCP_BOTS) distinct IDs of existing
//!   bots. A credential-shaped name, URL, or program, an unknown server ID,
//!   or any other bad field is `invalid`; a registration past
//!   [`MAX_MCP_SERVERS`](settings::MAX_MCP_SERVERS) is `limited`. Each
//!   change commits with a `settings_changed` event whose text is `mcp`.
//!
//! Both routes need `Authorization: Bearer <key>` of an active device. A
//! body is JSON of at most [`MAX_MCP_BYTES`] with exactly the documented
//! fields; only `node_id`, for a URL, and `args` may be left out.
//!
//! A bot whose user lets it set up MCP servers on its own (see
//! `crate::ai::tools::manage`) changes the registry through [`set_up`], with
//! the same checks, but only for servers the engine calls itself, and reads
//! it through [`registered`] and [`sign_ins`].
//!
//! Writers serialize on [`settings::lock_mcp`] before they read the
//! registry, so concurrent changes, also the first registration, never
//! lose one another. [`servers`] reads the registry, with the bots of its
//! nodes, fresh on every call, so a change of either applies from a bot's
//! next MCP action on.
//!
//! Optional OAuth sign-in per server is [`oauth`]'s, under
//! `/api/mcp/oauth`.

pub(crate) mod oauth;
pub(crate) mod transport;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};

use crate::api::{device, read_json_within, respond};
use crate::http::{self, AppState, MAX_MCP_BYTES};
use crate::node_wire::{MCP, SHELL};
use crate::settings::{self, McpServer, McpServers, McpStdio};
use crate::{Fault, guard};

/// Settings key of the registry.
const KEY: &str = "mcp";
/// Random bytes of a server ID.
const ID_BYTES: usize = settings::MCP_ID_DIGITS / 2;

/// A server one bot may use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Server {
    pub(crate) id: String,
    pub(crate) name: String,
    /// Empty for a program.
    pub(crate) url: String,
    /// The program that `node_id`, then always set, starts.
    pub(crate) stdio: Option<McpStdio>,
    /// The paired node that calls it; `None` when the engine does.
    pub(crate) node_id: Option<i64>,
}

/// One change of `POST /api/mcp`.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Add {
        name: String,
        #[serde(default, deserialize_with = "settings::present")]
        url: Option<String>,
        #[serde(default, deserialize_with = "settings::present")]
        stdio: Option<McpStdio>,
        #[serde(default, deserialize_with = "settings::present")]
        node_id: Option<i64>,
        #[serde(deserialize_with = "required")]
        bot_ids: Option<Vec<i64>>,
    },
    Update {
        id: String,
        name: String,
        #[serde(default, deserialize_with = "settings::present")]
        url: Option<String>,
        #[serde(default, deserialize_with = "settings::present")]
        stdio: Option<McpStdio>,
        #[serde(default, deserialize_with = "settings::present")]
        node_id: Option<i64>,
    },
    Assign {
        id: String,
        #[serde(deserialize_with = "required")]
        bot_ids: Option<Vec<i64>>,
    },
    Remove {
        id: String,
    },
}

/// A nullable field that must still be present: with `deserialize_with`,
/// serde reports a missing field instead of defaulting to `None`.
pub(crate) fn required<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Vec<i64>>, D::Error> {
    Option::deserialize(value)
}

/// The servers `bot` may use, in registration order, read fresh: those
/// assigned to it, without those called by a node that is not for it. One
/// whose node was revoked or lacks a scope stays; its calls fail.
/// `Unavailable` for a stored registry that does not parse, so a damaged
/// row never grants a server.
pub(crate) async fn servers(pool: &PgPool, bot: i64) -> Result<Vec<Server>, Fault> {
    // `bot_ids` is null for a node that every bot may use.
    let (stored, barred): (Option<Value>, Vec<i64>) = sqlx::query_as(
        "SELECT (SELECT value FROM croffle.settings WHERE key = $1), \
         ARRAY(SELECT node_id FROM croffle.node_grants \
               WHERE bot_ids IS NOT NULL AND NOT bot_ids @> ARRAY[$2::bigint])",
    )
    .bind(KEY)
    .bind(bot)
    .fetch_one(pool)
    .await?;
    Ok(parsed(stored)?
        .assigned(bot)
        .filter(|server| server.node_id.is_none_or(|node| !barred.contains(&node)))
        .map(|server| Server {
            id: server.id,
            name: server.name,
            url: server.url.unwrap_or_default(),
            stdio: server.stdio,
            node_id: server.node_id,
        })
        .collect())
}

/// The registry inside `tx`, stable until it ends under
/// [`settings::lock_mcp`].
pub(crate) async fn registered(tx: &mut Transaction<'_, Postgres>) -> Result<McpServers, Fault> {
    parsed(settings::current(tx, KEY).await?.map(|(value, _)| value))
}

/// The sign-in of every registered server in registration order, for no
/// device in particular: `{"enabled":bool,"servers":[{"id":"…",
/// "status":"none"|"connected"|"reconnect","pending":bool}]}`, where
/// `pending` tells that one started from any device is not finished.
pub(crate) async fn sign_ins(tx: &mut Transaction<'_, Postgres>) -> Result<Value, Fault> {
    let ids: Vec<String> = registered(tx)
        .await?
        .servers
        .into_iter()
        .map(|server| server.id)
        .collect();
    let states: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT s.id, COALESCE(g.status, 'none'), p.server_id IS NOT NULL \
         FROM unnest($1::text[]) WITH ORDINALITY AS s (id, place) \
         LEFT JOIN croffle.mcp_oauth_grants g ON g.server_id = s.id \
         LEFT JOIN croffle.mcp_oauth_pending p \
             ON p.server_id = s.id AND p.expires_at > now() \
         ORDER BY s.place",
    )
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await?;
    let servers: Vec<Value> = states
        .into_iter()
        .map(|(id, status, pending)| json!({"id": id, "status": status, "pending": pending}))
        .collect();
    Ok(json!({"enabled": oauth::store::enabled(), "servers": servers}))
}

/// Whether a server may be registered as `name` at `url` for the engine to
/// call, as far as these two tell; the registration checks them again.
pub(crate) fn addable(name: &str, url: &str, listed: &transport::Listed) -> Result<(), Fault> {
    settings::mcp_name(name)?;
    endpoint(url, None, listed)
}

/// Makes the change `body` of `POST /api/mcp` in `tx` for `device`, with
/// every check of that route, and answers the registry after it. `None`, and
/// nothing changed, for one that takes a device's own request: an update, a
/// removal, and whatever concerns a server that a node calls or starts.
/// Notify after commit. Lock order: that of [`settings::lock_mcp`].
pub(crate) async fn set_up(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    body: Value,
    listed: &transport::Listed,
) -> Result<Option<McpServers>, Fault> {
    let change: Change = serde_json::from_value(body).map_err(|_| Fault::Invalid)?;
    settings::lock_mcp(tx).await?;
    let own = match &change {
        Change::Add { stdio, node_id, .. } => stdio.is_none() && node_id.is_none(),
        Change::Assign { id, .. } => registered(tx)
            .await?
            .servers
            .iter()
            .find(|server| server.id == *id)
            .ok_or(Fault::Invalid)?
            .node_id
            .is_none(),
        Change::Update { .. } | Change::Remove { .. } => false,
    };
    if !own {
        return Ok(None);
    }
    apply_in(tx, device, change, listed)
        .await
        .map(|(registry, _)| Some(registry))
}

/// `GET /api/mcp`.
pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let read = async {
        device(&state, &headers).await?;
        parsed(settings::get(&state.pool, KEY).await?)
    };
    match read.await {
        Ok(registry) => respond(StatusCode::OK, &registry),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/mcp`.
pub(crate) async fn post(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let change: Change = match read_json_within(request, MAX_MCP_BYTES).await {
        Ok(change) => change,
        Err(response) => return response,
    };
    match apply(&state.pool, device, change).await {
        Ok((registry, forgotten)) => {
            if let Some((id, generation)) = forgotten {
                state.oauth.forget(&id);
                if let Some(generation) = generation {
                    oauth::store::discard(&state.pool, &generation).await;
                }
            }
            state.events.notify();
            respond(StatusCode::OK, &registry)
        }
        Err(fault) => http::fault(fault),
    }
}

/// The stored registry, empty when none is stored; `Unavailable` when it
/// does not fit [`McpServers::validate`].
fn parsed(stored: Option<Value>) -> Result<McpServers, Fault> {
    let Some(value) = stored else {
        return Ok(McpServers::default());
    };
    let registry = McpServers::deserialize(value).map_err(|_| Fault::Unavailable)?;
    registry.validate().map_err(|_| Fault::Unavailable)?;
    Ok(registry)
}

/// The ID of a server whose sign-in ended with a change, and the generation
/// of the OAuth grant removed for it, if any.
type Forgotten = (String, Option<String>);

/// [`apply_in`] in a transaction of its own.
async fn apply(
    pool: &PgPool,
    device: i64,
    change: Change,
) -> Result<(McpServers, Option<Forgotten>), Fault> {
    let mut tx = pool.begin().await?;
    let applied = apply_in(&mut tx, device, change, transport::Listed::for_pool(pool)).await?;
    tx.commit().await?;
    Ok(applied)
}

/// Applies `change` for `device` in `tx` and stores the result with its
/// `settings_changed` event; returns the registry after it and the server
/// whose sign-in it ended: a removed one, or one with another URL, program,
/// or caller than before.
async fn apply_in(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    change: Change,
    listed: &transport::Listed,
) -> Result<(McpServers, Option<Forgotten>), Fault> {
    let mut forgotten = None;
    settings::lock_mcp(tx).await?;
    let mut registry = registered(tx).await?;
    match change {
        Change::Add {
            name,
            url,
            stdio,
            node_id,
            bot_ids,
        } => {
            let name = settings::mcp_name(&name)?;
            target(tx, url.as_deref(), stdio.as_ref(), node_id, listed).await?;
            let bot_ids = bots(tx, bot_ids).await?;
            name_free(&registry, name, None)?;
            if registry.servers.len() >= settings::MAX_MCP_SERVERS {
                return Err(Fault::Limited);
            }
            let id = fresh_id(&registry)?;
            registry.servers.push(McpServer {
                id,
                name: name.to_owned(),
                url,
                stdio,
                node_id,
                bot_ids,
            });
        }
        Change::Update {
            id,
            name,
            url,
            stdio,
            node_id,
        } => {
            let name = settings::mcp_name(&name)?;
            let index = position(&registry, &id)?;
            let server = &registry.servers[index];
            let moved = server.url != url || server.stdio != stdio || server.node_id != node_id;
            if moved {
                target(tx, url.as_deref(), stdio.as_ref(), node_id, listed).await?;
            }
            name_free(&registry, name, Some(&id))?;
            let server = &mut registry.servers[index];
            name.clone_into(&mut server.name);
            server.url = url;
            server.stdio = stdio;
            server.node_id = node_id;
            forgotten = moved.then_some(id);
        }
        Change::Assign { id, bot_ids } => {
            let bot_ids = bots(tx, bot_ids).await?;
            let index = position(&registry, &id)?;
            registry.servers[index].bot_ids = bot_ids;
        }
        Change::Remove { id } => {
            registry.servers.remove(position(&registry, &id)?);
            forgotten = Some(id);
        }
    }
    // The device row before the grant and flow rows, in the order of a
    // device revocation, and both before the event log that `put` locks.
    let forgotten = match forgotten {
        Some(id) => {
            oauth::active(tx, device).await?;
            let generation = oauth::store::remove(tx, &id).await?;
            Some((id, generation))
        }
        None => None,
    };
    let value = serde_json::to_value(&registry).map_err(|_| Fault::Unavailable)?;
    settings::put(tx, device, KEY, &value, false).await?;
    Ok((registry, forgotten))
}

/// The place of the registered server `id`; `Invalid` for an unknown one.
fn position(registry: &McpServers, id: &str) -> Result<usize, Fault> {
    registry
        .servers
        .iter()
        .position(|server| server.id == id)
        .ok_or(Fault::Invalid)
}

/// `Conflict` when a registered server, other than `own` itself, has the
/// name `name`.
fn name_free(registry: &McpServers, name: &str, own: Option<&str>) -> Result<(), Fault> {
    let taken = registry
        .servers
        .iter()
        .any(|server| own != Some(&server.id) && settings::same_mcp_name(&server.name, name));
    if taken { Err(Fault::Conflict) } else { Ok(()) }
}

/// Checks what a server is to be from now on: exactly one of a `url`, which
/// its caller may call (see [`endpoint`]), and a program of a node, and a
/// `node` that is [`granted`] what that needs.
async fn target(
    tx: &mut Transaction<'_, Postgres>,
    url: Option<&str>,
    stdio: Option<&McpStdio>,
    node: Option<i64>,
    listed: &transport::Listed,
) -> Result<(), Fault> {
    let scopes = match (url, stdio, node) {
        (Some(url), None, _) => {
            endpoint(url, node, listed)?;
            MCP
        }
        (None, Some(stdio), Some(_)) => {
            stdio.validate()?;
            MCP | SHELL
        }
        _ => return Err(Fault::Invalid),
    };
    match node {
        Some(node) => granted(tx, node, scopes).await,
        None => Ok(()),
    }
}

/// Checks a server's new URL: at most
/// [`MAX_MCP_URL_BYTES`](settings::MAX_MCP_URL_BYTES) bytes, not
/// credential-shaped, and an endpoint that [`transport::validate`] allows
/// the engine or, for a node, [`settings::mcp_node_url`] allows. The
/// engine's network rules say nothing about what a node may reach.
fn endpoint(url: &str, node: Option<i64>, listed: &transport::Listed) -> Result<(), Fault> {
    if url.len() > settings::MAX_MCP_URL_BYTES {
        return Err(Fault::Invalid);
    }
    match node {
        Some(_) => settings::mcp_node_url(url)?,
        None => transport::validate(url, listed)?,
    }
    guard::check(url)
}

/// `Ok` when `node` is an active node granted all of `needed`: `Invalid`
/// when it is not an active node, `Forbidden` without the grant. A later
/// revocation is checked on every call, so nothing is locked here.
async fn granted(tx: &mut Transaction<'_, Postgres>, node: i64, needed: u32) -> Result<(), Fault> {
    let scopes: i32 = sqlx::query_scalar(
        "SELECT coalesce(g.scopes, 0) FROM croffle.devices d \
         LEFT JOIN croffle.node_grants g ON g.node_id = d.id \
         WHERE d.id = $1 AND d.kind = 'node'",
    )
    .bind(node)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Invalid)?;
    let scopes = u32::try_from(scopes).map_err(|_| Fault::Unavailable)?;
    if scopes & needed != needed {
        return Err(Fault::Forbidden);
    }
    Ok(())
}

/// `bot_ids` in ascending order, when `null` or at most
/// [`MAX_MCP_BOTS`](settings::MAX_MCP_BOTS) distinct IDs of existing bots;
/// `Invalid` otherwise. Hold their membership until the grant commits.
pub(crate) async fn bots(
    tx: &mut Transaction<'_, Postgres>,
    bot_ids: Option<Vec<i64>>,
) -> Result<Option<Vec<i64>>, Fault> {
    let Some(mut ids) = bot_ids else {
        return Ok(None);
    };
    ids.sort_unstable();
    if ids.len() > settings::MAX_MCP_BOTS
        || ids.first().is_some_and(|first| *first <= 0)
        || ids.windows(2).any(|pair| pair[0] == pair[1])
    {
        return Err(Fault::Invalid);
    }
    let found: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM (SELECT id FROM croffle.bots WHERE id = ANY($1) FOR KEY SHARE) b",
    )
    .bind(&ids[..])
    .fetch_one(&mut **tx)
    .await?;
    if usize::try_from(found).ok() != Some(ids.len()) {
        return Err(Fault::Invalid);
    }
    Ok(Some(ids))
}

/// A random server ID that no registered server holds.
fn fresh_id(registry: &McpServers) -> Result<String, Fault> {
    loop {
        let mut random = [0u8; ID_BYTES];
        getrandom::fill(&mut random).map_err(|_| Fault::Unavailable)?;
        let id = hex::encode(random);
        if registry.servers.iter().all(|server| server.id != id) {
            return Ok(id);
        }
    }
}
