//! Taking messages back: a chat goes on from before one of its messages.
//!
//! - `POST /api/chat/rewind` `{"session_id":n,"cursor":n,"seen":n}` takes back
//!   the message whose `user` event is at `cursor` and everything that came of
//!   it and after it, and answers `{"id":n,"images":[{"id":"…"}],"files":[{
//!   "id":"…","name":"…","type":"…","bytes":n,"truncated":bool}]}`: the
//!   cursor of the `chat_rewound` event, and the pictures and files of that
//!   message as new uploads of this device (modules `images` and `files`), to
//!   be sent again. A reply that still runs is stopped first. `seen` is the
//!   newest event the device has: `conflict` when someone wrote in the chat
//!   after it, so that nobody takes back what they never saw. `conflict` too
//!   for a message already taken back and a chat that is not free within
//!   [`STOP_WAIT`]; `invalid` for anything that is no such message, and for a
//!   chat of a channel or a connected app.
//! - `POST /api/chat/rewind/undo` `{"session_id":n,"id":n}` brings back what
//!   the `chat_rewound` event `id` took back and answers `{"ok":true}`;
//!   `conflict` unless it is the chat's latest one and nothing came after it.
//!
//! Editing a message is a rewind to it and then sending the new text.
//!
//! # What happens to the log
//!
//! Nothing is deleted. The event says from where and how many messages were
//! taken back (`<cursor>:<count>`), and the events that go with them (module
//! `branch`) are marked with it (`croffle.event_records.hidden_by`), which
//! takes them out of `croffle.events` and so out of everything that reads it.
//! A reply that had taken the message in ends where it did: the rest goes, and
//! a copy of its ending with the text up to there takes its place.
//!
//! # What stays
//!
//! Only the conversation goes back. Files, sent messages, schedules, notes of
//! the chat and what the bot learned stay. Background commands and work handed
//! to other bots go on, but while the messages that began them are taken back
//! their end starts no turn here (modules `job` and `handoff`). The app still
//! shows and stops the commands, and the user sees how they ended. Messages that
//! waited behind are dropped with the rest. A question card or approval that
//! was open is closed, for good.
//!
//! # What the bot remembers
//!
//! A provider session that saw the messages is not resumed: the next turn
//! starts a new one with what is left (`sessions.rewound`, module
//! `ai::compact`). Undone, the old one fits again.

use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use tokio::time;

use super::branch::{self, Log, Until, own_chat};
use super::{CANCEL_POLL, Chat, Lease, close_open, event};
use crate::ai::{compact, tools};
use crate::http::{self, AppState};
use crate::{Fault, api, events, files, images};

/// Longest wait for a running reply to stop.
pub(crate) const STOP_WAIT: Duration = Duration::from_secs(15);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    session_id: i64,
    cursor: i64,
    seen: i64,
}

#[derive(Serialize)]
struct Upload {
    id: String,
}

/// What `POST /api/chat/rewind` answers.
#[derive(Serialize)]
struct Rewound {
    id: i64,
    images: Vec<Upload>,
    files: Vec<files::Restaged>,
}

