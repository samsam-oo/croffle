//! Pairing-bound clicks and live alerts need no push registration.

use crate::db::PgPool;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};

use super::{Language, content, extras};
use crate::Fault;
use crate::api::{device, read_json, respond};
use crate::http::{self, AppState};

#[derive(Serialize, sqlx::FromRow)]
struct Binding {
    binding: String,
    #[serde(skip)]
    language: Language,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Preview {
    Cursor(String),
    Item(String),
}

async fn load(pool: &PgPool, device: i64) -> Result<Binding, Fault> {
    sqlx::query_as(
        "SELECT notification_binding AS binding, language FROM croffle.devices WHERE id = $1",
    )
    .bind(device)
    .fetch_optional(pool)
    .await?
    .ok_or(Fault::Unauthorized)
}

/// `GET /api/notifications/binding`.
pub(crate) async fn binding(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let device = match device(&state, &headers).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    match load(&state.pool, device).await {
        Ok(binding) => respond(StatusCode::OK, &binding),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/notifications/preview`. The live client skips replay and
/// requests a single event. Never take the pairing, text or kind from it.
pub(crate) async fn preview(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let preview = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let result = async {
        let Binding { binding, language } = load(&state.pool, device).await?;
        match preview {
            Preview::Cursor(cursor) => {
                if cursor.starts_with('0') || !cursor.bytes().all(|byte| byte.is_ascii_digit()) {
                    return Err(Fault::Invalid);
                }
                let cursor = cursor.parse().map_err(|_| Fault::Invalid)?;
                let source = content::subject(&state, cursor, true, device)
                    .await?
                    .ok_or(Fault::Invalid)?;
                source.alert(&state.pool, binding, language).await
            }
            Preview::Item(id) => {
                // A Mac with push gets these from the gateway even while
                // running: unlike a cursor, there is no WebSocket receipt. An
                // open phone app drops its pushes and shows them itself.
                if state
                    .notifications
                    .pushed_while_open(&state.pool, device)
                    .await?
                    || !extras::current(&state, device, &id).await?
                {
                    return Err(Fault::Invalid);
                }
                Ok(extras::alert(binding, language))
            }
        }
    };
    match result.await {
        Ok(alert) => respond(StatusCode::OK, &alert),
        Err(fault) => http::fault(fault),
    }
}
