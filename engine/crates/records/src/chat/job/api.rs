//! What a paired device sees of the background commands of its account and may
//! do with them, without the AI (docs/adr/0366).
//!
//! [`list`], [`log`], and [`stop`] do the work; the handlers only read the
//! request and check that an active device sends it. They reach the commands of every
//! bot, whatever that bot may still use, but never those of a chat that only
//! a channel uses, and none that the node has not confirmed yet.
//!
//! - `GET /api/jobs` answers `{"cursor":n,"jobs":[Job],"acp":true}`, the commands that
//!   run or are being stopped, and with the query `session_id=n` the newest
//!   [`MAX_LISTED`] of that chat in any state, oldest first. The answer is at
//!   least as new as the log position `cursor`: a `job_state` event with a
//!   greater one may tell of a later change. A Job is
//!   `{"id":n,"session_id":n,"bot_id":n,"state":"…","name":"…",
//!   "started_at_ms":n,"ended_at_ms":n|null}`; `name` is the first part of the
//!   command where the bot gave none.
//! - `GET /api/jobs/{id}` answers a [`Log`], without settling the command: its
//!   end still starts a turn.
//! - `POST /api/jobs/{id}/stop` `{}` stops it and answers the Job, `stopping`
//!   while its node cannot be reached; one that ended before stays as it is.
//!
//! An unknown chat or command is `invalid`.

use crate::db::PgPool;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use tokio::time;
use url::form_urlencoded;

use super::{NODE_WAIT, Placed, ended, first_part, kill, millis, record, shown_state};
use crate::events::Events;
use crate::http;
use crate::nodes::Hub;
use crate::nodes::commands::MAX_TAIL;
use crate::services::Services;
use crate::{Fault, api, guard};

/// Most commands [`list`] answers of one chat.
const MAX_LISTED: i64 = 50;

/// A command as stored, with what [`Job`] needs of it.
#[derive(sqlx::FromRow)]
struct Stored {
    id: i64,
    session_id: i64,
    bot_id: i64,
    state: String,
    name: Option<String>,
    command: String,
    started_at_ms: i64,
    ended_at_ms: Option<i64>,
}

/// A command as a device sees it.
#[derive(Serialize)]
pub struct Job {
    id: i64,
    session_id: i64,
    bot_id: i64,
    state: String,
    name: String,
    started_at_ms: i64,
    ended_at_ms: Option<i64>,
}

impl From<Stored> for Job {
    fn from(row: Stored) -> Self {
        Self {
            id: row.id,
            session_id: row.session_id,
            bot_id: row.bot_id,
            state: row.state,
            name: row.name.unwrap_or_else(|| first_part(&row.command)),
            started_at_ms: row.started_at_ms,
            ended_at_ms: row.ended_at_ms,
        }
    }
}

/// Answer of [`list`].
#[derive(Serialize)]
pub struct Listing {
    cursor: i64,
    jobs: Vec<Job>,
    /// This engine has coding workers. An app must not call their methods
    /// without it: an older engine closes the connection over them.
    acp: bool,
}

/// Answer of [`log`].
#[derive(Serialize)]
pub struct Log {
    job: Job,
    command: String,
    /// The latest output, at most 12 KiB; empty when it wrote nothing.
    /// `None` when it is withheld, or not to be had: the node of a running
    /// one is not `online`, or that of an ended one is gone.
    output: Option<String>,
    /// Whether older output is left out.
    cut: bool,
    /// Whether the output is held back since it looks like a credential.
    withheld: bool,
    /// Whether the node answered.
    online: bool,
}

/// The commands `j` that devices see and `$filter` selects, with `$command`
/// and `$more` columns.
macro_rules! jobs {
    ($command:literal, $more:literal, $filter:literal) => {
        concat!(
            "SELECT j.id, j.session_id, j.bot_id, ",
            shown_state!(),
            " AS state, j.name, ",
            $command,
            " AS command, ",
            millis!("j.created_at"),
            " AS started_at_ms, ",
            millis!("j.ended_at"),
            " AS ended_at_ms",
            $more,
            " FROM croffle.background_commands j \
             JOIN croffle.sessions s ON s.id = j.session_id AND NOT s.channel_only \
             WHERE j.state <> 'starting' AND ",
            $filter
        )
    };
    // A command is only read where its first part is the name.
    ($filter:literal) => {
        jobs!(
            "CASE WHEN j.name IS NULL THEN j.command ELSE '' END",
            "",
            $filter
        )
    };
}

/// The commands of all chats that run or are being stopped, or the newest of
/// the chat `session`; `Invalid` for a chat no device sees.
pub async fn list(pool: &PgPool, events: &Events, session: Option<i64>) -> Result<Listing, Fault> {
    // Read first: cursors commit in order, so the later rows hold every
    // change up to it.
    let cursor = events.latest().await?;
    let mut rows: Vec<Stored> = match session {
        // By `background_commands_live`, which holds no ended ones.
        None => {
            sqlx::query_as(jobs!("j.state = 'running' ORDER BY j.id"))
                .fetch_all(pool)
                .await?
        }
        Some(session) => {
            if !events.shows(session).await? {
                return Err(Fault::Invalid);
            }
            sqlx::query_as(jobs!("j.session_id = $1 ORDER BY j.id DESC LIMIT $2"))
                .bind(session)
                .bind(MAX_LISTED)
                .fetch_all(pool)
                .await?
        }
    };
    if session.is_some() {
        rows.reverse();
    }
    Ok(Listing {
        cursor,
        jobs: rows.into_iter().map(Job::from).collect(),
        acp: true,
    })
}

