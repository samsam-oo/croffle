//! Private-chat reaction deltas and the state attached to their target events.
//!
//! The ordinary event log is the only store. Reads select the latest delta of
//! each actor/emoji pair, including removals so an empty snapshot still has a
//! version. Rewinds hide deltas with their targets; forks remap those targets.

use std::collections::HashMap;

use croffle_proto::v1;
use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;

use super::reactions;
use crate::Fault;
use crate::db::PgPool;

/// A `chat_react` event's text. `by` is an account role, never a device ID.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Delta {
    pub of: i64,
    pub emoji: String,
    pub on: bool,
    pub by: String,
}

/// The latest pair deltas of the requested `(session, target)`s. The partial
/// expression index in migration 0207 bounds each target's scan separately.
const LATEST: &str = "\
    SELECT q.session_id, d.cursor, d.text \
    FROM unnest($1::bigint[], $2::bigint[]) AS q (session_id, target) \
    CROSS JOIN LATERAL ( \
        SELECT DISTINCT ON (e.text::jsonb->>'emoji', e.text::jsonb->>'by') \
            e.cursor, e.text \
        FROM croffle.events e \
        WHERE e.session_id = q.session_id AND e.kind = 'chat_react' \
            AND CASE WHEN e.kind = 'chat_react' THEN (e.text::jsonb->>'of')::bigint END = q.target \
        ORDER BY e.text::jsonb->>'emoji', e.text::jsonb->>'by', e.cursor DESC \
    ) d ORDER BY d.cursor";

/// Current state for exactly these target cursors, in their own sessions.
/// No state is returned for a target that never had a delta.
pub async fn load<'e>(
    db: impl PgExecutor<'e>,
    sessions: &[i64],
    cursors: &[i64],
) -> Result<HashMap<(i64, i64), v1::ChatReactions>, Fault> {
    if cursors.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(i64, i64, String)> = sqlx::query_as(LATEST)
        .bind(sessions)
        .bind(cursors)
        .fetch_all(db)
        .await?;
    let mut states: HashMap<(i64, i64), v1::ChatReactions> = HashMap::new();
    for (session, cursor, text) in rows {
        let delta: Delta = serde_json::from_str(&text).map_err(|_| Fault::Unavailable)?;
        let state = states.entry((session, delta.of)).or_default();
        state.changed = cursor;
        reactions::apply(&mut state.reactions, delta.emoji, delta.by, delta.on);
    }
    Ok(states)
}

/// Whether a cursor's event can name a private message, as `chat::quote`
/// resolves it. Parts and endings can name a split reply too.
pub fn target(kind: &str) -> bool {
    matches!(
        kind,
        "user"
            | "assistant_images"
            | "import_user"
            | "import_assistant"
            | "ai_started"
            | "ai_boundary"
            | "ai_delta"
            | "ai_steered"
            | "ai_fallback"
            | "assistant_part"
            | "assistant"
            | "ai_cancelled"
            | "ai_failed"
    )
}

/// Attach the same projection to history, snapshots and replay. Room posts
/// have their own projection and are never private reaction targets.
pub async fn revise(pool: &PgPool, events: &mut [v1::Event]) -> Result<(), Fault> {
    let eligible =
        |event: &&v1::Event| event.post.is_none() && event.session_id > 0 && target(&event.kind);
    let sessions: Vec<_> = events
        .iter()
        .filter(eligible)
        .map(|e| e.session_id)
        .collect();
    let cursors: Vec<_> = events.iter().filter(eligible).map(|e| e.cursor).collect();
    let mut states = load(pool, &sessions, &cursors).await?;
    for event in events {
        event.chat_reactions = states.remove(&(event.session_id, event.cursor));
    }
    Ok(())
}
