//! Remote MCP servers that bots may use through the croffle agent tool.
//!
//! The registry lives in the settings table under `mcp` (see
//! [`McpServers`]); this module is its only writer. A server is a remote
//! Streamable HTTP endpoint with a display name and the bots it is
//! assigned to: every bot, including bots created later (`bot_ids`
//! `null`), or the listed existing bots (none when empty). Its ID, name,
//! and URL never change; only its bots do. No command, header, or
//! credential is part of a registration; the only credential ever sent is
//! the access token of an optional OAuth grant (see [`oauth`]), never
//! stored in PostgreSQL. The endpoint rules are [`transport::validate`]'s.
//!
//! - `GET /api/mcp` answers `{"servers":[{"id":"…","name":"…","url":"…",
//!   "bot_ids":[n]|null}]}` in registration order, with `bot_ids` in
//!   ascending order.
//! - `POST /api/mcp` takes one change and answers the registry as `GET`
//!   does, after it:
//!   - `{"op":"add","name":"…","url":"…","bot_ids":[n]|null}` registers a
//!     server under a new random ID of
//!     [`MCP_ID_DIGITS`](settings::MCP_ID_DIGITS) lowercase hex digits;
//!   - `{"op":"assign","id":"…","bot_ids":[n]|null}` replaces its bots;
//!   - `{"op":"remove","id":"…"}` unregisters it and, in the same
//!     transaction, forgets its OAuth grant and flow (see [`oauth`]).
//!
//!   Names are trimmed and must be 1 to
//!   [`MAX_MCP_NAME_BYTES`](settings::MAX_MCP_NAME_BYTES) bytes without
//!   control characters, unique without regard to case (`conflict`
//!   otherwise). A URL is at most
//!   [`MAX_MCP_URL_BYTES`](settings::MAX_MCP_URL_BYTES) bytes and must pass
//!   [`transport::validate`]. `bot_ids` is required, `null` or at most
//!   [`MAX_MCP_BOTS`](settings::MAX_MCP_BOTS) distinct IDs of existing
//!   bots. A credential-shaped name or URL, an unknown server ID, or any
//!   other bad field is `invalid`; a registration past
//!   [`MAX_MCP_SERVERS`](settings::MAX_MCP_SERVERS) is `limited`. Each
//!   change commits with a `settings_changed` event whose text is `mcp`.
//!
//! Both routes need `Authorization: Bearer <key>` of an active device. A
//! body is JSON of at most [`MAX_MCP_BYTES`] with exactly the documented
//! fields; nullable fields are still required.
//!
//! Writers serialize on [`settings::lock_mcp`] before they read the
//! registry, so concurrent changes, also the first registration, never
//! lose one another. [`servers`] reads the registry fresh on every call,
//! so a change applies from a bot's next MCP action on.
//!
//! Optional OAuth sign-in per server is [`oauth`]'s, under
//! `/api/mcp/oauth`.

pub(crate) mod oauth;
pub(crate) mod transport;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};

use crate::api::{device, read_json_within, respond};
use crate::http::{self, AppState, MAX_MCP_BYTES};
use crate::settings::{self, McpServer, McpServers};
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
    pub(crate) url: String,
}

/// One change of `POST /api/mcp`.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Add {
        name: String,
        url: String,
        #[serde(deserialize_with = "required")]
        bot_ids: Option<Vec<i64>>,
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

/// The servers assigned to `bot`, in registration order, read fresh.
/// `Unavailable` for a stored registry that does not parse, so a damaged
/// row never grants a server.
pub(crate) async fn servers(pool: &PgPool, bot: i64) -> Result<Vec<Server>, Fault> {
    let registry = parsed(settings::get(pool, KEY).await?)?;
    Ok(registry
        .assigned(bot)
        .map(|server| Server {
            id: server.id,
            name: server.name,
            url: server.url,
        })
        .collect())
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
        Ok((registry, removed)) => {
            if let Some((id, generation)) = removed {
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

/// A removed server's ID and the generation of the OAuth grant removed
/// with it, if any.
type Removed = (String, Option<String>);

/// Applies `change` for `device` and stores the result with its
/// `settings_changed` event; returns the registry after it and, for a
/// removal, the removed server.
async fn apply(
    pool: &PgPool,
    device: i64,
    change: Change,
) -> Result<(McpServers, Option<Removed>), Fault> {
    let mut tx = pool.begin().await?;
    let mut removed = None;
    settings::lock_mcp(&mut tx).await?;
    let stored = settings::current(&mut tx, KEY).await?;
    let mut registry = parsed(stored.map(|(value, _)| value))?;
    match change {
        Change::Add { name, url, bot_ids } => {
            let name = settings::mcp_name(&name)?;
            endpoint(&url)?;
            let bot_ids = bots(&mut tx, bot_ids).await?;
            if registry
                .servers
                .iter()
                .any(|server| settings::same_mcp_name(&server.name, name))
            {
                return Err(Fault::Conflict);
            }
            if registry.servers.len() >= settings::MAX_MCP_SERVERS {
                return Err(Fault::Limited);
            }
            let id = fresh_id(&registry)?;
            registry.servers.push(McpServer {
                id,
                name: name.to_owned(),
                url,
                bot_ids,
            });
        }
        Change::Assign { id, bot_ids } => {
            let bot_ids = bots(&mut tx, bot_ids).await?;
            let server = registry
                .servers
                .iter_mut()
                .find(|server| server.id == id)
                .ok_or(Fault::Invalid)?;
            server.bot_ids = bot_ids;
        }
        Change::Remove { id } => {
            let index = registry
                .servers
                .iter()
                .position(|server| server.id == id)
                .ok_or(Fault::Invalid)?;
            registry.servers.remove(index);
            removed = Some(id);
        }
    }
    // The device row before the grant and flow rows, in the order of a
    // device revocation, and both before the event log that `put` locks.
    let removed = match removed {
        Some(id) => {
            oauth::active(&mut tx, device).await?;
            let generation = oauth::store::remove(&mut tx, &id).await?;
            Some((id, generation))
        }
        None => None,
    };
    let value = serde_json::to_value(&registry).map_err(|_| Fault::Unavailable)?;
    settings::put(&mut tx, device, KEY, &value, false).await?;
    tx.commit().await?;
    Ok((registry, removed))
}

/// Checks a new server's URL: at most
/// [`MAX_MCP_URL_BYTES`](settings::MAX_MCP_URL_BYTES) bytes, an endpoint
/// [`transport::validate`] allows, and not credential-shaped.
fn endpoint(url: &str) -> Result<(), Fault> {
    if url.len() > settings::MAX_MCP_URL_BYTES {
        return Err(Fault::Invalid);
    }
    transport::validate(url)?;
    guard::check(url)
}

/// `bot_ids` in ascending order, when `null` or at most
/// [`MAX_MCP_BOTS`](settings::MAX_MCP_BOTS) distinct IDs of existing bots
/// (bots are never deleted); `Invalid` otherwise.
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
    let found: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.bots WHERE id = ANY($1)")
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
