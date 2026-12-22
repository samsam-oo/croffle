//! Settings → Connections → Channels: the managed channel connections. The
//! records and sealed secrets are [`registry`]'s, the trigger rules
//! [`policy`]'s, and the live status [`runtime`]'s.
//!
//! - `GET /api/channels` answers `{"enabled":bool,"secure":bool,
//!   "connections":[{"id":"…","revision":n,"sponsor":n,"identity":"…",
//!   "config":{…},"status":"connecting"|"connected"|"disconnected"|
//!   "disabled"|"error"}]}`. `enabled` is whether secrets can be sealed
//!   ([`registry::enabled`]); `secure` whether this origin may be sent one:
//!   HTTPS or loopback, as for integrations ([`secure`]).
//! - `POST /api/channels` (JSON of at most [`MAX_CHANNELS_BYTES`]) takes one
//!   of:
//!   - `{"op":"save","id"?:"…","revision"?:n,"config":{…},"secrets"?:{…}}`:
//!     adds a connection, or with `id` and its current `revision` changes
//!     one, whose stored secrets stay unless new ones are sent;
//!   - `{"op":"remove","id":"…","revision":n}`; both answer what `GET`
//!     does, after the change;
//!   - `{"op":"test","id":"…","revision":n,"message":{…}}`: what the stored
//!     rules of an enabled connection decide for a message. Nothing is sent
//!     or stored.
//!
//! Both routes need `Authorization: Bearer <key>` of an active device.
//! Secrets are `forbidden` unless `secure`, and never answered or logged.
//! `conflict` is a revision that is no longer the current one, or a name or
//! platform bot another connection has ([`registry::save`]). A secret the
//! platform refuses is `invalid`, never `unauthorized`, which only ever
//! means the device key.

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use super::policy::{self, Decision, Incoming};
use super::registry::{self, Config, Connection, Secrets};
use super::runtime;
use crate::Fault;
use crate::api::{device, read_json_within, respond};
use crate::http::{self, AppState, MAX_CHANNELS_BYTES};
use crate::integrations::api::secure;

#[derive(Serialize)]
struct Overview {
    enabled: bool,
    secure: bool,
    connections: Vec<Listed>,
}

#[derive(Serialize)]
struct Listed {
    #[serde(flatten)]
    connection: Connection,
    status: String,
}

/// One request of `POST /api/channels`. Not `Debug`: it may hold secrets.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Op {
    Save {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        revision: Option<i64>,
        config: Box<Config>,
        #[serde(default)]
        secrets: Option<Secrets>,
    },
    Remove {
        id: String,
        revision: i64,
    },
    Test {
        id: String,
        revision: i64,
        message: Incoming,
    },
}

/// `GET /api/channels`.
pub(crate) async fn get(State(state): State<AppState>, request: Request) -> Response {
    // Only the parts: the body is not `Sync`, so no reference to the
    // request may live across an `await`.
    let (parts, _) = request.into_parts();
    let read = async {
        device(&state, &parts.headers).await?;
        overview(&state, secure(&parts)).await
    };
    match read.await {
        Ok(overview) => respond(StatusCode::OK, &overview),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/channels`.
pub(crate) async fn post(State(state): State<AppState>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let device = match device(&state, &parts.headers).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let secure = secure(&parts);
    let op: Op = match read_json_within(Request::from_parts(parts, body), MAX_CHANNELS_BYTES).await
    {
        Ok(op) => op,
        Err(response) => return response,
    };
    // On its own task, so a dropped request never leaves a change half done.
    let applied = tokio::spawn(async move { apply(&state, device, secure, op).await }).await;
    applied
        .unwrap_or(Err(Fault::Unavailable))
        .unwrap_or_else(http::fault)
}

async fn apply(state: &AppState, device: i64, secure: bool, op: Op) -> Result<Response, Fault> {
    let pool = &state.pool;
    match op {
        Op::Test {
            id,
            revision,
            message,
        } => {
            let decision = preview(pool, &id, revision, &message).await?;
            return Ok(respond(StatusCode::OK, &decision));
        }
        Op::Save {
            id,
            revision,
            config,
            secrets,
        } => {
            let entered = secrets.is_some();
            if entered && !secure {
                return Err(Fault::Forbidden);
            }
            registry::save(pool, device, id.as_deref(), revision, *config, secrets)
                .await
                .map_err(|fault| match fault {
                    // The device was just verified: the platform refused.
                    Fault::Unauthorized if entered => Fault::Invalid,
                    fault => fault,
                })?;
        }
        Op::Remove { id, revision } => registry::remove(pool, device, &id, revision).await?,
    }
    state.events.notify();
    Ok(respond(StatusCode::OK, &overview(state, secure).await?))
}

/// What connection `id` at `revision` does with `message`, without sending
/// or storing anything.
async fn preview(
    pool: &PgPool,
    id: &str,
    revision: i64,
    message: &Incoming,
) -> Result<Decision, Fault> {
    let connection = registry::get(pool, id).await?;
    if connection.revision != revision {
        return Err(Fault::Conflict);
    }
    registry::current(pool, &connection).await?;
    policy::decide(pool, &connection, message, true).await
}

async fn overview(state: &AppState, secure: bool) -> Result<Overview, Fault> {
    let connections = registry::list(&state.pool)
        .await?
        .into_iter()
        .map(|connection| Listed {
            status: runtime::status(&connection.id),
            connection,
        })
        .collect();
    Ok(Overview {
        enabled: registry::enabled(),
        secure,
        connections,
    })
}
