//! `/ask`: a question card the AI shows the user in the middle of its turn,
//! answered inline or in a single continuation.
//!
//! Any running turn may ask, whatever started it. An answer is data for the
//! AI, never an approval, and reaches only the asking bot. A card of
//! a hidden channel session is shown and answered among the app's channel
//! approvals: for devices its `session_id` is `0`, as in its events (see
//! [`crate::events`]).
//!
//! A card is a row of `croffle.asking`, at most one open per turn. It is
//! stored together with an `ask_requested` event, whose text is the request
//! ID, and closed exactly once, together with an `ask_resolved` event, whose
//! text is `{"request_id","status","title","summary"}` and, for photo answers,
//! `image_count`; those two are the only events of an `/ask`. It closes as
//!
//! - `answered` or `cancelled` by the first valid response of any active
//!   device;
//! - `cancelled` when a device sends a message to the chat instead
//!   ([`dismiss`]);
//! - `expired` after an explicit `timeout_seconds` or `interrupted` if that
//!   timed turn ends first. Untimed cards survive the turn and a restart;
//! - `cancelled` when the user stops the turn ([`end`]).
//!
//! The engine itself asks one thing this way, whether to ask a friend whose
//! bot offered to (`people/questions.rs`). Such a card has a room and an
//! offer instead of a turn, a bot and a deadline. No call returns its answer,
//! and neither [`dismiss`] nor [`end`] closes it. Its events hold only its ID
//! and status.
//!
//! Answers stay until their consuming turn ends. The original call claims
//! them inline, or the automatic worker claims them with a new turn after
//! the original ends. Events carry only the summary. The consuming turn may use
//! `/ask {"op":"remember","request_id":…,"questions":[…]}` to
//! keep selected answers as preferences, without showing another card.
//!
//! - `GET /api/asking` answers `{"requests":[{"request_id","session_id",
//!   "bot_id","turn","expires_at_ms","prompt"}]}`, the open cards,
//!   oldest first, IDs as strings; `expires_at_ms` is null for no
//!   deadline. Cards containing a photo question appear separately in
//!   `photo_requests`; ordinary cards stay in `requests`. The engine's own
//!   cards are beside them in `cards`, those that closed lately included.
//! - `POST /api/asking` takes `{"request_id","status":"answered",
//!   "answers":{…}}` or
//!   `{"request_id","status":"cancelled"}` and answers `{"ok":true}`. An
//!   unknown ID or a malformed response is `invalid` and leaves the card
//!   open. Unusable uploads or an excessive combined size are `invalid_upload`,
//!   also leaving it open. A closed card is `conflict`, except an exact retry
//!   of a successful photo answer by the same active device.
//!
//! Both need `Authorization: Bearer <key>` of any active device.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use croffle_proto::{MAX_CHAT_TEXT_BYTES, v1};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{self, MissedTickBehavior};

use super::{Context, DECISION_POLL, Focus, Identity, MAX_JSON_ACTION, running};
use crate::Fault;
use crate::ai;
use crate::api::{device, read_json_bytes, respond};
use crate::auth::{Auth, Kind, lock_devices};
use crate::documents::{self, Unique};
use crate::events;
use crate::guard;
use crate::http;
use crate::images;
use crate::nodes::{Image, ToolOutput};
use crate::services::Services;

use crate::chat::{chain, preferences, room};
pub mod schema;

/// Largest accepted body of `POST /api/asking`, in bytes: the largest
/// answers with some room for JSON escapes the engine writes shorter.
pub const MAX_BYTES: usize = 64 * 1024;
/// Most bytes of the answers of one card, as compact JSON.
const MAX_ANSWERS: usize = 32 * 1024;
/// Most bytes of a stored prompt, as compact JSON.
const MAX_PROMPT: usize = 256 * 1024;
/// Separate account-wide budgets for hidden and owner-visible chats reserve
/// room for the owner's cards. Four MiB of prompts leaves ample JSON headroom.
const MAX_OPEN_SESSION: i64 = 48;
const MAX_OPEN_ACCOUNT: i64 = 128;
const MAX_OPEN_BYTES: i64 = 2 * 1024 * 1024;
/// Random bytes of a request ID.
const ID_BYTES: usize = 16;

