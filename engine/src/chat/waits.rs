//! Paired-device snapshots of delegated jobs, scoped to their sender chat.
//!
//! This is read-only app data, not `/bots` status: listings contain no briefs
//! or results and no one-way sends. Hidden and rewound work stays visible because it
//! still runs. The scheduler owns job transitions; refreshing reads its durable
//! state, including terminal jobs, after a reconnect. Sponsor revocation removes
//! the existing handoffs and jobs by cascade.
//!
//! `GET /api/bot-waits?session_id=n` returns at most 50 jobs by default (up to
//! 100 with `limit`), newest handoff first and position ascending. `next_before`
//! is the exclusive `before=handoff:position` for the next page. Pages are live
//! snapshots, not a changefeed: refresh from the first page to update old jobs.
//!
//! `GET /api/bot-waits/{job_id}/reply?session_id=n[&offset=n]` reads one
//! completed delegate's full reply in bounded UTF-8 byte pages, only after its
//! exact report turn started. Its original source and report turns must still
//! show in the sender chat. This never reads a brief, failed job, or one-way send.

use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use serde::Serialize;
use url::form_urlencoded;

use crate::db::PgPool;
use crate::http::{self, AppState};
use crate::{Fault, api};

use super::handoff;

const DEFAULT_LIMIT: i64 = 50;
const MAX_LIMIT: i64 = 100;

#[derive(Debug, PartialEq)]
struct Asked {
    session: i64,
    limit: i64,
    before: Option<(i64, i16)>,
}

fn positive(value: &str) -> Result<i64, Fault> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Fault::Invalid);
    }
    value
        .parse()
        .ok()
        .filter(|value| *value > 0)
        .ok_or(Fault::Invalid)
}

fn asked(query: &str) -> Result<Asked, Fault> {
    let (mut session, mut limit, mut before) = (None, None, None);
    for (name, value) in form_urlencoded::parse(query.as_bytes()) {
        match name.as_ref() {
            "session_id" if session.is_none() => session = Some(positive(&value)?),
            "limit" if limit.is_none() => {
                let value = positive(&value)?;
                if value > MAX_LIMIT {
                    return Err(Fault::Invalid);
                }
                limit = Some(value);
            }
            "before" if before.is_none() => {
                let (handoff, position) = value.split_once(':').ok_or(Fault::Invalid)?;
                let handoff = positive(handoff)?;
                let position = positive(position)?;
                if position > super::handoff::MAX_JOBS as i64 {
                    return Err(Fault::Invalid);
                }
                before = Some((handoff, position as i16));
            }
            _ => return Err(Fault::Invalid),
        }
    }
    Ok(Asked {
        session: session.ok_or(Fault::Invalid)?,
        limit: limit.unwrap_or(DEFAULT_LIMIT),
        before,
    })
}

#[derive(Serialize, sqlx::FromRow)]
struct Wait {
    handoff_id: i64,
    job_id: i64,
    #[serde(skip)]
    position: i16,
    source_bot_id: i64,
    source_bot_name: Option<String>,
    target_bot_id: i64,
    target_bot_name: Option<String>,
    target_session_id: i64,
    target_session_title: Option<String>,
    target_hidden: Option<bool>,
    /// Pending, running, and nested waiting all mean a reply is still owed.
    state: String,
    /// The scheduler's actual job state, also when a cancelled handoff's
    /// already-running job has not ended yet.
    phase: String,
    handoff_state: String,
    source_turn: i64,
    source_rewound: bool,
    report_turn: Option<i64>,
    reply_truncated: bool,
    created_at_ms: i64,
    ended_at_ms: Option<i64>,
}

#[derive(Serialize)]
struct Listing {
    session_id: i64,
    title: Option<String>,
    hidden: bool,
    waits: Vec<Wait>,
    next_before: Option<String>,
}

