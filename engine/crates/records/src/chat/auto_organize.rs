//! Account-wide automatic first-message titles and filing (default on).
//! The same title helper may file related eligible chats into an existing
//! folder or a new root. It never sorts; every move has a separate undo.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;

use super::tree;
use crate::auth::lock_devices;
use crate::http;
use crate::services::Services;
use crate::{Fault, api, settings};

pub const KEY: &str = settings::AUTO_ORGANIZE;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    enabled: bool,
}

/// Missing means on; a malformed stored value never enables a helper.
pub async fn enabled(db: impl PgExecutor<'_>) -> Result<bool, Fault> {
    let value: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM croffle.settings WHERE key = $1")
            .bind(KEY)
            .fetch_optional(db)
            .await?;
    effective(value)
}

fn effective(value: Option<serde_json::Value>) -> Result<bool, Fault> {
    match value {
        None => Ok(true),
        Some(serde_json::Value::Bool(enabled)) => Ok(enabled),
        Some(_) => Err(Fault::Unavailable),
    }
}

/// Read the choice and any change since the opening in one snapshot.
/// Check again under the tree lock after the helper answers.
pub async fn pending(db: impl PgExecutor<'_>, user: i64) -> Result<bool, Fault> {
    let (value, unchanged): (Option<serde_json::Value>, bool) = sqlx::query_as(
        "SELECT (SELECT value FROM croffle.settings WHERE key = $1), \
            NOT EXISTS (SELECT 1 FROM croffle.events WHERE cursor > $2 \
                AND kind = 'settings_changed' AND text = $1)",
    )
    .bind(KEY)
    .bind(user)
    .fetch_one(db)
    .await?;
    Ok(effective(value)? && unchanged)
}

pub async fn choice(state: &Services) -> Result<Choice, Fault> {
    Ok(Choice {
        enabled: enabled(&state.pool).await?,
    })
}

pub async fn choose(state: &Services, device: i64, choice: Choice) -> Result<Choice, Fault> {
    let mut tx = state.pool.begin().await?;
    // Serialize with a helper's final title-and-filing transaction.
    tree::lock(&mut tx).await?;
    lock_devices(&mut tx, &[device]).await?;
    let changed = enabled(&mut *tx).await? != choice.enabled;
    if changed {
        settings::put(&mut tx, device, KEY, &choice.enabled.into(), false).await?;
    }
    tx.commit().await?;
    if changed {
        state.events.notify();
    }
    Ok(choice)
}

pub async fn get(State(state): State<Services>, headers: HeaderMap) -> Response {
    let read = async {
        api::device(&state, &headers).await?;
        choice(&state).await
    };
    match read.await {
        Ok(choice) => api::respond(StatusCode::OK, &choice),
        Err(fault) => http::fault(fault),
    }
}

pub async fn post(State(state): State<Services>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let choice = match api::read_json(request).await {
        Ok(choice) => choice,
        Err(response) => return response,
    };
    match choose(&state, device, choice).await {
        Ok(choice) => api::respond(StatusCode::OK, &choice),
        Err(fault) => http::fault(fault),
    }
}
