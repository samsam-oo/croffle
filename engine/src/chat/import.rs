//! Historical messages never pass through the live turn machinery. Only
//! these four event kinds can carry a source timestamp. Images belong to
//! the terminal event, even for an image-only message.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use croffle_proto::{MAX_CHAT_TEXT_BYTES, MAX_CREATED_AT_MS};
use serde::Deserialize;
use sqlx::{Postgres, Transaction};

use super::tree;
use crate::images::{self, Picture};
use crate::{Fault, api, events, guard};

const MAX_CHATS: usize = 512;
const MAX_MESSAGES: usize = 50_000;
const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

#[derive(Deserialize)]
struct Chat(#[serde(deserialize_with = "api::object")] ChatFields);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChatFields {
    title: String,
    messages: Vec<Message>,
}

#[derive(Deserialize)]
struct Message(#[serde(deserialize_with = "api::object")] MessageFields);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MessageFields {
    role: String,
    text: String,
    created_at_ms: i64,
    #[serde(default)]
    images: Vec<Image>,
}

#[derive(Deserialize)]
struct Image(#[serde(deserialize_with = "api::object")] ImageFields);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImageFields {
    mime: String,
    data: String,
}

/// Before taking any locks, guard each whole message, not just individual
/// event chunks: a credential can straddle a UTF-8 cut.
#[derive(Default, Deserialize)]
#[serde(try_from = "Vec<Chat>")]
pub(crate) struct Chats(Vec<Chat>);

impl TryFrom<Vec<Chat>> for Chats {
    type Error = Fault;

    fn try_from(chats: Vec<Chat>) -> Result<Self, Fault> {
        if chats.len() > MAX_CHATS
            || chats.iter().map(|c| c.0.messages.len()).sum::<usize>() > MAX_MESSAGES
        {
            return Err(Fault::Invalid);
        }
        for Chat(chat) in &chats {
            tree::checked(&chat.title)?;
            if chat.messages.is_empty() {
                return Err(Fault::Invalid);
            }
            for Message(message) in &chat.messages {
                if !matches!(message.role.as_str(), "user" | "assistant")
                    || !(0..=MAX_CREATED_AT_MS).contains(&message.created_at_ms)
                    || message.text.len() > MAX_MESSAGE_BYTES
                    || message.text.contains('\0')
                    || message.images.len() > images::MAX_IMAGES
                    || (message.images.is_empty() && message.text.trim().is_empty())
                {
                    return Err(Fault::Invalid);
                }
                guard::check(&message.text)?;
            }
        }
        Ok(Self(chats))
    }
}

pub(crate) struct Transcript {
    title: String,
    messages: Vec<Record>,
}

struct Record {
    user: bool,
    text: String,
    created_at_ms: i64,
    pictures: Vec<Picture>,
}

impl Transcript {
    pub(crate) fn title(&self) -> &str {
        self.title.trim()
    }
}

impl Chats {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Decode pictures with the same limits as a live upload. The encoded
    /// bytes are released as we go and no uploads are staged on the device.
    pub(crate) async fn decode(self) -> Result<Vec<Transcript>, Fault> {
        let mut transcripts = Vec::with_capacity(self.0.len());
        for Chat(chat) in self.0 {
            let mut messages = Vec::with_capacity(chat.messages.len());
            for Message(message) in chat.messages {
                let mut pictures = Vec::with_capacity(message.images.len());
                let mut total = 0;
                for Image(image) in message.images {
                    if image.data.len() > images::MAX_BYTES.div_ceil(3) * 4 {
                        return Err(Fault::Invalid);
                    }
                    let data = STANDARD.decode(image.data).map_err(|_| Fault::Invalid)?;
                    total += data.len();
                    if total > images::MAX_TOTAL {
                        return Err(Fault::Invalid);
                    }
                    pictures.push(Picture::decode(&image.mime, data).await?);
                }
                messages.push(Record {
                    user: message.role == "user",
                    text: message.text,
                    created_at_ms: message.created_at_ms,
                    pictures,
                });
            }
            transcripts.push(Transcript {
                title: chat.title,
                messages,
            });
        }
        Ok(transcripts)
    }
}

/// Write in session and message order, never sorted by source time. Each
/// batch binds at most 1024 events and about 1 MiB of payload plus one
/// message's pictures. No text or picture bytes are copied into the batch.
pub(crate) async fn append(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    bot: i64,
    sessions: &[i64],
    chats: &[Transcript],
) -> Result<(), Fault> {
    events::lock(tx).await?;
    let mut batch = Batch::default();
    for (&session, chat) in sessions.iter().zip(chats) {
        for message in &chat.messages {
            let (part, end) = if message.user {
                ("import_user_part", "import_user")
            } else {
                ("import_assistant_part", "import_assistant")
            };
            let mut rest = message.text.as_str();
            loop {
                let (text, tail) = rest.split_at(rest.floor_char_boundary(MAX_CHAT_TEXT_BYTES));
                let last = tail.is_empty();
                batch.sessions.push(session);
                batch.kinds.push(if last { end } else { part });
                batch.times.push(message.created_at_ms);
                batch.texts.push(text);
                batch.bytes += text.len();
                let pictures = if last {
                    message.pictures.as_slice()
                } else {
                    &[]
                };
                batch.counts.push(pictures.len() as i32);
                if !pictures.is_empty() {
                    batch.pictures.push(pictures);
                    batch.bytes += pictures.iter().map(|p| p.bytes().len()).sum::<usize>();
                }
                if batch.sessions.len() >= 1024 || batch.bytes >= 1024 * 1024 {
                    batch.flush(tx, device, bot).await?;
                }
                if last {
                    break;
                }
                rest = tail;
            }
        }
    }
    batch.flush(tx, device, bot).await
}

#[derive(Default)]
struct Batch<'a> {
    sessions: Vec<i64>,
    kinds: Vec<&'static str>,
    times: Vec<i64>,
    texts: Vec<&'a str>,
    counts: Vec<i32>,
    pictures: Vec<&'a [Picture]>,
    bytes: usize,
}

impl Batch<'_> {
    async fn flush(
        &mut self,
        tx: &mut Transaction<'_, Postgres>,
        device: i64,
        bot: i64,
    ) -> Result<(), Fault> {
        if self.sessions.is_empty() {
            return Ok(());
        }
        let cursors: Vec<i64> = sqlx::query_scalar(
            "WITH added AS ( \
                 INSERT INTO croffle.events \
                     (actor_id, bot_id, session_id, approval_id, kind, created_at_ms, text, image_count) \
                 SELECT $1, $2, session, 0, kind, time_ms, body, images \
                 FROM unnest($3::bigint[], $4::text[], $5::bigint[], $6::text[], $7::integer[]) \
                     WITH ORDINALITY AS m(session, kind, time_ms, body, images, n) \
                 ORDER BY n RETURNING cursor, image_count \
             ) SELECT cursor FROM added WHERE image_count > 0 ORDER BY cursor",
        )
        .bind(device)
        .bind(bot)
        .bind(&self.sessions)
        .bind(&self.kinds)
        .bind(&self.times)
        .bind(&self.texts)
        .bind(&self.counts)
        .fetch_all(&mut **tx)
        .await?;
        if !self.pictures.is_empty() {
            images::save_imported(tx, &cursors, &self.pictures).await?;
            self.pictures.clear();
        }
        self.sessions.clear();
        self.kinds.clear();
        self.times.clear();
        self.texts.clear();
        self.counts.clear();
        self.bytes = 0;
        Ok(())
    }
}