/// One command with where it runs and what is stored of its output.
#[derive(sqlx::FromRow)]
struct Found {
    #[sqlx(flatten)]
    job: Stored,
    node_id: Option<i64>,
    node_job: String,
    output: Option<String>,
    output_cut: bool,
    output_withheld: bool,
}

impl Found {
    fn runs(&self) -> bool {
        self.job.ended_at_ms.is_none()
    }
}

async fn find(pool: &PgPool, id: i64) -> Result<Found, Fault> {
    sqlx::query_as(jobs!(
        "j.command",
        ", j.node_id, j.node_job, j.output, j.output_cut, j.output_withheld",
        "j.id = $1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or(Fault::Invalid)
}

/// The command `id` with its latest output: from its node, which remembers
/// it for a day after its end, or else as stored. Records an end it learns
/// of, but the bot has not seen that.
pub async fn log(pool: &PgPool, nodes: &Hub, events: &Events, id: i64) -> Result<Log, Fault> {
    let mut found = find(pool, id).await?;
    let mut online = false;
    let mut told = None;
    if let Some(node) = found.node_id {
        let asked = nodes.command(node, &found.node_job, MAX_TAIL);
        match time::timeout(NODE_WAIT, asked).await {
            Ok(Ok(report)) => {
                online = true;
                if found.runs() && ended(report.as_ref()) {
                    record(pool, events, id, report.as_ref(), None).await?;
                    found = find(pool, id).await?;
                }
                told = report.and_then(|report| Some((report.output?, report.cut)));
            }
            Err(_) | Ok(Err(Fault::Unavailable | Fault::Forbidden | Fault::Limited)) => {}
            Ok(Err(fault)) => return Err(fault),
        }
    }
    let (output, cut, withheld) = match told {
        Some((output, _)) if guard::check(&output).is_err() => (None, false, true),
        Some((output, cut)) => (Some(output), cut, false),
        None => (found.output, found.output_cut, found.output_withheld),
    };
    Ok(Log {
        command: found.job.command.clone(),
        job: found.job.into(),
        output,
        cut,
        withheld,
        online,
    })
}

/// Stops the command `id` for the user of `device`, as the bot's own
/// [`stop`](super::stop) does, but its end then starts no turn.
pub async fn stop(
    pool: &PgPool,
    nodes: &Hub,
    events: &Events,
    device: i64,
    id: i64,
) -> Result<Job, Fault> {
    let mut found = find(pool, id).await?;
    if found.runs() {
        let placed = Placed {
            id,
            node: found.node_id,
            key: &found.node_job,
        };
        kill(pool, nodes, events, &placed, "user", Some(device)).await?;
        found = find(pool, id).await?;
    }
    Ok(found.job.into())
}

/// `GET /api/jobs`.
pub async fn get(State(state): State<Services>, headers: HeaderMap, uri: Uri) -> Response {
    let listed = async {
        api::device(&state, &headers).await?;
        let session = asked(uri.query().unwrap_or_default())?;
        list(&state.pool, &state.events, session).await
    };
    match listed.await {
        Ok(listing) => api::respond(StatusCode::OK, &listing),
        Err(fault) => http::fault(fault),
    }
}

/// The chat the query names, if any; refuses any other field and a second
/// one.
fn asked(query: &str) -> Result<Option<i64>, Fault> {
    let mut fields = form_urlencoded::parse(query.as_bytes());
    match (fields.next(), fields.next()) {
        (None, _) => Ok(None),
        (Some((name, value)), None) if name == "session_id" => {
            value.parse().map(Some).map_err(|_| Fault::Invalid)
        }
        _ => Err(Fault::Invalid),
    }
}

/// `GET /api/jobs/{id}`.
pub async fn get_one(
    State(state): State<Services>,
    id: Result<Path<i64>, PathRejection>,
    headers: HeaderMap,
) -> Response {
    let read = async {
        api::device(&state, &headers).await?;
        let Path(id) = id.map_err(|_| Fault::Invalid)?;
        log(&state.pool, &state.nodes, &state.events, id).await
    };
    match read.await {
        Ok(log) => api::respond(StatusCode::OK, &log),
        Err(fault) => http::fault(fault),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

/// `POST /api/jobs/{id}/stop`.
pub async fn post_stop(
    State(state): State<Services>,
    id: Result<Path<i64>, PathRejection>,
    request: Request,
) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let Ok(Path(id)) = id else {
        return http::fault(Fault::Invalid);
    };
    let Empty {} = match api::read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match stop(&state.pool, &state.nodes, &state.events, device, id).await {
        Ok(job) => api::respond(StatusCode::OK, &job),
        Err(fault) => http::fault(fault),
    }
}
