//! The paired-device profile browser. SOUL is the compare-and-set boundary
//! for the whole identity: a name or photo change also versions SOUL, while
//! photos never enter a document, an event, or the agent's tool response.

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
use crate::ai::tools::schedule::lock_devices;
use crate::http::{self, AppState, MAX_BOT_PROFILE_BYTES};
use crate::images::Picture;
use crate::{Fault, api, chat, guard};

const MAX_BIO_CHARS: usize = 160;
const MAX_PHOTO_BYTES: usize = 32 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    pub(super) name: String,
    pub(super) bio: String,
    pub(super) photo: String,
    pub(super) version: i64,
    pub(super) soul: String,
}

pub(super) fn fits_bio(text: &str) -> bool {
    text.chars().nth(MAX_BIO_CHARS).is_none()
}

pub(super) fn bio(summary: &str) -> &str {
    match summary.char_indices().nth(MAX_BIO_CHARS) {
        Some((end, _)) => &summary[..end],
        None => summary,
    }
}

impl Save {
    async fn check(&self) -> Result<(), Fault> {
        guard::check(&self.name)?;
        guard::check(&self.bio)?;
        guard::check(&self.soul)?;
        if !fits_bio(&self.bio) || self.version < 1 {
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
/// check. A missing photo means a conversational edit, not a photo removal.
pub(super) async fn update_bot(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    name: &str,
    photo: Option<&str>,
) -> Result<bool, Fault> {
    let updated = sqlx::query(
        "UPDATE croffle.bots SET name = $2, profile_named = profile_named OR name <> $2, \
         profile_photo = COALESCE($3, profile_photo) WHERE id = $1 \
         AND (name <> $2 OR ($3 IS NOT NULL AND profile_photo <> $3))",
    )
    .bind(bot)
    .bind(chat::bot_name(name)?)
    .bind(photo)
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
    // A concurrent rename or photo change cannot commit between these reads.
    let (name, photo, created): (String, String, String) = sqlx::query_as(
        "SELECT name, profile_photo, \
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
    result["created_at"] = created.into();
    Ok(result)
}

/// `POST /api/bots/profile`. Authenticate before reading or decoding images,
/// then lock the device again in the transaction that reads or writes data.
pub(crate) async fn handle(State(state): State<AppState>, request: Request) -> Response {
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
    state: &AppState,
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
        Save(Save),
        Library(Value),
    }
    let request = match body.get("op").and_then(Value::as_str) {
        Some("get") if body.len() == 1 => Request::Get,
        Some("photo") if body.len() == 1 => Request::Photo,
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
            let photo: String =
                sqlx::query_scalar("SELECT profile_photo FROM croffle.bots WHERE id = $1")
                    .bind(bot)
                    .fetch_one(&mut *tx)
                    .await?;
            let mut answer = Map::new();
            answer.insert("photo".to_owned(), photo.into());
            (Value::Object(answer), false)
        }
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
    Ok(answer)
}
