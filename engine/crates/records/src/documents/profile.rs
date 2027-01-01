//! The paired-device profile browser. SOUL is the compare-and-set boundary
//! for the whole identity: a name, photo or look change also versions
//! SOUL, while photos and looks never enter a document, an event, or
//! the agent's tool response.

mod library;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Transaction};

use super::{Actor, Unique, announce, guarded, store};
use crate::auth::lock_devices;
use crate::http::{self, MAX_BOT_PROFILE_BYTES};
use crate::images::Picture;
use crate::nodes::browser::proxy;
use crate::services::Services;
use crate::{Fault, api, chat, guard};

const MAX_BIO_CHARS: usize = 160;
const MAX_PHOTO_BYTES: usize = 32 * 1024;
const MAX_LOOK_WORDS: usize = 6;
const MAX_LOOK_WORD_BYTES: usize = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Save {
    pub name: String,
    pub bio: String,
    pub photo: String,
    /// How the drawn picture looks; `None` leaves it as it is.
    pub look: Option<String>,
    pub version: i64,
    pub soul: String,
}

pub(super) fn fits_bio(text: &str) -> bool {
    text.chars().nth(MAX_BIO_CHARS).is_none()
}

pub fn bio(summary: &str) -> &str {
    match summary.char_indices().nth(MAX_BIO_CHARS) {
        Some((end, _)) => &summary[..end],
        None => summary,
    }
}

/// Checks only the form: the catalog of words is the web's.
fn fits_look(text: &str) -> bool {
    if text.is_empty() {
        return true;
    }
    let mut seen = [""; MAX_LOOK_WORDS];
    for (at, word) in text.split(' ').enumerate() {
        if at == MAX_LOOK_WORDS
            || word.len() > MAX_LOOK_WORD_BYTES
            || !word.starts_with(|c: char| c.is_ascii_lowercase())
            || !word.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
            || seen[..at].contains(&word)
        {
            return false;
        }
        seen[at] = word;
    }
    true
}

impl Save {
    async fn check(&self) -> Result<(), Fault> {
        guard::check(&self.name)?;
        guard::check(&self.bio)?;
        guard::check(&self.soul)?;
        if !fits_bio(&self.bio) || self.version < 1 || !self.look.as_deref().is_none_or(fits_look) {
            return Err(Fault::Invalid);
        }
        if !self.photo.is_empty() {
            if self.photo.len() > MAX_PHOTO_BYTES.div_ceil(3) * 4 {
                return Err(Fault::Invalid);
            }
            let bytes = STANDARD.decode(&self.photo).map_err(|_| Fault::Invalid)?;
            if bytes.len() > MAX_PHOTO_BYTES || !bytes.ends_with(&[0xff, 0xd9]) {
                return Err(Fault::Invalid);
            }
            Picture::decode_bounded("image/jpeg", bytes, 256).await?;
        }
        Ok(())
    }
}

/// Called only under the SOUL row lock, after authorization and the version
/// check. A missing photo or look stays as it is.
pub(super) async fn update_bot(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    name: &str,
    photo: Option<&str>,
    look: Option<&str>,
) -> Result<bool, Fault> {
    let updated = sqlx::query(
        "UPDATE croffle.bots SET name = $2, profile_named = profile_named OR name <> $2, \
         profile_photo = COALESCE($3, profile_photo), \
         profile_look = COALESCE($4, profile_look) WHERE id = $1 \
         AND (name <> $2 OR ($3 IS NOT NULL AND profile_photo <> $3) \
         OR ($4 IS NOT NULL AND profile_look <> $4))",
    )
    .bind(bot)
    .bind(chat::bot_name(name)?)
    .bind(photo)
    .bind(look)
    .execute(&mut **tx)
    .await?;
    Ok(updated.rows_affected() != 0)
}

/// Keep arbitrary metadata, including floating-point values, off this wire.
fn doc(mut value: Value, skill: bool) -> Value {
    if let Value::Object(fields) = &mut value {
        fields.retain(|key, _| {
            matches!(
                key.as_str(),
                "id" | "title"
                    | "content"
                    | "summary"
                    | "tags"
                    | "links"
                    | "backlinks"
                    | "version"
                    | "role"
                    | "created_at"
                    | "updated_at"
                    | "status"
            )
        });
        fields.insert("skill".to_owned(), Value::Bool(skill));
    }
    value
}

