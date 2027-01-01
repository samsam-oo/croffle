//! How often a bot asks the user, and the answers it keeps as preferences.
//!
//! The mode ([`Asking`]) is the setting `bot.<id>.asking`. It only guides the
//! model (module `ai::context`) and never decides an approval.
//!
//! The bot can select answers after receiving them. This is separate from
//! automatic learning, documents, and search. An answer is kept in
//! words, option labels instead of the IDs of its card, in
//! `croffle.asking_preferences`. Saving a new answer under the same card
//! and question titles replaces the old one. Any turn that may ask may keep
//! answers for its bot, and every turn in a direct chat of that bot gets them
//! back ([`load`]), whatever started it. A group, or a chat where the bot is
//! only a guest, gets none by itself.
//!
//! Routes (an active paired device only; bodies as in [`crate::api`]):
//!
//! - `GET /api/ai/asking` answers `{"bots":[{"bot_id":n,"mode":
//!   "autonomous"|"balanced"|"collaborative"}]}`, every bot in ID order,
//!   `balanced` without a stored mode;
//! - `POST /api/ai/asking` `{"bot_id":n,"mode":"…"}` stores the mode of an
//!   existing bot, and `{"bot_id":n,"forget":true}` deletes every answer it
//!   remembers. Both answer `{"ok":true}`; anything else, both at once
//!   included, is `invalid`.

use crate::db::PgPool;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Row, Transaction};

use crate::Fault;
use crate::api::{device, read_json, respond};
use crate::services::Services;
use crate::settings::{self, Asking, present};
use crate::{guard, http};

/// Longest answer that can be remembered, in bytes of its compact JSON as
/// submitted.
const MAX_ANSWER: usize = 2048;
/// Longest remembered answer in words, in bytes of its compact JSON.
const MAX_WORDS: usize = 4096;
/// Most answers a bot remembers; the oldest go first.
const MAX_KEPT: i64 = 64;
/// Most bytes of the answers one turn gets, the newest that fit.
const MAX_LINE: usize = 8 * 1024;

#[derive(Serialize)]
struct Listing {
    bots: Vec<BotAsking>,
}

#[derive(Serialize)]
struct BotAsking {
    bot_id: i64,
    mode: Asking,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub bot_id: i64,
    #[serde(default, deserialize_with = "present")]
    pub mode: Option<Asking>,
    #[serde(default, deserialize_with = "present")]
    pub forget: Option<bool>,
}

