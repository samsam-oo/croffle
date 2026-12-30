//! Settings → Connections → Channels: the managed channel connections. The
//! records and sealed secrets are [`registry`]'s, the trigger rules
//! [`policy`]'s, and the live status [`runtime`]'s.
//!
//! - `GET /api/channels` answers `{"enabled":bool,
//!   "connections":[{"id":"…","revision":n,"sponsor":n,"identity":"…",
//!   "config":{…},"status":"connecting"|"connected"|"disconnected"|
//!   "disabled"|"error"}]}`. `enabled` is whether secrets can be sealed
//!   ([`registry::enabled`]).
//! - `POST /api/channels` (JSON of at most [`MAX_CHANNELS_BYTES`]) takes one
//!   of:
//!   - `{"op":"save","id"?:"…","revision"?:n,"config":{…},"secrets"?:{…}}`:
//!     adds a connection, or with `id` and its current `revision` changes
//!     one, whose stored secrets stay unless new ones are sent;
//!   - `{"op":"remove","id":"…","revision":n}`; these two answer what `GET`
//!     does, after the change;
//!   - `{"op":"test","id":"…","revision":n,"message":{…}}`: what the stored
//!     rules of an enabled connection decide for a message. Nothing is sent
//!     or stored.
//!
//! Both routes need `Authorization: Bearer <key>` of an active device.
//! Secrets are never answered or logged. `conflict` is a revision that is
//! no longer the current one, or a name or platform bot another connection
//! has ([`registry::save`]). A secret the platform refuses is `invalid`,
//! never `unauthorized`, which only ever means the device key.

use crate::db::PgPool;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use super::policy::{self, Decision, Incoming};
use super::registry::{self, Config, Connection, Secrets};
use super::runtime;
use crate::Fault;
use crate::api::{device, read_json_within, respond};
use crate::http::{self, AppState, MAX_CHANNELS_BYTES};

#[derive(Serialize)]
struct Overview {
    enabled: bool,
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
        config: Box<serde_json::Value>,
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
        overview(&state).await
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
    let op: Op = match read_json_within(Request::from_parts(parts, body), MAX_CHANNELS_BYTES).await
    {
        Ok(op) => op,
        Err(response) => return response,
    };
    // On its own task, so a dropped request never leaves a change half done.
    let applied = tokio::spawn(async move { apply(&state, device, op).await }).await;
    applied
        .unwrap_or(Err(Fault::Unavailable))
        .unwrap_or_else(http::fault)
}

async fn apply(state: &AppState, device: i64, op: Op) -> Result<Response, Fault> {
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
            let config = save_config(*config, id.is_none() && revision.is_none())?;
            registry::save(pool, device, id.as_deref(), revision, config, secrets)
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
    Ok(respond(StatusCode::OK, &overview(state).await?))
}

fn save_config(mut config: serde_json::Value, create: bool) -> Result<Config, Fault> {
    if create {
        registry::open_answer_defaults(&mut config);
    }
    serde_json::from_value(config).map_err(|_| Fault::Invalid)
}

/// Only the `test` request of [`post`], which changes nothing.
pub(crate) async fn test(pool: &PgPool, body: serde_json::Value) -> Result<impl Serialize, Fault> {
    let Ok(Op::Test {
        id,
        revision,
        message,
    }) = serde_json::from_value(body)
    else {
        return Err(Fault::Invalid);
    };
    preview(pool, &id, revision, &message).await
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

/// What [`get`] answers.
pub(crate) async fn overview(state: &AppState) -> Result<impl Serialize, Fault> {
    let connections = registry::list(&state.pool)
        .await?
        .into_iter()
        .map(|connection| Listed {
            status: runtime::status(state, &connection.id),
            connection,
        })
        .collect();
    Ok(Overview {
        enabled: registry::enabled(),
        connections,
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_chat_configs_get_missing_open_defaults() {
        let sparse = serde_json::json!({"provider": "discord"});
        let created = save_config(sparse.clone(), true).expect("valid new config");
        assert!(created.rules.memory && created.rules.user_profile);
        assert_eq!(created.rules.memory_scope, "all");
        assert!(created.rules.memory_in_rooms);
        assert_eq!(created.rules.context, 40);
        assert_eq!(created.rules.retention, 2_592_000);
        assert!(
            created.rules.read_bots
                && created.rules.read_webhooks
                && created.rules.read_edits
                && created.rules.live_updates
                && created.rules.platform_history
                && created.rules.app_tools
        );

        let owned = serde_json::json!({"provider": "slack", "owner": 3});
        let created = save_config(owned.clone(), true).expect("valid new config");
        let [grant] = created.grants.as_slice() else {
            panic!("only the answering bot gets a grant");
        };
        assert_eq!(grant.bot, 3);
        assert!(grant.send && grant.react && grant.history);
        assert_eq!((created.rate, created.user_rate), (0, 0));
        let changed = save_config(owned, false).expect("valid saved config");
        assert!(changed.grants.is_empty(), "a stored one is not opened");

        let updated = save_config(sparse, false).expect("valid saved config");
        assert!(!updated.rules.memory && !updated.rules.user_profile);
        assert_eq!(updated.rules.memory_scope, "listed");
        assert!(!updated.rules.memory_in_rooms);
        assert_eq!(updated.rules.context, 10);
        assert_eq!(updated.rules.retention, 0);
    }

    #[test]
    fn explicit_opt_outs_restricted_scopes_and_webhooks_stay_closed() {
        let opted_out = save_config(
            serde_json::json!({
                "provider": "slack",
                "rules": {
                    "memory": false, "user_profile": false, "memory_in_rooms": false,
                    "context": 0, "retention": 0, "read_bots": false,
                    "read_webhooks": false, "read_edits": false, "live_updates": false,
                    "platform_history": false, "app_tools": false
                }
            }),
            true,
        )
        .expect("valid config");
        assert!(!opted_out.rules.memory && !opted_out.rules.user_profile);
        assert!(!opted_out.rules.memory_in_rooms);
        assert_eq!(opted_out.rules.context, 0);
        assert_eq!(opted_out.rules.retention, 0);
        assert!(!opted_out.rules.read_webhooks && !opted_out.rules.platform_history);
        assert!(!opted_out.rules.app_tools);

        let restricted = save_config(
            serde_json::json!({"provider": "discord", "rules": {"memory_scope": "selected"}}),
            true,
        )
        .expect("valid restricted scope");
        assert_eq!(restricted.rules.memory_scope, "selected");
        assert!(!restricted.rules.memory_in_rooms);

        let webhook =
            save_config(serde_json::json!({"provider": "incoming"}), true).expect("valid webhook");
        assert!(!webhook.rules.memory && !webhook.rules.user_profile);
        assert!(!webhook.rules.read_webhooks && !webhook.rules.platform_history);
        assert!(!webhook.rules.app_tools);
        assert_eq!(webhook.rules.context, 10);
    }
}
