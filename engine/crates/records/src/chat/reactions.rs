//! Reactions in private one-to-one chats, stored as ordinary ordered deltas.

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;

use super::{branch, quote, tree};
use crate::auth::Kind;
use crate::events::{chat_reactions, reactions};
use crate::http;
use crate::services::Services;
use crate::{Fault, api, events};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    session_id: i64,
    cursor: i64,
    emoji: String,
    on: bool,
}

/// The paired `ChatReact` RPC. Authority comes from the acting RPC device,
/// never from a body field or a caller-selected account.
pub async fn post(State(state): State<Services>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let Asked {
        session_id,
        cursor,
        emoji,
        on,
    } = match api::read_json(request).await {
        Ok(asked) => asked,
        Err(response) => return response,
    };
    match react(&state, device, session_id, None, cursor, &emoji, on).await {
        Ok(()) => http::json(StatusCode::OK, r#"{"ok":true}"#),
        Err(fault) => http::fault(fault),
    }
}

/// Add or remove one actor/emoji pair on a visible message in this private
/// chat. `None` is the paired account; `Some(bot)` must be this chat's bot.
/// All devices of the account share one `user` actor. No-op retries allocate
/// no cursor, and no reaction starts a turn or unhides/unarchives a chat.
pub async fn react(
    state: &Services,
    device: i64,
    session: i64,
    bot: Option<i64>,
    cursor: i64,
    emoji: &str,
    on: bool,
) -> Result<(), Fault> {
    if session <= 0 || cursor <= 0 || !reactions::valid_emoji(emoji) {
        return Err(Fault::Invalid);
    }
    state.auth.check(device, Kind::Device).await?;
    let mut tx = state.pool.begin().await?;
    // Folder archive changes use the tree lock, then session rows, then the
    // log lock. Keep the same order as fork/rewind and ordinary tree writes.
    tree::lock(&mut tx).await?;
    let owner: i64 = sqlx::query_scalar(concat!(
        "SELECT s.bot_id FROM croffle.sessions s \
         WHERE s.id = $1 AND NOT s.archived AND cardinality(s.members) = 0 AND ",
        branch::own_chat!(),
        " AND NOT EXISTS (SELECT 1 FROM croffle.archived_chat_folders f \
                         WHERE f.id = s.folder_id) FOR SHARE OF s"
    ))
    .bind(session)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Invalid)?;
    if bot.is_some_and(|bot| bot != owner) {
        return Err(Fault::Forbidden);
    }
    // Hold revocation behind the mutation, rather than checking an unrelated
    // pooled snapshot after allocating the cursor.
    sqlx::query("SELECT id FROM croffle.devices WHERE id = $1 AND kind = 'device' FOR SHARE")
        .bind(device)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Fault::Unauthorized)?;
    events::lock(&mut tx).await?;
    // Reuse quote identity, including imports, uploads, streamed and split
    // replies. The held session row and log prevent a rewind, retirement or
    // streaming boundary from changing the target during these pooled reads.
    let cursor = quote::reaction_target(&state.pool, session, cursor).await?;
    let by = if bot.is_some() { "bot" } else { "user" };
    let mut states = chat_reactions::load(&mut *tx, &[session], &[cursor]).await?;
    let current = states.remove(&(session, cursor)).unwrap_or_default();
    let present = current
        .reactions
        .iter()
        .any(|reaction| reaction.emoji == emoji && reaction.by.iter().any(|actor| actor == by));
    if present == on {
        return Ok(());
    }
    if on {
        let actor_count = current
            .reactions
            .iter()
            .filter(|reaction| reaction.by.iter().any(|actor| actor == by))
            .count();
        let pairs: usize = current
            .reactions
            .iter()
            .map(|reaction| reaction.by.len())
            .sum();
        if actor_count >= reactions::PER_ACTOR
            || pairs >= croffle_proto::MAX_REACTORS
            || current.reactions.len() >= croffle_proto::MAX_POST_REACTIONS
                && !current
                    .reactions
                    .iter()
                    .any(|reaction| reaction.emoji == emoji)
        {
            return Err(Fault::Limited);
        }
    }
    let text = serde_json::to_string(&chat_reactions::Delta {
        of: cursor,
        emoji: emoji.to_owned(),
        on,
        by: by.to_owned(),
    })
    .map_err(|_| Fault::Unavailable)?;
    events::append_in(
        &mut tx,
        device,
        super::event("chat_react", owner, session, 0, &text),
    )
    .await?;
    tx.commit().await?;
    state.events.notify_of("chat_react");
    Ok(())
}
