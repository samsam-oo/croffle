//! Forking a chat: a new chat that starts with a copy of another one.
//!
//! `POST /api/chat/fork` `{"session_id":n,"cursor":n}` copies the chat up to
//! the message that `cursor` names as `SendChat.reply_to` does (module
//! `quote`), or all of it for 0, and answers `{"id":n}`, the new chat. A
//! user's or an imported message is the last one copied; of a bot's reply all
//! of it is, whichever part is named. `conflict` while that reply still runs;
//! `invalid` for anything else, a chat with nothing to copy, and one of a
//! channel or a connected app; `limited` past [`tree::MAX_CHATS`].
//!
//! # The copy
//!
//! Copied events are events of their own in the new chat, in the same order
//! and with their times; whatever names another event names its copy. `origin`
//! names the first original, whose pictures and files they share. So nothing
//! that happens to either chat later changes the other. Left out are the
//! pieces of finished replies, turns and background commands that still run,
//! approvals nobody decided, and what was taken back.
//!
//! Copies are no news: they start no notification, count as read, are not
//! learned from again and cost nothing. Devices get them as history only
//! (`sessions.fork_end`), never as live events.
//!
//! # The new chat
//!
//! It has the same bots, notes and title and stands in the same folder,
//! unpinned. It is in the chat list also when the original is hidden, as the
//! user made it, and an ordinary chat when that is where a bot works for
//! another (`sessions.peer_bot`). The bots' models are settings of the bots, not of a chat. Its
//! schedules, background commands and work of other bots stay with the
//! original. The first turn starts a new provider session with the copied
//! conversation ([`compact::fork`]).

use std::collections::HashSet;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};

use super::branch::{self, Log, Until, own_chat};
use super::{Chat, tree};
use crate::ai::compact;
use crate::http::{self, AppState};
use crate::{Fault, api, events};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    session_id: i64,
    cursor: i64,
}

#[derive(Serialize)]
struct Forked {
    id: i64,
}

/// `POST /api/chat/fork`.
pub(crate) async fn post(State(state): State<AppState>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let Asked { session_id, cursor } = match api::read_json(request).await {
        Ok(asked) => asked,
        Err(response) => return response,
    };
    match state.chat.fork(device, session_id, cursor).await {
        Ok(id) => api::respond(StatusCode::OK, &Forked { id }),
        Err(fault) => http::fault(fault),
    }
}

/// Kinds that no copy has: what only concerns the chat it happened in.
const LEFT: [&str; 7] = [
    "bot",
    "session",
    "channel",
    "ai_screen",
    "chat_rewound",
    "chat_restored",
    // Copied below by target, not by when the reaction happened.
    "chat_react",
];

/// Whether an event of `kind` is a message or the end of a reply.
fn message(kind: &str) -> bool {
    matches!(
        kind,
        "user"
            | "import_user"
            | "import_assistant"
            | "assistant_images"
            | "assistant"
            | "ai_failed"
            | "ai_cancelled"
    )
}

/// Copies the events `$2`, in this order, into session `$1` and answers the
/// last cursor. The caller holds the log, so that the cursors taken here are
/// the next ones.
const COPY: &str = "\
    WITH chosen AS MATERIALIZED ( \
        SELECT c.old, nextval(pg_get_serial_sequence('croffle.event_records', 'cursor')) AS new \
        FROM (SELECT old FROM unnest($2::bigint[]) WITH ORDINALITY AS u (old, n) ORDER BY n) c \
    ), added AS ( \
        INSERT INTO croffle.event_records \
            (cursor, actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms, \
             image_count, call_id, file_count, reply_to, origin) OVERRIDING SYSTEM VALUE \
        SELECT c.new, e.actor_id, e.kind, e.bot_id, $1, e.approval_id, \
            CASE e.kind WHEN 'ai_started' THEN coalesce(t.new::text, e.text) \
                WHEN 'ai_steered' THEN coalesce(t.new::text, '0') || ':' || split_part(e.text, ':', 2) \
                WHEN 'chat_react' THEN jsonb_set(e.text::jsonb, '{of}', to_jsonb(x.new))::text \
                ELSE e.text END, \
            e.created_at_ms, e.image_count, coalesce(k.new, 0), e.file_count, \
            coalesce(r.new, e.reply_to), \
            CASE WHEN e.origin > 0 THEN e.origin ELSE e.cursor END \
        FROM chosen c JOIN croffle.event_records e ON e.cursor = c.old \
        LEFT JOIN chosen t ON e.kind IN ('ai_started', 'ai_steered') \
            AND t.old::text = split_part(e.text, ':', 1) \
        LEFT JOIN chosen k ON k.old = e.call_id \
        LEFT JOIN chosen r ON r.old = e.reply_to \
        LEFT JOIN chosen x ON x.old = CASE WHEN e.kind = 'chat_react' \
            THEN (e.text::jsonb->>'of')::bigint END \
        RETURNING cursor \
    ) SELECT max(cursor) FROM added";

