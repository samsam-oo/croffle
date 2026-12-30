//! Account-wide automatic first-message titles and filing (default on).
//! The title helper is unchanged; filing matches saved titles locally, never
//! starts another model run, and never reorganizes any other chat.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;

use super::tree;
use crate::ai::tools::schedule;
use crate::http::{self, AppState};
use crate::{Fault, api, settings};

pub(crate) const KEY: &str = "chats.auto_organize";

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Choice {
    enabled: bool,
}

/// Missing means on; a malformed stored value never enables a helper.
pub(crate) async fn enabled(db: impl PgExecutor<'_>) -> Result<bool, Fault> {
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
pub(crate) async fn pending(db: impl PgExecutor<'_>, user: i64) -> Result<bool, Fault> {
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

pub(crate) async fn choice(state: &AppState) -> Result<Choice, Fault> {
    Ok(Choice {
        enabled: enabled(&state.pool).await?,
    })
}

pub(crate) async fn choose(state: &AppState, device: i64, choice: Choice) -> Result<Choice, Fault> {
    let mut tx = state.pool.begin().await?;
    // Serialize with a helper's final title-and-filing transaction.
    tree::lock(&mut tx).await?;
    schedule::lock_devices(&mut tx, &[device]).await?;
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

pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let read = async {
        api::device(&state, &headers).await?;
        choice(&state).await
    };
    match read.await {
        Ok(choice) => api::respond(StatusCode::OK, &choice),
        Err(fault) => http::fault(fault),
    }
}

pub(crate) async fn post(State(state): State<AppState>, request: Request) -> Response {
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
