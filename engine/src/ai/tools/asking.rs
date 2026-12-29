//! `/ask`: a question card the AI shows the user in the middle of its turn,
//! and whose answer comes back as the result of that one tool call.
//!
//! Only a turn that answers a message a device sent in the app may ask. Any
//! other turn (a schedule, a reminder's check back, bot work, a connected
//! app, a channel conversation) is told at once that nobody can answer
//! ([`UNATTENDED`]) and stores nothing. An answer is data for the AI, never
//! an approval, and it reaches only the call that asked.
//! A card that opens the bot's browser for the user to take control needs a
//! direct chat of that bot or a group it belongs to ([`SHARED`]).
//!
//! A card is a row of `croffle.asking`, at most one open per turn. It is
//! stored together with an `ask_requested` event, whose text is the request
//! ID, and closed exactly once, together with an `ask_resolved` event, whose
//! text is `{"request_id","status","title","summary"}`; those two are the
//! only events of an `/ask`. It closes as
//!
//! - `answered` or `cancelled` by the first valid response of any active
//!   device;
//! - `cancelled` when a device sends a message to the chat instead
//!   ([`dismiss`]);
//! - `expired` at its deadline, [`DEFAULT_SECONDS`] unless the prompt sets
//!   `timeout_seconds`;
//! - `cancelled` when the user stops the turn, and `interrupted` when the
//!   turn ends any other way, an engine restart included ([`end`]).
//!
//! The answers stay in the row until the turn ends: they may hold a file.
//! Events carry only the summary. In a private app chat the same turn may
//! then use `/ask {"op":"remember","request_id":…,"questions":[…]}` to
//! keep selected answers as preferences, without showing another card.
//!
//! - `GET /api/asking` answers `{"requests":[{"request_id","session_id",
//!   "bot_id","turn","expires_at_ms","prompt"}]}`, the open cards of
//!   running turns, oldest first, IDs as strings.
//! - `POST /api/asking` takes `{"request_id","status":"answered",
//!   "answers":{…}}` or
//!   `{"request_id","status":"cancelled"}` and answers `{"ok":true}`. An
//!   unknown ID or a malformed response is `invalid` and leaves the card
//!   open; a card that closed or whose turn ended is `conflict`.
//!
//! Both need `Authorization: Bearer <key>` of any active device.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use croffle_proto::{MAX_CHAT_TEXT_BYTES, v1};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{self, MissedTickBehavior};

use super::{Context, DECISION_POLL, MAX_JSON_ACTION, running, schedule, turn_runs};
use crate::Fault;
use crate::ai::compact::private_chat;
use crate::api::{device, read_json_bytes, respond};
use crate::auth::{Auth, Kind};
use crate::documents::Unique;
use crate::events;
use crate::guard;
use crate::http::{self, AppState};

pub(crate) mod preferences;
pub(crate) mod schema;

/// Largest accepted body of `POST /api/asking`, in bytes: the largest
/// answers with some room for JSON escapes the engine writes shorter.
pub(crate) const MAX_BYTES: usize = 64 * 1024;
/// Most bytes of the answers of one card, as compact JSON.
const MAX_ANSWERS: usize = 32 * 1024;
/// Most bytes of a stored prompt, as compact JSON.
const MAX_PROMPT: usize = 256 * 1024;
/// How long a card waits when its prompt does not say.
const DEFAULT_SECONDS: i64 = 15 * 60;
/// Longest wait a prompt may set.
const MAX_SECONDS: i64 = 30 * 60;
/// Random bytes of a request ID.
const ID_BYTES: usize = 16;

const ANSWERED: &str = "answered";
/// The user dismissed the card, wrote a message instead or stopped the turn.
pub(crate) const CANCELLED: &str = "cancelled";
const EXPIRED: &str = "expired";
/// The turn ended before anyone answered.
pub(super) const INTERRUPTED: &str = "interrupted";