pub const ANSWERED: &str = "answered";
/// The user dismissed the card, wrote a message instead or stopped the turn.
pub const CANCELLED: &str = "cancelled";
const EXPIRED: &str = "expired";
/// The turn, or the chat with a friend's bot, ended before anyone answered.
pub const INTERRUPTED: &str = "interrupted";

/// What the AI is told while another card of its turn is open.
const OCCUPIED: &str = "error: conflict. Another card of yours is still open. Wait for its \
result, and put questions that do not depend on each other into one /ask.";

/// The JSON after the verb of an `/ask` action.
pub fn split(action: &str) -> Option<&str> {
    let (verb, body) = action.split_once(char::is_whitespace)?;
    (verb == "/ask").then_some(body)
}

/// Newline-joined, validated submitted prose eligible for user mentions.
/// Card text, choices, files, photos and structured values confer no access.
pub fn mention_text(card: &str, answers: &str) -> Result<String, Fault> {
    if card.len() > MAX_PROMPT || answers.len() > MAX_ANSWERS {
        return Err(Fault::Invalid);
    }
    let Unique(card) = serde_json::from_str(card).map_err(|_| Fault::Invalid)?;
    let Unique(answers) = serde_json::from_str(answers).map_err(|_| Fault::Invalid)?;
    schema::mention_text(&card, &answers)
}

// Fence before dispatch. Only an inherited continuation refuses an
// identical successful or uncertain call.
#[derive(Default)]
pub(super) struct Effects {
    calls: Vec<u8>,
    inherited: usize,
    read_only: bool,
}

impl Focus {
    /// An interrupted-unknown report may inspect evidence, never act again.
    pub fn recovery_read_only(&mut self) {
        self.effects.get_mut().read_only = true;
    }

    pub fn resume_after(&mut self, calls: &[u8]) {
        let effects = self.effects.get_mut();
        effects.calls.extend_from_slice(calls);
        effects.inherited = calls.len();
    }
}

impl Effects {
    // Serialize snapshots with the card insert and with each other, but
    // never hold the lock while the tool actually runs.
    async fn checkpoint(&self, context: &Context<'_>) -> Result<(), Fault> {
        crate::chat::recovery::fence(
            context.pool,
            context.session,
            context.bot,
            context.turn,
            &self.calls,
        )
        .await
    }
}

pub(super) async fn before_effect(
    context: &Context<'_>,
    focus: &Focus,
    id: Identity,
) -> Result<(), Fault> {
    let mut effects = focus.effects.lock().await;
    if effects.calls[..effects.inherited]
        .chunks_exact(id.len())
        .any(|old| old == id)
    {
        return Err(Fault::Conflict);
    }
    if effects.calls.len() + id.len() > crate::chat::recovery::MAX_CALL_BYTES {
        return Err(Fault::Limited);
    }
    effects.calls.extend_from_slice(&id);
    effects.checkpoint(context).await
}

/// Remove one failed attempt, preserving any identical successful call.
/// Checkpointing still sets restart_blocked even if no digests remain.
pub(super) async fn failed_effect(
    context: &Context<'_>,
    focus: &Focus,
    id: Identity,
) -> Result<(), Fault> {
    let mut effects = focus.effects.lock().await;
    if let Some(index) = effects
        .calls
        .chunks_exact(id.len())
        .rposition(|old| old == id)
    {
        let start = index * id.len();
        effects.calls.drain(start..start + id.len());
        effects.checkpoint(context).await?;
    }
    Ok(())
}

/// Unlike scheduling lanes or MCP read hints, this small allowlist is an
/// execution restriction. Unknown and malformed tools fail closed; commands,
/// browsers, settings, channels, MCP calls and all approval paths stay blocked.
pub(super) async fn recovery_allows(focus: &Focus, action: &str) -> bool {
    if !focus.effects.lock().await.read_only {
        return true;
    }
    let Some((verb, body)) = action.split_once(char::is_whitespace) else {
        return false;
    };
    if verb == "/read" || verb.starts_with("/read@") {
        return true;
    }
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return false;
    };
    let Some(op) = value.get("op").and_then(Value::as_str) else {
        return false;
    };
    match verb {
        "/history" | "/files" => matches!(op, "list" | "read" | "search"),
        "/doc" => matches!(op, "read" | "search" | "context" | "history"),
        "/thread" => op == "read",
        "/nodes" => op == "list",
        "/job" => matches!(op, "list" | "read"),
        "/acp" => matches!(op, "list" | "detail" | "body"),
        "/bots" => matches!(op, "list" | "status" | "read"),
        _ => false,
    }
}