impl Chat {
    async fn fork(&self, device: i64, source: i64, cursor: i64) -> Result<i64, Fault> {
        if source <= 0 || cursor < 0 {
            return Err(Fault::Invalid);
        }
        self.active(device).await?;
        branch::check(&self.pool, source).await?;
        let mut tx = self.pool.begin().await?;
        tree::lock(&mut tx).await?;
        // As it is until the copy is done: no rewind and no ending comes
        // between.
        let held = sqlx::query(concat!(
            "SELECT 1 FROM croffle.sessions s WHERE s.id = $1 AND ",
            own_chat!(),
            " FOR SHARE OF s"
        ))
        .bind(source)
        .execute(&mut *tx)
        .await?;
        if held.rows_affected() == 0 {
            return Err(Fault::Invalid);
        }
        let fork = tree::forked_chat(&mut tx, source).await?;
        events::lock(&mut tx).await?;
        let log = Log::whole(&mut tx, source).await?;
        let until = if cursor == 0 {
            Until::End
        } else {
            named(&log, cursor)?
        };
        let kept = log.kept(until);
        let undecided = undecided(&mut tx, source).await?;
        // What ended later is told in the source only.
        let limit = match until {
            Until::Message(message) => message,
            Until::Turn(start) => log
                .turns
                .iter()
                .find(|turn| turn.start == start)
                .and_then(|turn| Some(turn.ending.as_ref()?.0))
                .unwrap_or_default(),
            Until::Before(_) | Until::End => i64::MAX,
        };
        // Legacy replies use the last pre-tool delta as a message start.
        // Keep that turn's stream, not just the anchor: its accumulated
        // UTF-16 offset is needed to recover the same split after copying.
        let reacted: HashSet<i64> = sqlx::query_scalar(
            "SELECT DISTINCT (text::jsonb->>'of')::bigint FROM croffle.events \
             WHERE session_id = $1 AND kind = 'chat_react'",
        )
        .bind(source)
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect();
        let anchored: HashSet<i64> = log
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.kind == "ai_delta" && reacted.contains(&entry.cursor))
            .filter_map(|(at, _)| log.turn(at).map(|turn| turn.start))
            .collect();
        let mut copied = Vec::new();
        let mut last = 0;
        for (at, (entry, kept)) in log.entries.iter().zip(&kept.entries).enumerate() {
            let kind = entry.kind.as_str();
            if !kept
                || LEFT.contains(&kind)
                || undecided.contains(&entry.cursor)
                || entry.runs()
                || (kind == "job_state" && entry.cursor > limit)
                // The stored reply has all its words; another only these.
                || (kind == "ai_delta"
                    && log.turn(at).is_some_and(|turn| {
                        !anchored.contains(&turn.start)
                            && turn.ending.as_ref().is_some_and(|(_, end)| end == "assistant")
                    }))
            {
                continue;
            }
            copied.push(entry.cursor);
            if message(kind) {
                last = last.max(entry.cursor);
            }
        }
        if last == 0 {
            return Err(Fault::Invalid);
        }
        let at = match until {
            Until::Message(message) => message,
            Until::Before(_) | Until::Turn(_) | Until::End => last,
        };
        // Reactions belong to the kept message, even when added after the
        // message selected as the fork point. Never copy a dangling target.
        let deltas: Vec<i64> = sqlx::query_scalar(
            "SELECT cursor FROM croffle.events WHERE session_id = $1 AND kind = 'chat_react' \
             AND CASE WHEN kind = 'chat_react' THEN (text::jsonb->>'of')::bigint END = ANY ($2)",
        )
        .bind(source)
        .bind(&copied)
        .fetch_all(&mut *tx)
        .await?;
        copied.extend(deltas);
        copied.sort_unstable();
        let mut end: i64 = sqlx::query_scalar(COPY)
            .bind(fork)
            .bind(&copied)
            .fetch_one(&mut *tx)
            .await?;
        for cut in &kept.cuts {
            let parts = branch::ending(&mut tx, source, cut).await?;
            end = branch::close(&mut tx, fork, cut.ending, parts).await?;
        }
        sqlx::query(
            "UPDATE croffle.sessions SET fork_of = $2, fork_at = $3, fork_end = $4 WHERE id = $1",
        )
        .bind(fork)
        .bind(source)
        .bind(at)
        .bind(end)
        .execute(&mut *tx)
        .await?;
        sqlx::query("INSERT INTO croffle.chat_reads (session_id, cursor) VALUES ($1, $2)")
            .bind(fork)
            .bind(end)
            .execute(&mut *tx)
            .await?;
        compact::fork(&mut tx, source, fork).await?;
        events::append_in(&mut tx, device, tree::notice()).await?;
        self.commit(tx).await?;
        Ok(fork)
    }
}

/// Up to where `cursor` asks to copy: a message, or the reply it is part of.
fn named(log: &Log, cursor: i64) -> Result<Until, Fault> {
    let at = log
        .entries
        .binary_search_by_key(&cursor, |entry| entry.cursor)
        .map_err(|_| Fault::Invalid)?;
    let entry = &log.entries[at];
    match entry.kind.as_str() {
        "user" | "import_user" | "import_assistant" => Ok(Until::Message(cursor)),
        "ai_started" | "ai_boundary" | "ai_delta" | "ai_steered" | "ai_fallback"
        | "assistant_images" | "assistant_part" | "assistant" | "ai_cancelled" | "ai_failed" => {
            let turn = log.turn_at(entry.bot_id, cursor).ok_or(Fault::Invalid)?;
            if turn.ending.is_none() {
                return Err(Fault::Conflict);
            }
            Ok(Until::Turn(turn.start))
        }
        _ => Err(Fault::Invalid),
    }
}

/// The requests of `session` for approvals that nobody decided yet.
async fn undecided(tx: &mut Transaction<'_, Postgres>, session: i64) -> Result<Vec<i64>, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT e.cursor FROM croffle.approvals a JOIN croffle.events e \
             ON e.approval_id = a.id AND e.kind = 'approval_requested' AND e.session_id = $1 \
         WHERE a.session_id = $1 AND a.state = 'pending'",
    )
    .bind(session)
    .fetch_all(&mut **tx)
    .await?)
}
