//! Workspace-wide, default-off Vault use notices. This is not an audit filter.
//! Only uses made while enabled get a notice stamp; sent values never alert.
//! Actual reads may alert under the existing Important activity policy.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;

use crate::http::{self, AppState};
use crate::{Fault, api, settings};

pub(crate) const KEY: &str = settings::SECURITY_ALERTS;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Choice {
    enabled: bool,
}

/// Read fresh for every use and projection. Missing or malformed means off.
pub(crate) async fn enabled(db: impl PgExecutor<'_>) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce((SELECT value = 'true' FROM croffle.settings WHERE key = $1), false)",
    )
    .bind(KEY)
    .fetch_one(db)
    .await?)
}

pub(crate) async fn choice(state: &AppState) -> Result<Choice, Fault> {
    Ok(Choice {
        enabled: enabled(&state.pool).await?,
    })
}

/// Repeating a choice must not move its alert eligibility boundary.
pub(crate) async fn choose(state: &AppState, device: i64, choice: Choice) -> Result<Choice, Fault> {
    let mut tx = state.pool.begin().await?;
    settings::lock_writer(&mut tx, device).await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(KEY)
        .execute(&mut *tx)
        .await?;
    let changed = enabled(&mut *tx).await? != choice.enabled;
    if changed {
        settings::put(&mut tx, device, KEY, &choice.enabled.into(), false).await?;
        sqlx::query("UPDATE croffle.settings SET updated_at = clock_timestamp() WHERE key = $1")
            .bind(KEY)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    if changed {
        state.events.notify();
    }
    Ok(choice)
}

/// Active-device `GET /api/notifications/security`.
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

/// Active-device `POST /api/notifications/security`, `{"enabled":bool}`.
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
