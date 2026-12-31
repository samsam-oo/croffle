//! Hidden chats: private chats that go on out of the chat list
//! (`sessions.hidden`, migration 0162).
//!
//! Hiding is about noise, not about secrecy. A hidden chat works like any
//! other. It is left out of the chat list, the unread counts, the replies in
//! the Inbox and their alerts, and gets no notices from other chats. Settings
//! lists it, search finds it, and `chats[].hidden` of `GET /api/chat/tree`
//! marks it. What needs the user is never held back: approvals, questions,
//! reminders (a `check_back` and its reply, unlike a scheduled prompt) and
//! every failed turn, one of work between bots too, stay in the Inbox and
//! alert as in any chat.
//!
//! A device hides and shows a chat with `{"op":"hide"}` (module `tree`). A
//! chat may also start hidden: the one of a connected app
//! ([`tree::connected_session`]), and the one in which a bot does the work of
//! another ([`tree::work_chat`]). Who starts it may choose; without a choice
//! [`by_default`] decides, off until a device turns it on. After that only a
//! device changes it. A message the user writes there shows the chat again
//! ([`show`]); one of an app or a bot, an answered card, and a schedule that
//! runs do not.
//!
//! - `GET /api/chat/hidden` answers `{"by_default":bool}`;
//! - `POST /api/chat/hidden` `{"by_default":bool}` changes it for the account
//!   and answers the same. Every device sees the `settings_changed` event of
//!   [`KEY`].
//!
//! Both need `Authorization: Bearer <key>` of an active device.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use sqlx::{PgExecutor, Postgres, Transaction};

use super::tree;
use crate::http::{self, AppState};
use crate::{Fault, api, events, settings};

/// Settings key of [`Choice::by_default`].
pub(crate) const KEY: &str = settings::HIDDEN_CHATS;

/// What the account chose for chats that apps and bots start.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Choice {
    /// Whether they start hidden when who starts them says nothing.
    by_default: bool,
}

/// The stored [`Choice::by_default`]; `false` before any device chose.
pub(crate) async fn by_default(db: impl PgExecutor<'_>) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce((SELECT value = 'true' FROM croffle.settings WHERE key = $1), false)",
    )
    .bind(KEY)
    .fetch_one(db)
    .await?)
}

/// What [`get`] answers.
pub(crate) async fn choice(state: &AppState) -> Result<Choice, Fault> {
    Ok(Choice {
        by_default: by_default(&state.pool).await?,
    })
}

/// Stores `choice` for `device`; answers it.
pub(crate) async fn choose(state: &AppState, device: i64, choice: Choice) -> Result<Choice, Fault> {
    let mut tx = state.pool.begin().await?;
    settings::put(&mut tx, device, KEY, &choice.by_default.into(), false).await?;
    tx.commit().await?;
    state.events.notify();
    Ok(choice)
}

/// Like the change a device makes, out of an archived folder to the root.
const SHOW: &str = "\
    UPDATE croffle.sessions s SET hidden = false, \
        folder_id = CASE WHEN NOT EXISTS ( \
            SELECT 1 FROM croffle.archived_chat_folders f WHERE f.id = s.folder_id \
        ) THEN s.folder_id END \
    WHERE s.id = $1 AND s.hidden";

/// Shows chat `session` again when it is hidden, with the `chat_tree` event
/// stored as `device`. Takes no tree lock, like [`tree::set_auto_title`]. The
/// caller appends no event before this and notifies after its commit.
pub(super) async fn show(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    device: i64,
) -> Result<(), Fault> {
    let shown = sqlx::query(SHOW)
        .bind(session)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    if shown > 0 {
        events::append_in(tx, device, tree::notice()).await?;
    }
    Ok(())
}

/// `GET /api/chat/hidden`.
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

/// `POST /api/chat/hidden`.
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