/// Remembers selected answers to an earlier card and answers `{"ok":true}`, or
/// shows the card of `body` in the turn's chat and waits until it closes;
/// answers `{"request_id","status"}`, with `answers` once answered, or a
/// text that starts with `error: ` when no card may be shown. A claimed photo
/// answer includes its images in order, never as a screen observation.
///
/// Faults: `Invalid` for a malformed or credential-shaped request or an
/// ineligible answer, `Limited` for a request too large, `Conflict` once the
/// turn is no longer running, and `Unauthorized` for a revoked device.
pub(super) async fn execute(
    context: &Context<'_>,
    focus: &Focus,
    body: &str,
) -> Result<ToolOutput, Fault> {
    if body.len() > MAX_JSON_ACTION || body.contains('\0') {
        return Err(Fault::Invalid);
    }
    let auth = Auth::new(context.pool.clone());
    auth.check(context.device, Kind::Device).await?;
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
        if documents::forbids_memory(context.pool, context.turn).await? {
            return Ok(super::NO_MEMORY.to_owned().into());
        }
        remember(context, &request, &questions).await?;
        return Ok(r#"{"ok":true}"#.to_owned().into());
    }
    let prompt = schema::prepare(context, fields).await?;
    // Subscribe before asking so that no answer is missed.
    let mut wakes = context.events.subscribe();
    let mut subscribed = true;
    let Some(request) = request(context, focus, &prompt).await? else {
        return Ok(OCCUPIED.to_owned().into());
    };
    // Keep quick answers in the calling CLI. A person away from the app
    // must not tie up a provider process or an automatic-work slot.
    let mut poll = time::interval(DECISION_POLL);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        type Waiting = (
            String,
            Option<String>,
            Option<bool>,
            bool,
            Option<i64>,
            Option<i32>,
        );
        let (status, answers, due, waited, answer_cursor, image_count): Waiting = sqlx::query_as(
            "SELECT status, answers, expires_at <= now(), created_at <= now() - interval '60 seconds', \
                 answer_cursor, CASE WHEN photo_replay_digest IS NOT NULL THEN \
                     (SELECT e.image_count FROM croffle.events e WHERE e.cursor = a.answer_cursor) END \
             FROM croffle.asking a WHERE request_id = $1",
        )
        .bind(&request)
        .fetch_one(context.pool)
        .await?;
        match (status.as_str(), answers) {
            ("pending", _) if due.is_none() && waited => {
                return Ok(json!({
                    "request_id": request, "status": "pending",
                    "instruction": "End this turn now. The answer will resume your work. Do not repeat actions."
                }).to_string().into());
            }
            ("pending", _) => {}
            (ANSWERED, Some(answers)) => {
                let answers: Value =
                    serde_json::from_str(&answers).map_err(|_| Fault::Unavailable)?;
                let text = schema::mention_text(&prompt, &answers)?;
                let references =
                    room::answer_references(context.pool, context.session, &text).await?;
                let mut result = json!({
                    "request_id": request, "status": ANSWERED
                });
                result["answers"] = answers;
                if !references.is_empty() {
                    result["references"] = Value::String(references);
                }
                let mut output = ToolOutput::from(result.to_string());
                if let Some(count) = image_count {
                    // Load before holding a transaction: even a one-connection
                    // pool must work, and a failed load must not claim the answer.
                    let cursor = answer_cursor.ok_or(Fault::Unavailable)?;
                    let pictures = images::load(context.pool, cursor).await?;
                    if pictures.len() as i32 != count {
                        return Err(Fault::Unavailable);
                    }
                    output.images = pictures
                        .into_iter()
                        .map(|picture| {
                            Ok(Image {
                                mime: images::known(picture.mime()).ok_or(Fault::Unavailable)?,
                                data: STANDARD.encode(picture.bytes()),
                            })
                        })
                        .collect::<Result<_, Fault>>()?;
                }
                let mut tx = context.pool.begin().await?;
                running(&mut *tx, context).await?;
                let claim = sqlx::query(concat!(
                    "UPDATE croffle.asking SET resume_turn = turn, prior_calls = '' \
                     WHERE request_id = $1 AND resume_turn IS NULL AND answers IS NOT NULL AND ",
                    chain::origin_live!("origin"),
                ))
                .bind(&request)
                .execute(&mut *tx)
                .await?;
                if claim.rows_affected() != 1 {
                    return Err(Fault::Conflict);
                }
                tx.commit().await?;
                return Ok(output);
            }
            // The turn ended, and the answers went with it.
            (ANSWERED, None) => return Err(Fault::Conflict),
            (closed, _) => {
                return Ok(json!({ "request_id": request, "status": closed })
                    .to_string()
                    .into());
            }
        }
        if due == Some(true) {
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

/// Only the consuming turn may select answers, and only from the validated
/// submission still held for that turn. Never take answer content from the AI.
async fn remember(context: &Context<'_>, request: &str, questions: &[String]) -> Result<(), Fault> {
    let mut tx = context.pool.begin().await?;
    lock_devices(&mut tx, &[context.device]).await?;
    running(&mut *tx, context).await?;
    // Serialize saves for this bot so concurrent chats respect the same cap.
    let (prompt, answers): (String, String) = sqlx::query_as(
        "SELECT a.prompt, a.answers FROM croffle.asking a \
         JOIN croffle.bots b ON b.id = a.bot_id \
         WHERE a.request_id = $1 AND a.session_id = $2 AND a.bot_id = $3 \
           AND a.resume_turn = $4 AND EXISTS (SELECT 1 FROM croffle.events t \
               WHERE t.cursor = $4 AND t.actor_id = $5) \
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
    preferences::remember(
        &mut tx,
        context.bot,
        context.session,
        &prompt,
        &answers,
        questions,
    )
    .await?;
    tx.commit().await?;
    context.events.notify_of("answer_saved");
    Ok(())
}

/// Stores the card of `prompt` with its `ask_requested` event and answers
/// its ID; `None` while another card of the turn is open.
async fn request(
    context: &Context<'_>,
    focus: &Focus,
    prompt: &Value,
) -> Result<Option<String>, Fault> {
    let seconds = prompt["timeout_seconds"].as_i64();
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
    let checkpoint = if seconds.is_none() {
        Some(focus.effects.lock().await)
    } else {
        None
    };
    let mut tx = context.pool.begin().await?;
    // Serialize admission across sessions of this account, not just this turn.
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('croffle.asking:' || croffle.workspace(), 0))",
    )
    .execute(&mut *tx)
    .await?;
    running(&mut *tx, context).await?;
    let (session_count, account_count, bytes): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE a.session_id = $1), count(*), \
             coalesce(sum(octet_length(a.prompt)), 0)::bigint \
         FROM croffle.asking a JOIN croffle.sessions s ON s.id = a.session_id \
         WHERE a.status = 'pending' AND a.turn IS NOT NULL \
           AND s.channel_only = (SELECT channel_only FROM croffle.sessions WHERE id = $1)",
    )
    .bind(context.session)
    .fetch_one(&mut *tx)
    .await?;
    if session_count >= MAX_OPEN_SESSION
        || account_count >= MAX_OPEN_ACCOUNT
        || bytes + text.len() as i64 > MAX_OPEN_BYTES
    {
        return Err(Fault::Limited);
    }
    let prior = checkpoint
        .as_ref()
        .map_or(&[][..], |effects| effects.calls.as_slice());
    // No later than the turn itself has to end. One that got more time, as
    // another account took over, is past that: then only the wait counts.
    let stored = sqlx::query(
        "INSERT INTO croffle.asking \
         (request_id, session_id, bot_id, turn, requested_by, title, prompt, prior_calls, expires_at, origin) \
         SELECT $1, $2, $3, $4, $5, $6, $7, $10, CASE WHEN $8::bigint IS NOT NULL \
             THEN least(now() + $8 * interval '1 second', CASE WHEN t.ends > now() THEN t.ends END) END, \
             (SELECT origin FROM croffle.turn_chains WHERE turn = $4) \
         FROM (SELECT to_timestamp(created_at_ms / 1000.0) + $9 * interval '1 second' AS ends \
               FROM croffle.events WHERE cursor = $4) t \
         ON CONFLICT (workspace_id, turn) WHERE status = 'pending' DO NOTHING",
    )
    .bind(&request)
    .bind(context.session)
    .bind(context.bot)
    .bind(context.turn)
    .bind(context.device)
    .bind(title)
    .bind(text)
    .bind(seconds)
    .bind(ai::MAX.as_secs() as i64)
    .bind(prior)
    .execute(&mut *tx)
    .await?;
    if stored.rows_affected() == 0 {
        return Ok(None);
    }
    let event = context.event("ask_requested", 0, &request);
    events::append_in(&mut tx, context.device, event).await?;
    tx.commit().await?;
    // The scheduler starts the next call only after began().
    drop(checkpoint);
    context.events.notify();
    context.began(0);
    Ok(Some(request))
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
    let text = resolution(request, EXPIRED, &title, "", 0);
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
pub async fn dismiss(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    session: i64,
) -> Result<(), Fault> {
    // One past its deadline is left to expire.
    let closed: Vec<(String, i64, String)> = sqlx::query_as(
        "UPDATE croffle.asking SET status = $2, closed_at = now(), prior_calls = '' \
         WHERE session_id = $1 AND turn IS NOT NULL AND status = 'pending' \
             AND (expires_at IS NULL OR expires_at > now()) \
         RETURNING request_id, bot_id, title",
    )
    .bind(session)
    .bind(CANCELLED)
    .fetch_all(&mut **tx)
    .await?;
    for (request, bot, title) in closed {
        let text = resolution(&request, CANCELLED, &title, "", 0);
        events::append_in(tx, device, resolved(session, bot, text)).await?;
    }
    Ok(())
}