/// What the AI is told in a turn whose chat has nobody to answer a card.
pub(crate) const UNATTENDED: &str = "error: forbidden. Nobody can answer a card in this turn. Do \
not use /ask here again: go on with what you know, or say in your reply exactly which \
information is missing.";
/// What the AI is told when it asks with `take_control` in a chat it does not
/// belong to: control protects the browser's profile, which such a chat may
/// not use from then on.
const SHARED: &str = "error: forbidden. No card was shown: take_control works only in your direct \
chat with the user and in groups you belong to. Once they take control, you can no longer use your \
default browser in this chat. Say in your reply which step is needed, and ask them to write to you \
in your direct chat for it.";
/// What the AI is told while another card of its turn is open.
const OCCUPIED: &str = "error: conflict. Another card of yours is still open. Wait for its \
result, and put questions that do not depend on each other into one /ask.";

/// The JSON after the verb of an `/ask` action.
pub(crate) fn split(action: &str) -> Option<&str> {
    let (verb, body) = action.split_once(char::is_whitespace)?;
    (verb == "/ask").then_some(body)
}

/// Remembers selected answers to an earlier card and answers `{"ok":true}`, or
/// shows the card of `body` in the turn's chat and waits until it closes;
/// answers `{"request_id","status"}`, with `answers` once answered, or a
/// text that starts with `error: ` when no card may be shown.
///
/// Faults: `Invalid` for a malformed or credential-shaped request or an
/// ineligible answer, `Limited` for a request too large, `Forbidden` for
/// remembering outside a private chat, `Conflict` once the turn is no
/// longer running, and `Unauthorized` for a revoked device.
pub(super) async fn execute(context: &Context<'_>, body: &str) -> Result<String, Fault> {
    if body.len() > MAX_JSON_ACTION || body.contains('\0') {
        return Err(Fault::Invalid);
    }
    let auth = Auth::new(context.pool.clone());
    auth.check(context.device, Kind::Device).await?;
    if !attended(context).await? {
        return Ok(UNATTENDED.to_owned());
    }
    let mut fields = schema::decode(body)?;
    if let Some(op) = fields.remove("op") {
        if op != "remember" {
            return Err(Fault::Invalid);
        }
        let request = request_id(&mut fields)?;
        let questions = schema::selection(fields.remove("questions").ok_or(Fault::Invalid)?)?;
        if !fields.is_empty() {
            return Err(Fault::Invalid);
        }
        remember(context, &request, &questions).await?;
        return Ok(r#"{"ok":true}"#.to_owned());
    }
    let prompt = schema::prepare(context, fields).await?;
    if schema::takes_control(&prompt) && !private(context).await? {
        return Ok(SHARED.to_owned());
    }
    // Subscribe before asking so that no answer is missed.
    let mut wakes = context.events.subscribe();
    let mut subscribed = true;
    let Some(request) = request(context, &prompt).await? else {
        return Ok(OCCUPIED.to_owned());
    };
    let mut poll = time::interval(DECISION_POLL);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        let (status, answers, due): (String, Option<String>, bool) = sqlx::query_as(
            "SELECT status, answers, expires_at <= now() \
             FROM croffle.asking WHERE request_id = $1",
        )
        .bind(&request)
        .fetch_one(context.pool)
        .await?;
        match (status.as_str(), answers) {
            ("pending", _) => {}
            (ANSWERED, Some(answers)) => {
                // Both parts are JSON already.
                return Ok(format!(
                    r#"{{"request_id":"{request}","status":"{ANSWERED}","answers":{answers}}}"#
                ));
            }
            // The turn ended, and the answers went with it.
            (ANSWERED, None) => return Err(Fault::Conflict),
            (closed, _) => {
                return Ok(json!({ "request_id": request, "status": closed }).to_string());
            }
        }
        if due {
            // Reads the row again: an answer may have come first.
            expire(context, &request).await?;
            continue;
        }
        running(context.pool, context).await?;
        auth.check(context.device, Kind::Device).await?;
        tokio::select! {
            wake = wakes.recv(), if subscribed => {
                // Without wake-ups the poll still notices the answer.
                subscribed = !matches!(wake, Err(RecvError::Closed));
            }
            _ = poll.tick() => {}
        }
    }
}

