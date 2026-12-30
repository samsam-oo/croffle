//! Device-only context controls for direct chats, a connected app's included.
//! A pin selects one AI account in this workspace, never a workspace or a
//! fallback. Without a pin, show the account of the most recently saved turn. Neither the provider
//! session ID nor any part of the conversation is returned. A `stale!` one
//! shows nothing and is not compacted.

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use crate::http::{self, AppState};
use crate::{Fault, api};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    session_id: i64,
    #[serde(default, deserialize_with = "crate::settings::present")]
    account_id: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    session_id: i64,
    auto_compact: bool,
    keep_warm: bool,
    /// Absent from a client that does not know it, which keeps the setting.
    #[serde(default, deserialize_with = "crate::settings::present")]
    recall: Option<bool>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Context {
    account_id: Option<i64>,
    used_tokens: Option<i64>,
    window_tokens: Option<i64>,
    compact_count: i32,
    compact_kind: Option<String>,
    compact_at_ms: Option<i64>,
    before_tokens: Option<i64>,
    can_compact: bool,
    auto_compact: bool,
    keep_warm: bool,
    recall: bool,
    #[serde(skip)]
    busy: bool,
    #[serde(skip)]
    pending: bool,
    #[sqlx(skip)]
    status: &'static str,
}

/// `POST /api/chat/context`.
pub(crate) async fn context(State(state): State<AppState>, request: Request) -> Response {
    handle(&state, request, false).await
}

/// `POST /api/chat/compact` admits a job, not a long-running HTTP request.
pub(crate) async fn compact(State(state): State<AppState>, request: Request) -> Response {
    handle(&state, request, true).await
}

async fn handle(state: &AppState, request: Request, start: bool) -> Response {
    if let Err(fault) = api::device(state, request.headers()).await {
        return http::fault(fault);
    }
    let selection = match api::read_json(request).await {
        Ok(selection) => selection,
        Err(response) => return response,
    };
    match snapshot(state, selection, start).await {
        Ok(context) => api::respond(StatusCode::OK, &context),
        Err(fault) => http::fault(fault),
    }
}

async fn snapshot(state: &AppState, selection: Selection, start: bool) -> Result<Context, Fault> {
    let Selection {
        session_id,
        account_id,
    } = selection;
    if account_id.is_some_and(|id| !(1..=croffle_proto::MAX_ACCOUNT_ID).contains(&id)) {
        return Err(Fault::Invalid);
    }
    // A valid account can be new to this chat. Keep the session and its bot's
    // settings in that case, but leave the measurements and account unset.
    let mut context: Context = sqlx::query_as(concat!(
        "SELECT a.account_id, a.used_tokens, a.window_tokens, \
                coalesce(a.compact_count, 0) AS compact_count, a.compact_kind, \
                floor(extract(epoch FROM a.compact_at) * 1000)::bigint AS compact_at_ms, \
                a.before_tokens, a.pending IS NOT NULL AS pending, \
                a.compact_turn IS DISTINCT FROM a.last_turn AS can_compact, \
                s.ai_turn IS NOT NULL OR (s.lease IS NOT NULL AND s.lease_expires >= now()) AS busy, \
                coalesce(p.auto_compact, true) AS auto_compact, \
                coalesce(p.keep_warm, true) AS keep_warm, \
                coalesce(p.recall, true) AS recall \
         FROM croffle.sessions s \
         LEFT JOIN croffle.chat_context_settings p ON p.bot_id = s.bot_id \
         LEFT JOIN LATERAL ( \
             SELECT account_id, used_tokens, window_tokens, compact_count, compact_kind, \
                    compact_at, before_tokens, pending, compact_turn, last_turn \
             FROM croffle.ai_sessions a \
             WHERE session_id = s.id AND last_turn IS NOT NULL \
               AND ($2::bigint IS NULL OR account_id = $2) AND NOT ",
        stale!("s"),
        " ORDER BY updated_at DESC, last_turn DESC LIMIT 1 \
         ) a ON true \
         WHERE ",
        direct_chat!(),
        " AND ($2 IS NULL OR EXISTS (SELECT 1 FROM croffle.ai_accounts WHERE id = $2))",
    ))
    .bind(session_id)
    .bind(account_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(Fault::Invalid)?;

    let jobs = &state.ai.compaction;
    context.status = match jobs.status(session_id, context.account_id) {
        // A manual compaction can itself hold the session lease and queue slot.
        Some("compacting") => "compacting",
        Some("busy") => "busy",
        _ if context.busy || state.chat.queued_or_running(session_id) => "busy",
        _ if context.pending => "ready",
        status => status.unwrap_or("idle"),
    };
    context.can_compact &= matches!(context.status, "idle" | "failed");
    if start {
        let account = context.account_id.ok_or(Fault::Conflict)?;
        if !context.can_compact {
            return Err(Fault::Conflict);
        }
        jobs.manual(&state.ai, &state.pool, &state.chat, session_id, account)
            .await?;
        context.status = "compacting";
        context.can_compact = false;
    }
    Ok(context)
}

/// `POST /api/chat/context/settings`. Derive the bot from the chat in the
/// write itself so the request cannot independently name another bot.
pub(crate) async fn settings(State(state): State<AppState>, request: Request) -> Response {
    if let Err(fault) = api::device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let body: Settings = match api::read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let bot = sqlx::query_scalar::<_, i64>(concat!(
        "INSERT INTO croffle.chat_context_settings AS p (bot_id, auto_compact, keep_warm, recall) \
         SELECT s.bot_id, $2, $3, coalesce($4, true) FROM croffle.sessions s WHERE ",
        direct_chat!(),
        " ON CONFLICT (workspace_id, bot_id) DO UPDATE SET auto_compact = EXCLUDED.auto_compact, \
                                             keep_warm = EXCLUDED.keep_warm, \
                                             recall = coalesce($4, p.recall) \
          RETURNING bot_id",
    ))
    .bind(body.session_id)
    .bind(body.auto_compact)
    .bind(body.keep_warm)
    .bind(body.recall)
    .fetch_optional(&state.pool)
    .await;
    match bot {
        Ok(Some(bot)) => {
            if !body.keep_warm {
                state.ai.warm.evict_bot(bot);
            }
            http::json(StatusCode::OK, r#"{"ok":true}"#)
        }
        Ok(None) => http::fault(Fault::Invalid),
        Err(error) => http::fault(error.into()),
    }
}