/// Stop closes this turn's card; ordinary endings close timed cards only.
/// Never sweep an older untimed card or an answer still awaiting delivery.
/// The caller holds the session row and notifies after commit.
pub async fn end(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    turn: i64,
    status: &str,
) -> Result<(), Fault> {
    let closed: Vec<(String, i64, i64, String)> = sqlx::query_as(
        "UPDATE croffle.asking a SET status = $3, closed_at = now(), prior_calls = '' \
         FROM croffle.sessions s \
         WHERE a.session_id = $1 AND a.status = 'pending' AND s.id = a.session_id \
           AND ((a.turn = $2 AND ($3 = 'cancelled' OR s.cancel_requested)) \
               OR (a.expires_at IS NOT NULL AND (a.turn = $2 OR (a.turn < $2 \
                   AND a.turn IS DISTINCT FROM s.ai_turn AND NOT a.turn = ANY (s.parallel_turns))))) \
         RETURNING a.request_id, a.bot_id, a.requested_by, a.title",
    )
    .bind(session)
    .bind(turn)
    .bind(status)
    .fetch_all(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE croffle.asking SET answers = NULL, prior_calls = '' \
         WHERE session_id = $1 AND answers IS NOT NULL \
           AND (resume_turn = $2 OR (turn = $2 AND resume_turn IS NULL \
                AND (expires_at IS NOT NULL OR $3 = 'cancelled')))",
    )
    .bind(session)
    .bind(turn)
    .bind(status)
    .execute(&mut **tx)
    .await?;
    for (request, bot, device, title) in closed {
        let text = resolution(&request, status, &title, "", 0);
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
fn resolution(
    request: &str,
    status: &str,
    title: &str,
    summary: &str,
    image_count: usize,
) -> String {
    let text = |title: &str, summary: &str| {
        let mut text = json!({
            "request_id": request, "status": status, "title": title, "summary": summary,
        });
        if image_count > 0 {
            text["image_count"] = json!(image_count);
        }
        text.to_string()
    };
    [(title, summary), (title, "")]
        .into_iter()
        .map(|(title, summary)| text(title, summary))
        .find(|text| text.len() <= MAX_CHAT_TEXT_BYTES && guard::check(text).is_ok())
        .unwrap_or_else(|| text("", ""))
}

/// The text of the event that closes a card of the engine.
pub fn closed(request: &str, status: &str) -> String {
    resolution(request, status, "", "", 0)
}

/// ID of the one question of a card of the engine.
const YES_OR_NO: &str = "yes";

/// Title and stored prompt of a card of the engine: `title`, of at most a
/// line, and what comes of a yes. Nothing else can answer it: no other choice,
/// no words, and neither side is recommended.
pub fn yes_or_no(title: String, note: &str) -> (String, String) {
    let prompt = json!({
        "title": title,
        "presentation": "quick_reply",
        "questions": [{
            "id": YES_OR_NO,
            "type": "boolean",
            "title": format!("{title} {note}"),
            "required": true,
        }],
    });
    (title, prompt.to_string())
}

#[derive(Serialize)]
struct Overview {
    requests: Vec<View>,
    photo_requests: Vec<View>,
    cards: Vec<Card>,
}

/// A card of the engine itself as a page gets it.
#[derive(Serialize)]
pub struct Card {
    pub request_id: String,
    /// The chat that shows it.
    pub session_id: String,
    pub room: String,
    pub offer: String,
    /// The person to ask, and their bot that offers it.
    pub name: String,
    pub bot: String,
    /// Whether everyone in the room will see the answer.
    pub shared: bool,
    pub question: String,
    /// `open`, `waiting` for that person, `answered`, `not_asked`, or `closed`
    /// when the chat ended first.
    pub state: &'static str,
}

/// One open card as `GET` answers it.
#[derive(Serialize)]
struct View {
    request_id: String,
    session_id: String,
    bot_id: String,
    turn: String,
    expires_at_ms: Option<i64>,
    prompt: Value,
}

/// `GET /api/asking`.
pub async fn get(State(state): State<Services>, headers: HeaderMap) -> Response {
    let read = async {
        device(&state, &headers).await?;
        overview(&state).await
    };
    match read.await {
        Ok(overview) => respond(StatusCode::OK, &overview),
        Err(fault) => http::fault(fault),
    }
}

/// All open bot cards. One of a hidden session does not
/// name it.
async fn overview(state: &Services) -> Result<Overview, Fault> {
    type Open = (String, i64, i64, i64, Option<i64>, String);
    let rows: Vec<Open> = sqlx::query_as(
        "SELECT a.request_id, CASE WHEN s.channel_only THEN 0 ELSE a.session_id END, \
             a.bot_id, a.turn, \
             floor(extract(epoch FROM a.expires_at) * 1000)::bigint, a.prompt \
         FROM croffle.asking a JOIN croffle.sessions s ON s.id = a.session_id \
         WHERE a.status = 'pending' AND a.turn IS NOT NULL \
           AND NOT (s.cancel_requested AND (a.turn IS NOT DISTINCT FROM s.ai_turn OR a.turn = ANY(s.parallel_turns))) \
           AND (a.expires_at IS NULL OR (a.expires_at > now() AND s.lease_expires > now() \
               AND (a.turn = s.ai_turn OR a.turn = ANY(s.parallel_turns)))) \
         ORDER BY a.created_at, a.request_id",
    )
    .fetch_all(&state.pool)
    .await?;
    let mut requests = Vec::new();
    let mut photo_requests = Vec::new();
    for (request_id, session, bot, turn, expires_at_ms, prompt) in rows {
        let prompt: Value = serde_json::from_str(&prompt).map_err(|_| Fault::Unavailable)?;
        let photo = prompt["questions"]
            .as_array()
            .is_some_and(|questions| questions.iter().any(|question| question["type"] == "photo"));
        let view = View {
            request_id,
            session_id: session.to_string(),
            bot_id: bot.to_string(),
            turn: turn.to_string(),
            expires_at_ms,
            prompt,
        };
        if photo {
            photo_requests.push(view);
        } else {
            requests.push(view);
        }
    }
    let cards = super::engine()?.cards(&state.pool).await?;
    Ok(Overview {
        requests,
        photo_requests,
        cards,
    })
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

enum SubmissionFault {
    Fault(Fault),
    InvalidUpload,
}

impl From<Fault> for SubmissionFault {
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

impl From<sqlx::Error> for SubmissionFault {
    fn from(error: sqlx::Error) -> Self {
        Self::Fault(error.into())
    }
}

/// A replay is tied to the complete original answer, its card and the active
/// answering device. Keep only this digest, never the consumed upload IDs.
fn photo_digest(device: i64, request: &str, answers: &Answers) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(b"croffle.asking.photo.v1\0");
    digest.update(device.to_be_bytes());
    digest.update(request.as_bytes());
    digest.update(answers.text.as_bytes());
    digest.finalize().into()
}

/// `POST /api/asking`.
pub async fn post(State(state): State<Services>, request: Request) -> Response {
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
        settle(&state, device, submission).await
    };
    match settled.await {
        Ok(()) => {
            state.events.notify();
            respond(StatusCode::OK, &Acknowledged { ok: true })
        }
        Err(SubmissionFault::Fault(fault)) => http::fault(fault),
        Err(SubmissionFault::InvalidUpload) => {
            http::json(StatusCode::BAD_REQUEST, r#"{"error":"invalid_upload"}"#)
        }
    }
}

/// Serialize with Stop, dismissal, turn cleanup and recovery in session →
/// card order. The first valid response, including a late one, wins.
async fn settle(
    state: &Services,
    device: i64,
    submission: Submission,
) -> Result<(), SubmissionFault> {
    let Submission { request, answers } = submission;
    let pool = &state.pool;
    let (session, bot, turn, prompt): (i64, Option<i64>, Option<i64>, String) = sqlx::query_as(
        "SELECT session_id, bot_id, turn, prompt FROM croffle.asking WHERE request_id = $1",
    )
    .bind(&request)
    .fetch_optional(pool)
    .await?
    .ok_or(Fault::Invalid)?;
    let (Some(bot), Some(turn)) = (bot, turn) else {
        let confirmed = confirmed(&prompt, answers)?;
        return super::engine()?
            .answer(state, device, &request, confirmed)
            .await
            .map_err(Into::into);
    };
    let mut tx = pool.begin().await?;
    lock_devices(&mut tx, &[device]).await?;
    let (live, cancelled): (bool, bool) = sqlx::query_as(
        "SELECT (ai_turn IS NOT DISTINCT FROM $2 OR $2 = ANY(parallel_turns)) \
             AND coalesce(lease_expires > now(), false), \
             cancel_requested AND (ai_turn IS NOT DISTINCT FROM $2 OR $2 = ANY(parallel_turns)) \
         FROM croffle.sessions WHERE id = $1 FOR SHARE",
    )
    .bind(session)
    .bind(turn)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Conflict)?;
    type CardState = (String, String, String, bool, Option<Vec<u8>>, bool);
    let (title, prompt, current, eligible, replay, authorized): CardState =
        sqlx::query_as(concat!(
            "SELECT title, prompt, status, \
             (expires_at IS NULL OR ($2 AND expires_at > now())), photo_replay_digest, ",
            chain::origin_live!("a.origin"),
            " FROM croffle.asking a WHERE request_id = $1 FOR UPDATE",
        ))
        .bind(&request)
        .bind(live)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Fault::Conflict)?;
    if current != "pending" {
        if let (Some(replay), Some(answers)) = (replay, answers.as_ref())
            && replay.as_slice() == photo_digest(device, &request, answers)
        {
            return Ok(());
        }
        return Err(Fault::Conflict.into());
    }
    if !authorized {
        sqlx::query(
            "UPDATE croffle.asking SET status = 'interrupted', closed_at = now(), \
                 answers = NULL, prior_calls = '' WHERE request_id = $1",
        )
        .bind(&request)
        .execute(&mut *tx)
        .await?;
        let event = resolved(
            session,
            bot,
            resolution(&request, INTERRUPTED, &title, "", 0),
        );
        events::append_in(&mut tx, device, event).await?;
        tx.commit().await?;
        state.events.notify();
        return Err(Fault::Conflict.into());
    }
    if !eligible || cancelled {
        return Err(Fault::Conflict.into());
    }
    let (status, summary, text, ids, replay) = match answers {
        None => (CANCELLED, String::new(), None, Vec::new(), None),
        Some(mut answers) => {
            let prompt: Value = serde_json::from_str(&prompt).map_err(|_| Fault::Unavailable)?;
            let summary = schema::validate(&prompt, &answers.given)?;
            let ids = schema::take_photos(&prompt, &mut answers.given)?;
            let replay = (!ids.is_empty()).then(|| photo_digest(device, &request, &answers));
            let text = if ids.is_empty() {
                answers.text
            } else {
                answers.given.to_string()
            };
            (ANSWERED, summary, Some(text), ids, replay)
        }
    };
    let mut event = resolved(
        session,
        bot,
        resolution(&request, status, &title, &summary, ids.len()),
    );
    event.image_count = ids.len() as u32;
    let event = events::append_in(&mut tx, device, event).await?;
    if let Err(fault) = images::attach(&mut tx, device, event.cursor, &ids).await {
        return Err(match fault {
            Fault::Invalid => SubmissionFault::InvalidUpload,
            other => other.into(),
        });
    }
    sqlx::query(
        "UPDATE croffle.asking SET status = $2, answers = $3, closed_at = now(), answer_cursor = $4, \
             prior_calls = CASE WHEN $3 IS NULL THEN '' ELSE prior_calls END, photo_replay_digest = $5 \
         WHERE request_id = $1",
    )
    .bind(&request)
    .bind(status)
    .bind(&text)
    .bind(text.is_some().then_some(event.cursor))
    .bind(replay.as_ref().map(|digest| digest.as_slice()))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The yes or no of `answers` to a card of the engine, which only those two
/// close.
fn confirmed(prompt: &str, answers: Option<Answers>) -> Result<bool, Fault> {
    let Answers { given, .. } = answers.ok_or(Fault::Invalid)?;
    let prompt: Value = serde_json::from_str(prompt).map_err(|_| Fault::Unavailable)?;
    schema::validate(&prompt, &given)?;
    given[YES_OR_NO]["value"].as_bool().ok_or(Fault::Invalid)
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

    /// A card can always close, whatever its texts look like together.
    #[test]
    fn a_resolution_always_passes_the_event_log() {
        let read = |text: &str| serde_json::from_str::<Value>(text).expect("JSON");
        let whole = read(&resolution(
            REQUEST,
            ANSWERED,
            "Which city?",
            "City: Seoul",
            0,
        ));
        assert_eq!(whole["summary"], "City: Seoul");
        let secret = concat!("gh", "p_0123456789abcdefghijABCDEFGHIJ012345");
        let cut = read(&resolution(REQUEST, ANSWERED, "Which city?", secret, 0));
        assert_eq!(
            (&cut["title"], &cut["summary"]),
            (&json!("Which city?"), &json!(""))
        );
        let long = "x".repeat(MAX_CHAT_TEXT_BYTES);
        for title in [secret, long.as_str()] {
            let bare = resolution(REQUEST, EXPIRED, title, "", 0);
            assert!(guard::check(&bare).is_ok() && bare.len() <= MAX_CHAT_TEXT_BYTES);
            assert_eq!(read(&bare)["request_id"], REQUEST);
        }
    }

    #[test]
    fn the_card_of_the_engine_takes_a_yes_or_a_no_and_nothing_else() {
        let (title, prompt) = yes_or_no("Ask Joon?".to_owned(), "This shares your name.");
        assert_eq!(title, "Ask Joon?");
        let answers = |answer: &Value| {
            let body = json!({
                "request_id": REQUEST, "status": "answered", "answers": { "yes": answer },
            });
            parse(&body).expect("submission").answers
        };
        for value in [true, false] {
            let given = answers(&json!({ "state": "answered", "value": value }));
            assert_eq!(confirmed(&prompt, given), Ok(value));
        }
        for bad in [
            json!({ "state": "answered", "value": "yes" }),
            json!({ "state": "answered", "other": "Later" }),
            json!({ "state": "delegated" }),
            json!({ "state": "skipped" }),
        ] {
            assert_eq!(
                confirmed(&prompt, answers(&bad)),
                Err(Fault::Invalid),
                "{bad}"
            );
        }
        assert_eq!(confirmed(&prompt, None), Err(Fault::Invalid));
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