/// Whether the turn answers a user's message in a chat devices see.
async fn attended(context: &Context<'_>) -> Result<bool, Fault> {
    match schedule::interactive(context).await {
        Ok(()) => context.events.shows(context.session).await,
        Err(Fault::Forbidden) => Ok(false),
        Err(fault) => Err(fault),
    }
}

/// Whether the turn may use a protected browser, as `/browser` checks: only
/// that of the chat's own bot or of a group's member.
async fn private(context: &Context<'_>) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM croffle.sessions s WHERE s.id = $1 AND ",
        private_chat!(member "$2"),
        ")"
    ))
    .bind(context.session)
    .bind(context.bot)
    .fetch_one(context.pool)
    .await?)
}

/// Only the requesting turn may select answers, and only from the validated
/// submission still held for that turn. Never take answer content from the AI.
async fn remember(context: &Context<'_>, request: &str, questions: &[String]) -> Result<(), Fault> {
    let mut tx = context.pool.begin().await?;
    schedule::lock_devices(&mut tx, &[context.device]).await?;
    running(&mut *tx, context).await?;
    if !preferences::eligible(&mut *tx, context.bot, context.session).await? {
        return Err(Fault::Forbidden);
    }
    // Serialize saves for this bot so concurrent chats respect the same cap.
    let (prompt, answers): (String, String) = sqlx::query_as(
        "SELECT a.prompt, a.answers FROM croffle.asking a \
         JOIN croffle.bots b ON b.id = a.bot_id \
         WHERE a.request_id = $1 AND a.session_id = $2 AND a.bot_id = $3 \
           AND a.turn = $4 AND a.requested_by = $5 \
           AND a.status = 'answered' AND a.answers IS NOT NULL \
         FOR NO KEY UPDATE OF b",
    )
    .bind(request)
    .bind(context.session)
    .bind(context.bot)
    .bind(context.turn)
    .bind(context.device)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Invalid)?;
    let prompt = serde_json::from_str(&prompt).map_err(|_| Fault::Unavailable)?;
    let answers = serde_json::from_str(&answers).map_err(|_| Fault::Unavailable)?;
    preferences::remember(&mut tx, context.bot, &prompt, &answers, questions).await?;
    tx.commit().await?;
    Ok(())
}

/// Stores the card of `prompt` with its `ask_requested` event and answers
/// its ID; `None` while another card of the turn is open.
async fn request(context: &Context<'_>, prompt: &Value) -> Result<Option<String>, Fault> {
    let seconds = seconds(prompt)?;
    let title = prompt["title"]
        .as_str()
        .filter(|title| !title.contains('\0'))
        .ok_or(Fault::Invalid)?;
    let text = prompt.to_string();
    if text.len() > MAX_PROMPT {
        return Err(Fault::Limited);
    }
    let mut random = [0u8; ID_BYTES];
    getrandom::fill(&mut random).map_err(|_| Fault::Unavailable)?;
    let request = hex::encode(random);
    let mut tx = context.pool.begin().await?;
    running(&mut *tx, context).await?;
    let stored = sqlx::query(
        "INSERT INTO croffle.asking \
         (request_id, session_id, bot_id, turn, requested_by, title, prompt, expires_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, now() + $8 * interval '1 second') \
         ON CONFLICT (turn) WHERE status = 'pending' DO NOTHING",
    )
    .bind(&request)
    .bind(context.session)
    .bind(context.bot)
    .bind(context.turn)
    .bind(context.device)
    .bind(title)
    .bind(text)
    .bind(seconds)
    .execute(&mut *tx)
    .await?;
    if stored.rows_affected() == 0 {
        return Ok(None);
    }
    let event = context.event("ask_requested", 0, &request);
    events::append_in(&mut tx, context.device, event).await?;
    tx.commit().await?;
    context.events.notify();
    context.began(0);
    Ok(Some(request))
}