async fn get(tx: &mut Transaction<'_, Postgres>, bot: i64, device: i64) -> Result<Value, Fault> {
    // A concurrent profile change cannot commit between these reads.
    let (name, photo, look, created): (String, String, String, String) = sqlx::query_as(
        "SELECT name, profile_photo, profile_look, \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') \
         FROM croffle.bots WHERE id = $1 FOR SHARE",
    )
    .bind(bot)
    .fetch_one(&mut **tx)
    .await?;
    let mut result = store::read(
        &mut **tx,
        bot,
        Actor::Device(device),
        json!({"op":"context"}),
    )
    .await?;
    for key in ["soul", "user", "memory"] {
        let mut document = doc(result[key].take(), false);
        library::filter_links(tx, bot, &mut document).await?;
        result[key] = document;
    }
    result["bio"] = bio(result["soul"]["summary"]
        .as_str()
        .ok_or(Fault::Unavailable)?)
    .into();
    result["name"] = name.into();
    result["photo"] = photo.into();
    result["look"] = look.into();
    result["created_at"] = created.into();
    Ok(result)
}

/// `POST /api/bots/profile`. Authenticate before reading or decoding images,
/// then lock the device again in the transaction that reads or writes data.
pub async fn handle(State(state): State<Services>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let body = match api::read_json_within(request, MAX_BOT_PROFILE_BYTES).await {
        Ok(Unique(Value::Object(body))) => body,
        Ok(_) => return http::fault(Fault::Invalid),
        Err(response) => return response,
    };
    match execute(&state, device, body).await {
        Ok(answer) => api::respond(StatusCode::OK, &answer),
        Err(fault) => http::fault(fault),
    }
}

async fn execute(
    state: &Services,
    device: i64,
    mut body: Map<String, Value>,
) -> Result<Value, Fault> {
    let bot = body
        .remove("bot_id")
        .and_then(|id| id.as_i64())
        .filter(|&id| id > 0)
        .ok_or(Fault::Invalid)?;
    enum Request {
        Get,
        Photo,
        Proxy,
        Save(Save),
        Library(Value),
    }
    let request = match body.get("op").and_then(Value::as_str) {
        Some("get") if body.len() == 1 => Request::Get,
        Some("photo") if body.len() == 1 => Request::Photo,
        Some("proxy") if body.len() == 1 => Request::Proxy,
        // It takes the same locks itself, as it has a file to write first.
        Some("save_proxy") => {
            body.remove("op");
            let save: proxy::Save =
                serde_json::from_value(Value::Object(body)).map_err(|_| Fault::Invalid)?;
            let view = proxy::save(&state.pool, device, bot, &save.checked()?).await?;
            return Ok(json!(view));
        }
        Some("save") => {
            body.remove("op");
            let save: Save =
                serde_json::from_value(Value::Object(body)).map_err(|_| Fault::Invalid)?;
            save.check().await?;
            Request::Save(save)
        }
        Some("list" | "sources" | "activity" | "read" | "history" | "edit" | "forget") => {
            let request = Value::Object(body);
            guarded(&request)?;
            Request::Library(request)
        }
        _ => return Err(Fault::Invalid),
    };
    let tidy = matches!(request, Request::Proxy);
    let mut tx = state.pool.begin().await?;
    lock_devices(&mut tx, &[device]).await?;
    let soul: i64 = sqlx::query_scalar(
        "SELECT c.soul_document_id FROM croffle.bot_contexts c \
         JOIN croffle.bots b ON b.id = c.bot_id WHERE b.id = $1 FOR KEY SHARE OF b",
    )
    .bind(bot)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Invalid)?;
    let (answer, notify) = match request {
        Request::Get => (get(&mut tx, bot, device).await?, false),
        Request::Photo => {
            let (photo, look): (String, String) = sqlx::query_as(
                "SELECT profile_photo, profile_look FROM croffle.bots WHERE id = $1",
            )
            .bind(bot)
            .fetch_one(&mut *tx)
            .await?;
            let mut answer = Map::new();
            answer.insert("photo".to_owned(), photo.into());
            answer.insert("look".to_owned(), look.into());
            (Value::Object(answer), false)
        }
        Request::Proxy => (json!(proxy::view(&mut *tx, bot).await?), false),
        Request::Save(save) => {
            let version = save.version;
            store::save_profile(&mut tx, bot, device, soul, save).await?;
            let answer = get(&mut tx, bot, device).await?;
            let changed = announce(
                &mut tx,
                bot,
                Actor::Device(device),
                Some(version),
                &answer["soul"],
            )
            .await?;
            (answer, changed)
        }
        Request::Library(request) => {
            let write = matches!(request["op"].as_str(), Some("edit" | "forget"));
            (
                library::execute(&mut tx, bot, request, device).await?,
                write,
            )
        }
    };
    tx.commit().await?;
    if notify {
        state.events.notify();
    }
    if tidy {
        proxy::tidy(&state.pool, &[]).await;
    }
    Ok(answer)
}