async fn list(pool: &PgPool, asked: Asked) -> Result<Listing, Fault> {
    let chat: Option<(Option<String>, bool)> = sqlx::query_as(
        "SELECT title, hidden FROM croffle.sessions WHERE id = $1 AND NOT channel_only",
    )
    .bind(asked.session)
    .fetch_optional(pool)
    .await?;
    let (title, hidden) = chat.ok_or(Fault::Invalid)?;
    let (before_handoff, before_position) = asked.before.unwrap_or((i64::MAX, 0));
    // handoffs_session and handoff_jobs' unique (handoff_id, position)
    // index serve this bounded keyset page, including terminal work. Do not
    // join the source turn's visible view: rewind must not lose running work.
    let mut waits: Vec<Wait> = sqlx::query_as(
        "SELECT h.id AS handoff_id, j.id AS job_id, j.position, \
             h.bot_id AS source_bot_id, b.name AS source_bot_name, \
             j.bot_id AS target_bot_id, target.name AS target_bot_name, \
             j.session_id AS target_session_id, s.title AS target_session_title, \
             s.hidden AS target_hidden, \
             CASE WHEN j.state IN ('pending', 'running', 'waiting') \
                  THEN 'waiting' ELSE j.state END AS state, \
             j.state AS phase, h.state AS handoff_state, h.source_turn, \
             NOT EXISTS (SELECT 1 FROM croffle.events e \
                         WHERE e.cursor = h.source_turn) AS source_rewound, \
             h.report_turn, j.reply_truncated, \
             (extract(epoch FROM h.created_at) * 1000)::bigint AS created_at_ms, \
             (extract(epoch FROM j.ended_at) * 1000)::bigint AS ended_at_ms \
         FROM croffle.handoffs h \
         JOIN croffle.sessions source ON source.id = h.session_id AND NOT source.channel_only \
         LEFT JOIN croffle.bots b ON b.id = h.bot_id \
         JOIN croffle.handoff_jobs j ON j.handoff_id = h.id \
         LEFT JOIN croffle.bots target ON target.id = j.bot_id \
         LEFT JOIN croffle.sessions s ON s.id = j.session_id AND NOT s.channel_only \
         WHERE h.session_id = $1 AND h.mode = 'delegate' \
           AND (h.id < $2 OR (h.id = $2 AND j.position > $3)) \
         ORDER BY h.id DESC, j.position LIMIT $4",
    )
    .bind(asked.session)
    .bind(before_handoff)
    .bind(before_position)
    .bind(asked.limit + 1)
    .fetch_all(pool)
    .await?;
    let next_before = if waits.len() > asked.limit as usize {
        waits.pop();
        waits
            .last()
            .map(|wait| format!("{}:{}", wait.handoff_id, wait.position))
    } else {
        None
    };
    Ok(Listing {
        session_id: asked.session,
        title,
        hidden,
        waits,
        next_before,
    })
}

pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap, uri: Uri) -> Response {
    let listed = async {
        api::device(&state, &headers).await?;
        list(&state.pool, asked(uri.query().unwrap_or_default())?).await
    };
    match listed.await {
        Ok(listing) => api::respond(StatusCode::OK, &listing),
        Err(fault) => http::fault(fault),
    }
}

#[derive(Debug, PartialEq)]
struct ReplyAsked {
    session: i64,
    offset: usize,
}

fn reply_asked(query: &str) -> Result<ReplyAsked, Fault> {
    let (mut session, mut offset) = (None, None);
    for (name, value) in form_urlencoded::parse(query.as_bytes()) {
        match name.as_ref() {
            "session_id" if session.is_none() => session = Some(positive(&value)?),
            "offset" if offset.is_none() => {
                if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                    return Err(Fault::Invalid);
                }
                offset = Some(value.parse().map_err(|_| Fault::Invalid)?);
            }
            _ => return Err(Fault::Invalid),
        }
    }
    Ok(ReplyAsked {
        session: session.ok_or(Fault::Invalid)?,
        offset: offset.unwrap_or(0),
    })
}

#[derive(Serialize)]
struct Reply {
    job_id: i64,
    target_bot_id: i64,
    target_bot_name: Option<String>,
    text: String,
    offset: usize,
    next: Option<usize>,
}