/// How long the card of `prompt` waits.
fn seconds(prompt: &Value) -> Result<i64, Fault> {
    match prompt.get("timeout_seconds") {
        None => Ok(DEFAULT_SECONDS),
        Some(seconds) => seconds
            .as_i64()
            .filter(|seconds| (1..=MAX_SECONDS).contains(seconds))
            .ok_or(Fault::Invalid),
    }
}

/// Closes the card `request` at its deadline, unless it closed meanwhile.
async fn expire(context: &Context<'_>, request: &str) -> Result<(), Fault> {
    let mut tx = context.pool.begin().await?;
    running(&mut *tx, context).await?;
    let title: Option<String> = sqlx::query_scalar(
        "UPDATE croffle.asking SET status = $2, closed_at = now() \
         WHERE request_id = $1 AND status = 'pending' RETURNING title",
    )
    .bind(request)
    .bind(EXPIRED)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(title) = title else {
        return Ok(());
    };
    let text = resolution(request, EXPIRED, &title, "");
    let event = context.event("ask_resolved", 0, &text);
    events::append_in(&mut tx, context.device, event).await?;
    tx.commit().await?;
    context.events.notify();
    Ok(())
}

/// Closes every open card of `session` as [`CANCELLED`], since `device`
/// sends a message there instead of an answer. Any card of the chat, also
/// that of another member: the message would wait behind its turn. Call in a
/// transaction that holds the session row, and notify after commit.
pub(crate) async fn dismiss(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    session: i64,
) -> Result<(), Fault> {
    // One past its deadline is left to expire.
    let closed: Vec<(String, i64, String)> = sqlx::query_as(
        "UPDATE croffle.asking SET status = $2, closed_at = now() \
         WHERE session_id = $1 AND status = 'pending' AND expires_at > now() \
         RETURNING request_id, bot_id, title",
    )
    .bind(session)
    .bind(CANCELLED)
    .fetch_all(&mut **tx)
    .await?;
    for (request, bot, title) in closed {
        let text = resolution(&request, CANCELLED, &title, "");
        events::append_in(tx, device, resolved(session, bot, text)).await?;
    }
    Ok(())
}

/// Closes the open card of the ending `turn` of `session` as `status`, and
/// those of its earlier turns that no longer run, and forgets the answers
/// of all of them; a sibling of a concurrent batch that still runs keeps
/// its own. Call in the transaction that ends the turn, which holds the
/// session row, and notify after commit. A second call closes nothing more.
pub(crate) async fn end(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    turn: i64,
    status: &str,
) -> Result<(), Fault> {
    let closed: Vec<(String, i64, i64, String)> = sqlx::query_as(
        "UPDATE croffle.asking a SET status = $3, closed_at = now() \
         FROM croffle.sessions s \
         WHERE a.session_id = $1 AND a.status = 'pending' AND s.id = a.session_id \
           AND (a.turn = $2 OR (a.turn < $2 \
               AND a.turn IS DISTINCT FROM s.ai_turn \
               AND NOT a.turn = ANY (s.parallel_turns))) \
         RETURNING a.request_id, a.bot_id, a.requested_by, a.title",
    )
    .bind(session)
    .bind(turn)
    .bind(status)
    .fetch_all(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE croffle.asking a SET answers = NULL \
         FROM croffle.sessions s \
         WHERE a.session_id = $1 AND a.answers IS NOT NULL AND s.id = a.session_id \
           AND (a.turn = $2 OR (a.turn < $2 \
               AND a.turn IS DISTINCT FROM s.ai_turn \
               AND NOT a.turn = ANY (s.parallel_turns)))",
    )
    .bind(session)
    .bind(turn)
    .execute(&mut **tx)
    .await?;
    for (request, bot, device, title) in closed {
        let text = resolution(&request, status, &title, "");
        events::append_in(tx, device, resolved(session, bot, text)).await?;
    }
    Ok(())
}