/// `GET /api/ai/asking`.
pub async fn get(State(state): State<Services>, headers: HeaderMap) -> Response {
    let listed = async {
        device(&state, &headers).await?;
        settings::every_asking(&state.pool).await
    };
    match listed.await {
        Ok(rows) => {
            let bots = rows
                .into_iter()
                .map(|(bot_id, mode)| BotAsking { bot_id, mode })
                .collect();
            respond(StatusCode::OK, &Listing { bots })
        }
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/ai/asking`.
pub async fn set(State(state): State<Services>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let change: Change = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let changed = match (change.mode, change.forget) {
        (Some(mode), None) => store(&state, device, change.bot_id, mode).await,
        (None, Some(true)) => forget(&state.pool, change.bot_id, None).await,
        _ => Err(Fault::Invalid),
    };
    match changed {
        Ok(()) => respond(StatusCode::OK, &json!({"ok": true})),
        Err(fault) => http::fault(fault),
    }
}

async fn store(state: &Services, device: i64, bot: i64, mode: Asking) -> Result<(), Fault> {
    let value = serde_json::to_value(mode).map_err(|_| Fault::Unavailable)?;
    let mut tx = state.pool.begin().await?;
    settings::put(&mut tx, device, &settings::asking_key(bot), &value, false).await?;
    tx.commit().await?;
    state.events.notify();
    Ok(())
}

// A cursor names a particular save, not just the question. A stale delete
// cannot erase a replacement. The fixed-width UTC prefix sorts newest first.
macro_rules! answer_id {
    () => {
        "(to_char(saved_at AT TIME ZONE 'UTC', 'YYYYMMDDHH24MISSUS') || encode(key, 'hex')) COLLATE \"C\""
    };
}

fn valid_id(id: &str) -> bool {
    id.len() == 84 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    bot_id: i64,
    limit: Option<u8>,
    before: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delete {
    bot_id: i64,
    id: String,
}

pub async fn list(State(state): State<Services>, request: Request) -> Response {
    if let Err(fault) = device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let page = match read_json(request).await {
        Ok(page) => page,
        Err(response) => return response,
    };
    match answers(&state.pool, page).await {
        Ok(body) => respond(StatusCode::OK, &body),
        Err(fault) => http::fault(fault),
    }
}

async fn answers(pool: &PgPool, page: Page) -> Result<Value, Fault> {
    let limit = page.limit.unwrap_or(20);
    if !(1..=32).contains(&limit) || page.before.as_deref().is_some_and(|id| !valid_id(id)) {
        return Err(Fault::Invalid);
    }
    exists(pool, page.bot_id).await?;
    let rows = sqlx::query(concat!(
        "WITH saved AS (SELECT p.*, ", answer_id!(), " AS id \
         FROM croffle.asking_preferences p WHERE p.bot_id = $1) \
         SELECT p.id, p.topic, p.question, p.answer, n.total, \
             floor(extract(epoch FROM p.saved_at) * 1000)::bigint AS saved_at_ms, s.id AS session_id \
         FROM (SELECT count(*) AS total FROM saved) n \
         LEFT JOIN saved p ON $2::text IS NULL OR p.id < $2 \
         LEFT JOIN croffle.sessions s ON s.id = p.session_id AND NOT s.channel_only \
         ORDER BY p.id DESC LIMIT $3"
    ))
    .bind(page.bot_id)
    .bind(page.before)
    .bind(i64::from(limit) + 1)
    .fetch_all(pool)
    .await?;
    let mut items = Vec::with_capacity(rows.len());
    let more = rows.len() > usize::from(limit);
    let mut total = 0_i64;
    for row in rows.into_iter().take(usize::from(limit)) {
        total = row.try_get("total")?;
        let Some(id) = row.try_get::<Option<String>, _>("id")? else {
            break;
        };
        let topic: String = row.try_get("topic")?;
        let question: String = row.try_get("question")?;
        let mut answer: Value = row.try_get("answer")?;
        if sensitive(&topic, &question, &answer) {
            answer = Value::from(guard::WITHHELD);
        }
        items.push(json!({
            "id": id,
            "topic": guard::withhold(topic),
            "question": guard::withhold(question),
            "answer": answer,
            "saved_at_ms": row.try_get::<i64, _>("saved_at_ms")?,
            "session_id": row.try_get::<Option<i64>, _>("session_id")?,
        }));
    }
    let next = items.last().filter(|_| more).map(|item| &item["id"]);
    let mut response = json!({"next":next, "total":total});
    response["answers"] = Value::Array(items);
    Ok(response)
}

// Older cards may have asked for a one-time sign-in code. It is valid
// input to a live card, not a lasting preference.
fn sensitive(topic: &str, question: &str, answer: &Value) -> bool {
    let mut label = format!("{topic} {question}").to_lowercase();
    if label
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word == "otp")
    {
        return true;
    }
    label.retain(|c| c.is_alphanumeric());
    [
        "verificationcode",
        "onetimecode",
        "logincode",
        "signincode",
        "2fa",
        "인증번호",
        "인증코드",
        "일회용",
        "로그인코드",
    ]
    .iter()
    .any(|word| label.contains(word))
        || guard::check_shown(&answer.to_string()).is_err()
        || guard::check_shown(&format!("{question}: {answer}")).is_err()
}

pub async fn delete(State(state): State<Services>, request: Request) -> Response {
    if let Err(fault) = device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let change: Delete = match read_json(request).await {
        Ok(change) => change,
        Err(response) => return response,
    };
    if !valid_id(&change.id) {
        return http::fault(Fault::Invalid);
    }
    match forget(&state.pool, change.bot_id, Some(&change.id)).await {
        Ok(()) => respond(StatusCode::OK, &json!({"ok":true})),
        Err(fault) => http::fault(fault),
    }
}

async fn exists(pool: &PgPool, bot: i64) -> Result<(), Fault> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.bots WHERE id = $1)")
            .bind(bot)
            .fetch_one(pool)
            .await?;
    if !exists {
        return Err(Fault::Invalid);
    }
    Ok(())
}

async fn forget(pool: &PgPool, bot: i64, id: Option<&str>) -> Result<(), Fault> {
    exists(pool, bot).await?;
    sqlx::query(concat!(
        "DELETE FROM croffle.asking_preferences WHERE bot_id = $1 \
        AND ($2::text IS NULL OR ",
        answer_id!(),
        " = $2)"
    ))
    .bind(bot)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Has `bot` remember the answers to the questions `ids` of `prompt`, which
/// the caller validated with `ai::tools::asking`.
///
/// `Invalid`, and nothing may be committed, for an ID that is unknown or
/// repeated, a question not answered (hidden, skipped, or delegated), a file or photo,
/// or an answer longer than [`MAX_ANSWER`].
pub async fn remember(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    session: i64,
    prompt: &Value,
    answers: &Value,
    ids: &[String],
) -> Result<(), Fault> {
    let topic = prompt["title"].as_str().ok_or(Fault::Invalid)?;
    let questions = prompt["questions"].as_array().ok_or(Fault::Invalid)?;
    for (index, id) in ids.iter().enumerate() {
        if ids[..index].contains(id) {
            return Err(Fault::Invalid);
        }
        let question = questions
            .iter()
            .find(|question| question["id"] == id.as_str())
            .ok_or(Fault::Invalid)?;
        let title = question["title"].as_str().ok_or(Fault::Invalid)?;
        let answer = words(question, &answers[id.as_str()])?;
        if sensitive(topic, title, &answer) {
            return Err(Fault::Invalid);
        }
        let key: [u8; 32] = Sha256::digest(format!("{}\0{}", folded(topic), folded(title))).into();
        sqlx::query(
            "INSERT INTO croffle.asking_preferences (bot_id, key, topic, question, answer, session_id) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (workspace_id, bot_id, key) DO UPDATE \
             SET topic = EXCLUDED.topic, question = EXCLUDED.question, \
                 answer = EXCLUDED.answer, session_id = EXCLUDED.session_id, saved_at = clock_timestamp()",
        )
        .bind(bot)
        .bind(key.as_slice())
        .bind(topic)
        .bind(title)
        .bind(&answer)
        .bind(session)
        .execute(&mut **tx)
        .await?;
    }
    sqlx::query(
        "DELETE FROM croffle.asking_preferences WHERE bot_id = $1 AND key IN ( \
             SELECT key FROM croffle.asking_preferences WHERE bot_id = $1 \
             ORDER BY saved_at DESC, key OFFSET $2)",
    )
    .bind(bot)
    .bind(MAX_KEPT)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// `text` as compared: without case, and any whitespace as one space.
fn folded(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// `answer` to `question` as it still makes sense without the card.
fn words(question: &Value, answer: &Value) -> Result<Value, Fault> {
    if answer["state"] != "answered"
        || matches!(question["type"].as_str(), Some("file" | "photo"))
        || answer.to_string().len() > MAX_ANSWER
    {
        return Err(Fault::Invalid);
    }
    let words: Value = if let Some(id) = answer["option"].as_str() {
        label(question, id)?.into()
    } else if let Some(ids) = answer["options"].as_array() {
        ids.iter()
            .map(|id| label(question, id.as_str().ok_or(Fault::Invalid)?))
            .collect::<Result<Vec<_>, _>>()?
            .into()
    } else if let Some(other) = answer["other"].as_str() {
        other.into()
    } else {
        match (&answer["value"], question["unit"].as_str()) {
            (Value::Null, _) => return Err(Fault::Invalid),
            (Value::Number(number), Some(unit)) => format!("{number} {unit}").into(),
            (value, _) => value.clone(),
        }
    };
    if words.to_string().len() > MAX_WORDS {
        return Err(Fault::Invalid);
    }
    Ok(words)
}

/// The label of option `id` of `question`. A real bot or node also keeps its
/// ID, since names are neither unique nor lasting.
fn label(question: &Value, id: &str) -> Result<String, Fault> {
    let label = question["options"]
        .as_array()
        .and_then(|options| options.iter().find(|option| option["id"] == id))
        .and_then(|option| option["label"].as_str())
        .ok_or(Fault::Invalid)?;
    Ok(match question["entity"].as_str() {
        Some(entity) => format!("{label} ({entity} {id})"),
        None => label.to_owned(),
    })
}

/// The answers `bot` remembers, newest first, for a turn in `session`: one
/// JSON line of at most [`MAX_LINE`] bytes with `<` escaped, or empty when
/// there are none or the chat is no direct one of `bot`.
pub async fn load(pool: &PgPool, bot: i64, session: i64) -> Result<String, Fault> {
    let rows: Vec<(String, String, Value)> = sqlx::query_as(
        "SELECT p.topic, p.question, p.answer FROM croffle.asking_preferences p \
         JOIN croffle.sessions s ON s.id = $2 AND s.bot_id = p.bot_id \
         WHERE p.bot_id = $1 AND s.members = '{}' \
         ORDER BY p.saved_at DESC, p.key",
    )
    .bind(bot)
    .bind(session)
    .fetch_all(pool)
    .await?;
    Ok(line(rows))
}

fn line(rows: Vec<(String, String, Value)>) -> String {
    let mut line = String::new();
    for (topic, question, answer) in rows {
        if sensitive(&topic, &question, &answer) {
            continue;
        }
        // Only JSON strings can hold `<`, where `\u003c` reads the same.
        let entry = json!({"topic": topic, "question": question, "answer": answer})
            .to_string()
            .replace('<', "\\u003c");
        // The brackets, or a comma and the closing one.
        if line.len() + entry.len() + 2 > MAX_LINE {
            continue;
        }
        line.push(if line.is_empty() { '[' } else { ',' });
        line.push_str(&entry);
    }
    if !line.is_empty() {
        line.push(']');
    }
    line
}

#[cfg(test)]
mod tests;