async fn reply(pool: &PgPool, job: i64, asked: ReplyAsked) -> Result<Reply, Fault> {
    if job <= 0 {
        return Err(Fault::Invalid);
    }
    let found: Option<(i64, Option<String>, i64, i64, i64)> = sqlx::query_as(
        "SELECT j.bot_id, target.name, j.session_id, j.turn, j.ended \
         FROM croffle.handoff_jobs j \
         JOIN croffle.handoffs h ON h.id = j.handoff_id \
         JOIN croffle.sessions s ON s.id = h.session_id AND NOT s.channel_only \
         JOIN croffle.events source ON source.cursor = h.source_turn \
             AND source.kind = 'ai_started' AND source.session_id = h.session_id \
             AND source.bot_id = h.bot_id \
         JOIN croffle.events report ON report.cursor = h.report_turn \
             AND report.kind = 'ai_started' AND report.session_id = h.session_id \
             AND report.bot_id = h.bot_id \
         LEFT JOIN croffle.bots target ON target.id = j.bot_id \
         WHERE j.id = $1 AND h.session_id = $2 AND h.mode = 'delegate' \
             AND h.state = 'done' AND j.state = 'done'",
    )
    .bind(job)
    .bind(asked.session)
    .fetch_optional(pool)
    .await?;
    let (target_bot_id, target_bot_name, session, turn, ended) = found.ok_or(Fault::Invalid)?;
    let page = handoff::reply_page(
        pool,
        session,
        target_bot_id,
        turn,
        ended,
        asked.offset,
        handoff::READ_PAGE_BYTES,
    )
    .await?;
    Ok(Reply {
        job_id: job,
        target_bot_id,
        target_bot_name,
        text: page.text,
        offset: asked.offset,
        next: page.next,
    })
}

pub(crate) async fn get_reply(
    State(state): State<AppState>,
    job: Result<Path<i64>, PathRejection>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let read = async {
        api::device(&state, &headers).await?;
        let job = job.map_err(|_| Fault::Invalid)?.0;
        reply(
            &state.pool,
            job,
            reply_asked(uri.query().unwrap_or_default())?,
        )
        .await
    };
    match read.await {
        Ok(reply) => api::respond(StatusCode::OK, &reply),
        Err(fault) => http::fault(fault),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot_reply_query_accepts_only_a_sender_chat_and_byte_offset() {
        assert_eq!(
            reply_asked("session_id=7"),
            Ok(ReplyAsked {
                session: 7,
                offset: 0
            })
        );
        assert_eq!(
            reply_asked("offset=12&session_id=7"),
            Ok(ReplyAsked {
                session: 7,
                offset: 12
            })
        );
        for query in [
            "",
            "session_id=0",
            "session_id=7&session_id=8",
            "session_id=7&offset=-1",
            "session_id=7&offset=+1",
            "session_id=7&offset=",
            "session_id=7&offset=1&offset=2",
            "session_id=7&offset=18446744073709551616",
            "session_id=7&before=1:1",
        ] {
            assert_eq!(reply_asked(query), Err(Fault::Invalid), "{query}");
        }
    }

    #[test]
    fn bot_wait_query_requires_an_exact_bounded_chat_page() {
        assert_eq!(
            asked("session_id=7"),
            Ok(Asked {
                session: 7,
                limit: 50,
                before: None
            })
        );
        assert_eq!(
            asked("limit=100&before=9%3A4&session_id=7"),
            Ok(Asked {
                session: 7,
                limit: 100,
                before: Some((9, 4))
            })
        );
        for query in [
            "",
            "session_id=0",
            "session_id=-1",
            "session_id=+1",
            "session_id=1&session_id=2",
            "session_id=1&limit=0",
            "session_id=1&limit=101",
            "session_id=1&limit=2&limit=2",
            "session_id=1&before=1:0",
            "session_id=1&before=1:5",
            "session_id=1&before=1:1:1",
            "session_id=1&before=0:1",
            "session_id=1&before=1:1&before=1:1",
            "session_id=9223372036854775808",
            "session_id=1&unknown=1",
        ] {
            assert_eq!(asked(query), Err(Fault::Invalid), "{query}");
        }
    }
}