/// `POST /api/chat/rewind`.
pub(crate) async fn post(State(state): State<AppState>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let asked: Asked = match api::read_json(request).await {
        Ok(asked) => asked,
        Err(response) => return response,
    };
    match state.chat.rewind(device, &asked).await {
        Ok(rewound) => api::respond(StatusCode::OK, &rewound),
        Err(fault) => http::fault(fault),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Undo {
    session_id: i64,
    id: i64,
}

/// `POST /api/chat/rewind/undo`.
pub(crate) async fn undo(State(state): State<AppState>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let Undo { session_id, id } = match api::read_json(request).await {
        Ok(undo) => undo,
        Err(response) => return response,
    };
    match state.chat.restore(device, session_id, id).await {
        Ok(()) => http::json(StatusCode::OK, r#"{"ok":true}"#),
        Err(fault) => http::fault(fault),
    }
}

impl Chat {
    async fn rewind(&self, device: i64, asked: &Asked) -> Result<Rewound, Fault> {
        let &Asked {
            session_id: session,
            cursor,
            seen,
        } = asked;
        if session <= 0 || cursor <= 0 || seen < 0 {
            return Err(Fault::Invalid);
        }
        self.active(device).await?;
        branch::check(&self.pool, session).await?;
        // Nothing stops for a request that would be refused.
        self.takeable(session, cursor, seen).await?;
        let _pass = self.drain.interactive()?;
        // Right behind what runs: the messages that wait go on only
        // afterwards, those taken back not at all.
        let mut ticket = self.queue.cut_in(session);
        let stopped = async {
            let mut poll = time::interval(CANCEL_POLL);
            loop {
                tokio::select! {
                    biased;
                    () = ticket.after_turn() => return Ok::<_, Fault>(()),
                    _ = poll.tick() => {
                        sqlx::query(
                            "UPDATE croffle.sessions SET cancel_requested = true \
                             WHERE id = $1 AND ai_turn IS NOT NULL AND NOT cancel_requested",
                        )
                        .bind(session)
                        .execute(&self.pool)
                        .await?;
                    }
                }
            }
        };
        time::timeout(STOP_WAIT, stopped)
            .await
            .map_err(|_| Fault::Conflict)??;
        let (_, slot) = ticket.into_parts();
        let lease = Lease::acquire(&self.pool, session, Some(slot)).await?;
        let rewound = self.take_back(device, asked).await;
        lease.release().await;
        rewound
    }

    /// Whether the message at `cursor` of `session` can be taken back by
    /// someone who saw the log up to `seen`.
    async fn takeable(&self, session: i64, cursor: i64, seen: i64) -> Result<(), Fault> {
        let mut tx = self.pool.begin().await?;
        takeable(&mut tx, session, cursor, seen).await
    }

    /// Does it, under the chat's lease, while no turn of it runs.
    async fn take_back(&self, device: i64, asked: &Asked) -> Result<Rewound, Fault> {
        let &Asked {
            session_id: session,
            cursor,
            seen,
        } = asked;
        let mut tx = self.pool.begin().await?;
        let bot: i64 = sqlx::query_scalar(concat!(
            "SELECT s.bot_id FROM croffle.sessions s WHERE s.id = $1 AND ",
            own_chat!(),
            " FOR UPDATE OF s"
        ))
        .bind(session)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Fault::Invalid)?;
        // A turn whose run is gone has not ended yet.
        close_open(&mut tx, session).await?;
        tools::expire_typed(&mut tx, session, cursor).await?;
        images::hold_device(&mut tx, device).await?;
        events::lock(&mut tx).await?;
        takeable(&mut tx, session, cursor, seen).await?;

        let log = Log::around(&mut tx, session, cursor).await?;
        let kept = log.kept(Until::Before(cursor));
        let mut hidden = Vec::new();
        let mut messages = 0;
        // The turn whose words were counted last.
        let mut counted = 0;
        for (at, (entry, stays)) in log.entries.iter().zip(&kept.entries).enumerate() {
            // Older ones were loaded only for their turns.
            if *stays || entry.cursor < cursor || entry.kind == "chat_react" {
                continue;
            }
            hidden.push(entry.cursor);
            if entry.kind == "user" {
                messages += 1;
            } else if (entry.kind == "assistant_images"
                || entry.worded
                    && matches!(
                        entry.kind.as_str(),
                        "ai_delta" | "assistant_part" | "assistant"
                    ))
                && let Some(turn) = log.turn(at)
                && turn.start > counted
                && !kept_partly(&kept.cuts, turn.start)
            {
                counted = turn.start;
                messages += 1;
            }
        }
        // A reaction goes with its message, not with when someone clicked.
        // Keep later reactions to earlier messages; hide every delta whose
        // target goes away so undo restores precisely the same state.
        let deltas: Vec<i64> = sqlx::query_scalar(
            "SELECT cursor FROM croffle.events WHERE session_id = $1 AND kind = 'chat_react' \
             AND CASE WHEN kind = 'chat_react' THEN (text::jsonb->>'of')::bigint END = ANY ($2)",
        )
        .bind(session)
        .bind(&hidden)
        .fetch_all(&mut *tx)
        .await?;
        hidden.extend(deltas);
        // The oldest reply that loses something: a summary up to it is wrong.
        let from = kept.cuts.iter().map(|cut| cut.turn).min();
        let mut endings = Vec::with_capacity(kept.cuts.len());
        for cut in &kept.cuts {
            endings.push((cut.ending, branch::ending(&mut tx, session, cut).await?));
        }
        tools::asking::dismiss(&mut tx, device, session).await?;
        sqlx::query(
            "UPDATE croffle.asking SET answers = NULL, prior_calls = '' WHERE session_id = $1 \
                     AND resume_turn IS NULL AND answers IS NOT NULL \
                     AND (turn = ANY($2) OR answer_cursor = ANY($2))",
        )
        .bind(session)
        .bind(&hidden)
        .execute(&mut *tx)
        .await?;
        let text = format!("{cursor}:{messages}");
        let rewound = event("chat_rewound", bot, session, 0, &text);
        let id = events::append_in(&mut tx, device, rewound).await?.cursor;
        sqlx::query(
            "UPDATE croffle.event_records SET hidden_by = $1, restart_steering = false, \
             restart_state = CASE WHEN restart_state IN ('queued','pending','notice') \
                 THEN 'done' ELSE restart_state END WHERE cursor = ANY ($2)",
        )
        .bind(id)
        .bind(&hidden)
        .execute(&mut *tx)
        .await?;
        for (origin, parts) in endings {
            branch::close(&mut tx, session, origin, parts).await?;
        }
        sqlx::query("UPDATE croffle.sessions SET rewound = $2 WHERE id = $1")
            .bind(session)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        compact::rewound(&mut tx, session, from.unwrap_or(cursor)).await?;
        let images = images::restage(&mut tx, device, cursor).await?;
        let files = files::restage(&mut tx, device, cursor).await?;
        self.commit(tx).await?;
        Ok(Rewound {
            id,
            images: images.into_iter().map(|id| Upload { id }).collect(),
            files,
        })
    }

    async fn restore(&self, device: i64, session: i64, id: i64) -> Result<(), Fault> {
        if session <= 0 || id <= 0 {
            return Err(Fault::Invalid);
        }
        self.active(device).await?;
        branch::check(&self.pool, session).await?;
        let mut tx = self.pool.begin().await?;
        let (bot, latest): (i64, i64) =
            sqlx::query_as("SELECT bot_id, rewound FROM croffle.sessions WHERE id = $1 FOR UPDATE")
                .bind(session)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(Fault::Invalid)?;
        events::lock(&mut tx).await?;
        // Nobody says anything as a reply is cut or a command goes on.
        let since: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM croffle.events \
             WHERE session_id = $1 AND cursor > $2 AND origin = 0 \
               AND kind NOT IN ('chat_rewound', 'chat_restored', 'job_state'))",
        )
        .bind(session)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if latest != id || since {
            return Err(Fault::Conflict);
        }
        let restored = event("chat_restored", bot, session, 0, &id.to_string());
        let restored = events::append_in(&mut tx, device, restored).await?.cursor;
        // The whole reply comes back in place of the one that was cut.
        sqlx::query(
            "UPDATE croffle.event_records SET hidden_by = $3 \
             WHERE session_id = $1 AND cursor > $2 AND origin > 0 AND hidden_by = 0",
        )
        .bind(session)
        .bind(id)
        .bind(restored)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE croffle.event_records SET hidden_by = 0 WHERE hidden_by = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        // The one before it, if any, holds again.
        sqlx::query(
            "UPDATE croffle.sessions SET rewound = coalesce(( \
                 SELECT max(r.cursor) FROM croffle.event_records r \
                 WHERE r.session_id = $1 AND r.kind = 'chat_rewound' AND r.cursor < $2 \
                   AND EXISTS (SELECT 1 FROM croffle.event_records h \
                               WHERE h.hidden_by = r.cursor)), 0) \
             WHERE id = $1",
        )
        .bind(session)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        self.commit(tx).await
    }
}

fn kept_partly(cuts: &[branch::Cut], turn: i64) -> bool {
    cuts.iter().any(|cut| cut.turn == turn)
}

/// `Invalid` unless `cursor` is a user's message of `session`; `Conflict` once
/// it was taken back, or when a message came after `seen`.
async fn takeable(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    session: i64,
    cursor: i64,
    seen: i64,
) -> Result<(), Fault> {
    let (shows, news): (bool, bool) = sqlx::query_as(
        "SELECT hidden_by = 0, EXISTS (SELECT 1 FROM croffle.events u \
             WHERE u.session_id = $1 AND u.kind = 'user' AND u.cursor > $3) \
         FROM croffle.event_records \
         WHERE cursor = $2 AND session_id = $1 AND kind = 'user'",
    )
    .bind(session)
    .bind(cursor)
    .bind(seen)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Invalid)?;
    if shows && !news {
        Ok(())
    } else {
        Err(Fault::Conflict)
    }
}