fn resolved(session: i64, bot: i64, text: String) -> v1::Event {
    v1::Event {
        kind: "ask_resolved".to_owned(),
        bot_id: bot,
        session_id: session,
        text,
        ..v1::Event::default()
    }
}

/// The text of an `ask_resolved` event. Title and summary were checked on
/// their own, but together they may still look like a credential to the
/// event log. Closing a card must not fail for that, so they are left out
/// then, the summary first.
fn resolution(request: &str, status: &str, title: &str, summary: &str) -> String {
    let text = |title: &str, summary: &str| {
        json!({ "request_id": request, "status": status, "title": title, "summary": summary })
            .to_string()
    };
    [(title, summary), (title, "")]
        .into_iter()
        .map(|(title, summary)| text(title, summary))
        .find(|text| text.len() <= MAX_CHAT_TEXT_BYTES && guard::check(text).is_ok())
        .unwrap_or_else(|| text("", ""))
}

#[derive(Serialize)]
struct Overview {
    requests: Vec<View>,
}

/// One open card as `GET` answers it.
#[derive(Serialize)]
struct View {
    request_id: String,
    session_id: String,
    bot_id: String,
    turn: String,
    expires_at_ms: i64,
    prompt: Value,
}

/// `GET /api/asking`.
pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let read = async {
        device(&state, &headers).await?;
        overview(&state.pool).await
    };
    match read.await {
        Ok(overview) => respond(StatusCode::OK, &overview),
        Err(fault) => http::fault(fault),
    }
}

/// The open cards of every running turn.
async fn overview(pool: &PgPool) -> Result<Overview, Fault> {
    let rows: Vec<(String, i64, i64, i64, i64, String)> = sqlx::query_as(
        "SELECT a.request_id, a.session_id, a.bot_id, a.turn, \
             floor(extract(epoch FROM a.expires_at) * 1000)::bigint, a.prompt \
         FROM croffle.asking a JOIN croffle.sessions s ON s.id = a.session_id \
         WHERE a.status = 'pending' AND a.expires_at > now() AND NOT s.channel_only \
           AND (a.turn = s.ai_turn OR a.turn = ANY (s.parallel_turns)) \
           AND NOT s.cancel_requested AND s.lease_expires > now() \
         ORDER BY a.created_at, a.request_id",
    )
    .fetch_all(pool)
    .await?;
    let mut requests = Vec::with_capacity(rows.len());
    for (request_id, session, bot, turn, expires_at_ms, prompt) in rows {
        requests.push(View {
            request_id,
            session_id: session.to_string(),
            bot_id: bot.to_string(),
            turn: turn.to_string(),
            expires_at_ms,
            prompt: serde_json::from_str(&prompt).map_err(|_| Fault::Unavailable)?,
        });
    }
    Ok(Overview { requests })
}

/// A device's response to a card.
#[derive(Debug, PartialEq)]
struct Submission {
    request: String,
    /// `None` cancels.
    answers: Option<Answers>,
}

#[derive(Debug, PartialEq)]
struct Answers {
    /// The answer of each question by its ID.
    given: Value,
    /// `given` as compact JSON.
    text: String,
}

impl Submission {
    /// Checks the shape of a request body; whether the answers fit the
    /// questions only [`schema::validate`] tells.
    fn parse(body: &[u8]) -> Result<Self, Fault> {
        let Ok(Unique(Value::Object(mut body))) = serde_json::from_slice(body) else {
            return Err(Fault::Invalid);
        };
        let request = request_id(&mut body)?;
        let answers = match string(&mut body, "status")?.as_str() {
            CANCELLED => None,
            ANSWERED => Some(Answers::take(&mut body)?),
            _ => return Err(Fault::Invalid),
        };
        if !body.is_empty() {
            return Err(Fault::Invalid);
        }
        Ok(Self { request, answers })
    }
}

