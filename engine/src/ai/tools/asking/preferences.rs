//! How often a bot asks the user, and the answers it keeps as preferences.
//!
//! The mode ([`Asking`]) is the setting `bot.<id>.asking`. It only guides the
//! model (module `ai::context`) and never decides an approval.
//!
//! The bot can select answers after receiving them. This is separate from
//! automatic learning, documents, and search. An answer is kept in
//! words, option labels instead of the IDs of its card, in
//! `croffle.asking_preferences`. Saving a new answer under the same card
//! and question titles replaces the old one. Only an [`eligible`] chat gets the
//! answers back ([`load`]): a direct chat of the app, never a group, a
//! channel conversation, or the chat of a connected app. The caller of
//! [`load`] makes sure that the user started the turn there.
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

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgExecutor, PgPool, Postgres, Transaction};

use crate::Fault;
use crate::ai::compact::private_chat;
use crate::api::{device, read_json, respond};
use crate::http::{self, AppState};
use crate::settings::{self, Asking, present};

/// Longest answer that can be remembered, in bytes of its compact JSON as
/// submitted.
const MAX_ANSWER: usize = 2048;
/// Longest remembered answer in words, in bytes of its compact JSON.
const MAX_WORDS: usize = 4096;
/// Most answers a bot remembers; the oldest go first.
const MAX_KEPT: i64 = 64;
/// Most bytes of the answers one turn gets, the newest that fit.
const MAX_LINE: usize = 8 * 1024;

/// Whether session `s` is a direct chat of the app alone.
macro_rules! private {
    () => {
        "s.members = '{}' AND NOT s.channel_only AND NOT EXISTS (\
             SELECT 1 FROM croffle.connect_grants g WHERE g.session_id = s.id)"
    };
}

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
struct Change {
    bot_id: i64,
    #[serde(default, deserialize_with = "present")]
    mode: Option<Asking>,
    #[serde(default, deserialize_with = "present")]
    forget: Option<bool>,
}

/// `GET /api/ai/asking`.
pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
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
pub(crate) async fn set(State(state): State<AppState>, request: Request) -> Response {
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
        (None, Some(true)) => forget(&state.pool, change.bot_id).await,
        _ => Err(Fault::Invalid),
    };
    match changed {
        Ok(()) => respond(StatusCode::OK, &json!({"ok": true})),
        Err(fault) => http::fault(fault),
    }
}

async fn store(state: &AppState, device: i64, bot: i64, mode: Asking) -> Result<(), Fault> {
    let value = serde_json::to_value(mode).map_err(|_| Fault::Unavailable)?;
    let mut tx = state.pool.begin().await?;
    settings::put(&mut tx, device, &settings::asking_key(bot), &value, false).await?;
    tx.commit().await?;
    state.events.notify();
    Ok(())
}

/// Deletes every answer `bot` remembers; `Invalid` for an unknown bot.
async fn forget(pool: &PgPool, bot: i64) -> Result<(), Fault> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.bots WHERE id = $1)")
            .bind(bot)
            .fetch_one(pool)
            .await?;
    if !exists {
        return Err(Fault::Invalid);
    }
    sqlx::query("DELETE FROM croffle.asking_preferences WHERE bot_id = $1")
        .bind(bot)
        .execute(pool)
        .await?;
    Ok(())
}

/// Whether `bot` may remember answers given to it in `session`: only in a
/// chat of its own or a group it belongs to, not as a guest.
pub(super) async fn eligible(
    db: impl PgExecutor<'_>,
    bot: i64,
    session: i64,
) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM croffle.sessions s \
         WHERE s.id = $1 AND (s.bot_id = $2 AND ",
        private!(),
        " OR ",
        private_chat!(group "$2"),
        "))"
    ))
    .bind(session)
    .bind(bot)
    .fetch_one(db)
    .await?)
}

/// Has `bot` remember the answers to the questions `ids` of `prompt`, which
/// the caller validated with [`super::schema::validate`] and which were
/// given in an [`eligible`] chat.
///
/// `Invalid`, and nothing may be committed, for an ID that is unknown or
/// repeated, a question not answered (hidden, skipped, or delegated), a file,
/// or an answer longer than [`MAX_ANSWER`].
pub(super) async fn remember(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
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
        let key: [u8; 32] = Sha256::digest(format!("{}\0{}", folded(topic), folded(title))).into();
        sqlx::query(
            "INSERT INTO croffle.asking_preferences (bot_id, key, topic, question, answer) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (bot_id, key) DO UPDATE \
             SET topic = EXCLUDED.topic, question = EXCLUDED.question, \
                 answer = EXCLUDED.answer, saved_at = clock_timestamp()",
        )
        .bind(bot)
        .bind(key.as_slice())
        .bind(topic)
        .bind(title)
        .bind(&answer)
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
        || question["type"] == "file"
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

/// The answers `bot` remembers, newest first, for a turn the user started in
/// `session`: one JSON line of at most [`MAX_LINE`] bytes with `<` escaped,
/// or empty when there are none or the chat is not [`eligible`].
pub(in crate::ai) async fn load(pool: &PgPool, bot: i64, session: i64) -> Result<String, Fault> {
    let rows: Vec<(String, String, Value)> = sqlx::query_as(concat!(
        "SELECT p.topic, p.question, p.answer FROM croffle.asking_preferences p \
         JOIN croffle.sessions s ON s.id = $2 AND s.bot_id = p.bot_id \
         WHERE p.bot_id = $1 AND ",
        private!(),
        " ORDER BY p.saved_at DESC, p.key"
    ))
    .bind(bot)
    .bind(session)
    .fetch_all(pool)
    .await?;
    Ok(line(rows))
}

fn line(rows: Vec<(String, String, Value)>) -> String {
    let mut line = String::new();
    for (topic, question, answer) in rows {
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