impl Answers {
    fn take(body: &mut Map<String, Value>) -> Result<Self, Fault> {
        let Some(Value::Object(given)) = body.remove("answers") else {
            return Err(Fault::Invalid);
        };
        let given = Value::Object(given);
        let text = given.to_string();
        if text.len() > MAX_ANSWERS {
            return Err(Fault::Invalid);
        }
        guard::check(&text)?;
        Ok(Self { given, text })
    }
}

fn request_id(body: &mut Map<String, Value>) -> Result<String, Fault> {
    let request = string(body, "request_id")?;
    let hex = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    if request.len() != 2 * ID_BYTES || !request.bytes().all(hex) {
        return Err(Fault::Invalid);
    }
    Ok(request)
}

fn string(body: &mut Map<String, Value>, name: &str) -> Result<String, Fault> {
    match body.remove(name) {
        Some(Value::String(text)) => Ok(text),
        _ => Err(Fault::Invalid),
    }
}

#[derive(Serialize)]
struct Acknowledged {
    ok: bool,
}

/// `POST /api/asking`.
pub(crate) async fn post(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let body = match read_json_bytes(request, MAX_BYTES).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let settled = async {
        let submission = Submission::parse(&body)?;
        settle(&state.pool, device, submission).await
    };
    match settled.await {
        Ok(()) => {
            state.events.notify();
            respond(StatusCode::OK, &Acknowledged { ok: true })
        }
        Err(fault) => http::fault(fault),
    }
}

/// Closes the card of `submission` for `device` while the turn that asked
/// runs; the first valid response wins.
async fn settle(pool: &PgPool, device: i64, submission: Submission) -> Result<(), Fault> {
    let Submission { request, answers } = submission;
    let (session, bot, turn): (i64, i64, i64) =
        sqlx::query_as("SELECT session_id, bot_id, turn FROM croffle.asking WHERE request_id = $1")
            .bind(&request)
            .fetch_optional(pool)
            .await?
            .ok_or(Fault::Invalid)?;
    let mut tx = pool.begin().await?;
    schedule::lock_devices(&mut tx, &[device]).await?;
    turn_runs(&mut *tx, session, bot, turn).await?;
    let (title, prompt): (String, String) = sqlx::query_as(
        "SELECT title, prompt FROM croffle.asking \
         WHERE request_id = $1 AND status = 'pending' AND expires_at > now() FOR UPDATE",
    )
    .bind(&request)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Conflict)?;
    let (status, summary, text) = match answers {
        None => (CANCELLED, String::new(), None),
        Some(Answers { given, text }) => {
            let prompt: Value = serde_json::from_str(&prompt).map_err(|_| Fault::Unavailable)?;
            let summary = schema::validate(&prompt, &given)?;
            (ANSWERED, summary, Some(text))
        }
    };
    sqlx::query(
        "UPDATE croffle.asking SET status = $2, answers = $3, closed_at = now() \
         WHERE request_id = $1",
    )
    .bind(&request)
    .bind(status)
    .bind(text)
    .execute(&mut *tx)
    .await?;
    let event = resolved(session, bot, resolution(&request, status, &title, &summary));
    events::append_in(&mut tx, device, event).await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const REQUEST: &str = "0123456789abcdef0123456789abcdef";

    fn parse(body: &Value) -> Result<Submission, Fault> {
        Submission::parse(body.to_string().as_bytes())
    }

    #[test]
    fn a_response_answers_or_cancels_and_carries_nothing_else() {
        let cancelled = parse(&json!({ "request_id": REQUEST, "status": "cancelled" }));
        assert_eq!(cancelled.expect("cancelled").answers, None);
        let answers = json!({ "a": { "state": "answered", "option": "x" } });
        let answered = json!({
            "request_id": REQUEST, "status": "answered", "answers": answers,
        });
        let given = parse(&answered).expect("answered").answers.expect("given");
        assert_eq!(given.given, answers);
        for bad in [
            json!({ "request_id": REQUEST, "status": "answered" }),
            json!({ "request_id": REQUEST, "status": "expired" }),
            json!({ "request_id": REQUEST, "status": "cancelled", "answers": answers }),
            json!({ "request_id": REQUEST, "status": "cancelled", "remember": ["a"] }),
            json!({ "request_id": REQUEST, "status": "answered", "answers": answers, "remember": ["a"] }),
            json!({ "request_id": REQUEST, "status": "answered", "answers": answers, "bot_id": 1 }),
            json!({ "request_id": REQUEST.to_uppercase(), "status": "cancelled" }),
            json!({ "status": "cancelled" }),
        ] {
            assert_eq!(parse(&bad), Err(Fault::Invalid), "{bad}");
        }
        let twice =
            format!(r#"{{"request_id":"{REQUEST}","status":"answered","status":"cancelled"}}"#);
        assert_eq!(Submission::parse(twice.as_bytes()), Err(Fault::Invalid));
    }

    #[test]
    fn answers_stay_within_their_limit() {
        let body = |length: usize| {
            json!({
                "request_id": REQUEST, "status": "answered",
                "answers": { "a": { "state": "answered", "value": "가".repeat(length) } },
            })
        };
        assert!(parse(&body(10_000)).is_ok());
        assert_eq!(parse(&body(11_000)), Err(Fault::Invalid));
    }

    #[test]
    fn a_deadline_is_a_whole_number_of_seconds_in_range() {
        assert_eq!(seconds(&json!({})), Ok(DEFAULT_SECONDS));
        assert_eq!(seconds(&json!({ "timeout_seconds": 1 })), Ok(1));
        assert_eq!(seconds(&json!({ "timeout_seconds": 1800 })), Ok(1800));
        for bad in [
            json!(0),
            json!(1801),
            json!(-1),
            json!(1.5),
            json!("60"),
            Value::Null,
        ] {
            let prompt = json!({ "timeout_seconds": bad });
            assert_eq!(seconds(&prompt), Err(Fault::Invalid), "{prompt}");
        }
    }

    /// A card can always close, whatever its texts look like together.
    #[test]
    fn a_resolution_always_passes_the_event_log() {
        let read = |text: &str| serde_json::from_str::<Value>(text).expect("JSON");
        let whole = read(&resolution(REQUEST, ANSWERED, "Which city?", "City: Seoul"));
        assert_eq!(whole["summary"], "City: Seoul");
        let secret = concat!("gh", "p_0123456789abcdefghijABCDEFGHIJ012345");
        let cut = read(&resolution(REQUEST, ANSWERED, "Which city?", secret));
        assert_eq!(
            (&cut["title"], &cut["summary"]),
            (&json!("Which city?"), &json!(""))
        );
        let long = "x".repeat(MAX_CHAT_TEXT_BYTES);
        for title in [secret, long.as_str()] {
            let bare = resolution(REQUEST, EXPIRED, title, "");
            assert!(guard::check(&bare).is_ok() && bare.len() <= MAX_CHAT_TEXT_BYTES);
            assert_eq!(read(&bare)["request_id"], REQUEST);
        }
    }

    #[test]
    fn only_the_exact_verb_asks() {
        assert_eq!(split("/ask {}"), Some("{}"));
        assert_eq!(split("/ask\n{}"), Some("{}"));
        for other in ["/ask", "/asking {}", " /ask {}", "/run /ask {}"] {
            assert_eq!(split(other), None, "{other}");
        }
    }
}
