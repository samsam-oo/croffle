//! Pictures of chat messages: those people attach and those an AI shows.
//!
//! - `POST /api/chat/images` takes the bytes of one picture, at most
//!   [`MAX_BYTES`], as `image/png` or `image/jpeg`, and answers
//!   `{"id":"<32 lowercase hex digits>"}`. The ID attaches the picture to
//!   one message of the same device (`SendChat.image_ids`) within
//!   [`LIFETIME_MINUTES`]. A device with [`MAX_STAGED`] unsent uploads is
//!   `limited`; another media type is answered with `415`, a larger body
//!   with `413`, and bytes [`Picture::decode`] refuses with `invalid`.
//! - `GET /api/chat/images/{cursor}/{index}` answers with the bytes of
//!   picture `index`, from 0, of the event at `cursor`, which says how many
//!   it has (`Event.image_count`, or `image_count` in `ask_resolved` JSON).
//!   Like the event, every paired device may read it; one that does not exist
//!   is `invalid`. In a chat only a channel uses, only a visible
//!   `ask_resolved` event's answer photos may be read, never its galleries.
//!   One of a chat with friends that has yet to come from
//!   another server is `conflict`.
//!
//! Both need `Authorization: Bearer <key>` of an active device; node keys
//! are refused. Responses carry the headers of [`crate::http`], so nothing
//! caches a picture or takes it for another type.
//!
//! A picture is stored only once it was decoded as what it claims to be,
//! and is kept as it came, metadata included. `croffle.chat_images` holds
//! both the uploads that wait and the pictures of events: [`attach`] moves
//! a row to its event. An expired upload can no longer be attached; its row
//! goes with the next upload of any device. Revoking a device deletes its
//! waiting uploads and leaves the pictures it sent. A copy of an event has no
//! rows of its own and shows those of the original (`original!`). Nothing here
//! logs bytes, IDs, or names.
//!
//! Only a picture an AI generated is changed, when it is too large for a chat
//! ([`Picture::fitted`], module `fit`).

use std::fmt;
use std::io::Cursor;

use crate::db::PgPool;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use sqlx::{Postgres, Transaction};
use tokio::sync::Semaphore;
use zune_jpeg::errors::DecodeErrors;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::{JpegDecoder, SampleRatios};

use crate::http;
use crate::state::Base;
use crate::{Fault, api};

pub mod fit;

use fit::Unfit;

/// Most pictures of one event.
pub const MAX_IMAGES: usize = croffle_proto::MAX_CHAT_IMAGES;
/// Largest picture, in bytes of its file.
pub const MAX_BYTES: usize = 4 * 1024 * 1024;
/// Largest file [`Picture::fitted`] takes, in bytes.
pub const MAX_INPUT: usize = 9 * 1024 * 1024 + 512 * 1024;
/// Most bytes of all pictures of one event.
pub const MAX_TOTAL: usize = 8 * 1024 * 1024;
/// Longest side of a picture in pixels, the most Claude takes.
const MAX_SIDE: usize = 8000;
/// Most pixels of a picture, which bounds the memory it takes to show it.
const MAX_PIXELS: usize = 40_000_000;
/// Unsent, unexpired uploads one device may have: four full messages.
const MAX_STAGED: i64 = 4 * MAX_IMAGES as i64;
/// How long an upload can be attached to a message.
const LIFETIME_MINUTES: i32 = 10;

/// The cursor of the event whose pictures and files the event `$event` shows:
/// its own, or that of the first original of a copy.
#[macro_export]
macro_rules! original {
    ($event:literal) => {
        concat!(
            "CASE WHEN ",
            $event,
            ".origin > 0 THEN ",
            $event,
            ".origin ELSE ",
            $event,
            ".cursor END"
        )
    };
}
pub use original;

const PNG: &str = "image/png";
const JPEG: &str = "image/jpeg";
/// Every complete JPEG has this end-of-image marker.
const JPEG_END: [u8; 2] = [0xff, 0xd9];
/// Full-sized extended-XMP chunks need fewer than 65 segments at 4 MiB.
const MAX_JPEG_XMP: usize = 128;

/// Decoding a large picture takes a few hundred megabytes, so only one is
/// decoded at a time.
static DECODING: Semaphore = Semaphore::const_new(1);

/// The file of one complete PNG or JPEG within the limits of this module.
pub struct Picture {
    mime: &'static str,
    data: Vec<u8>,
}

impl Picture {
    #[cfg(any(test, feature = "testing"))]
    pub fn new(mime: &str, data: Vec<u8>) -> Result<Self, Fault> {
        Self::checked(known(mime).ok_or(Fault::Invalid)?, data, MAX_SIDE)
    }

    fn checked(mime: &'static str, data: Vec<u8>, max_side: usize) -> Result<Self, Fault> {
        if data.len() > MAX_BYTES {
            return Err(Fault::Invalid);
        }
        let complete = if mime == PNG {
            png(&data, max_side)
        } else {
            jpeg(&data, max_side)
        };
        complete.ok_or(Fault::Invalid)?;
        Ok(Self { mime, data })
    }

    /// Checks `data` by decoding it as `mime`: another type, a broken or
    /// truncated file, or one beyond [`MAX_BYTES`], [`MAX_SIDE`], or
    /// [`MAX_PIXELS`] is `Invalid`. Decode off the async threads, one at a time.
    pub async fn decode(mime: &str, data: Vec<u8>) -> Result<Self, Fault> {
        Self::decode_bounded(mime, data, MAX_SIDE).await
    }

    /// Smaller pictures such as avatars need a tighter bound before decoding.
    pub async fn decode_bounded(mime: &str, data: Vec<u8>, max_side: usize) -> Result<Self, Fault> {
        let mime = known(mime).ok_or(Fault::Invalid)?;
        let permit = DECODING.acquire().await.map_err(|_| Fault::Unavailable)?;
        tokio::task::spawn_blocking(move || {
            // Held to the end even when the caller stops waiting.
            let _permit = permit;
            Self::checked(mime, data, max_side.min(MAX_SIDE))
        })
        .await
        .map_err(|_| Fault::Invalid)?
    }

    /// The PNG or JPEG in `data`, made smaller when it is beyond the limits of
    /// a chat, and whether it was. More than [`MAX_INPUT`] or 64 million pixels
    /// is `TooLarge`. Works off the async threads, one at a time with
    /// [`Picture::decode`].
    pub async fn fitted(data: Vec<u8>) -> Result<(Self, bool), Unfit> {
        let permit = DECODING.acquire().await.map_err(|_| Unfit::Broken)?;
        tokio::task::spawn_blocking(move || {
            // Held to the end even when the caller stops waiting.
            let _permit = permit;
            fit::fit(data)
        })
        .await
        .map_err(|_| Unfit::Broken)?
    }

    /// A row of `croffle.chat_images`, checked before it was stored.
    fn stored((mime, data): (String, Vec<u8>)) -> Result<Self, Fault> {
        let mime = known(&mime).ok_or(Fault::Unavailable)?;
        Ok(Self { mime, data })
    }

    /// `image/png` or `image/jpeg`.
    pub fn mime(&self) -> &str {
        self.mime
    }

    /// The file as it came.
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.data
    }
}

/// Never shows the bytes.
impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Picture")
            .field("mime", &self.mime)
            .field("len", &self.data.len())
            .finish()
    }
}

pub fn known(mime: &str) -> Option<&'static str> {
    [PNG, JPEG].into_iter().find(|known| *known == mime)
}

fn fits(width: usize, height: usize, max_side: usize) -> bool {
    width <= max_side && height <= max_side && width * height <= MAX_PIXELS
}

/// Decodes a PNG row by row, up to its last chunk.
fn png(data: &[u8], max_side: usize) -> Option<()> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    let info = decoder.read_header_info().ok()?;
    if !fits(info.width as usize, info.height as usize, max_side) {
        return None;
    }
    let mut reader = decoder.read_info().ok()?;
    while reader.next_row().ok()?.is_some() {}
    reader.finish().ok()
}

/// Whether a JPEG has its end. The decoder forgives what browsers forgive, a
/// missing end included, so that is looked for here; it need not come last,
/// because phones append data of their own.
fn ends(data: &[u8]) -> bool {
    data.windows(2).rev().any(|pair| pair == JPEG_END)
}

/// Whether a JPEG holds at most `max` extended-XMP segments before its first
/// scan. The decoder sorts and compares all of them again after each marker.
/// Finds markers the way the decoder does, so that neither misses one.
fn few_xmp(data: &[u8], max: usize) -> bool {
    const EXTENDED_XMP: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";

    let mut rest = data.get(2..).unwrap_or_default();
    let mut found = 0;
    while let Some(at) = rest.iter().position(|&byte| byte == 0xff) {
        rest = &rest[at..];
        // Fill bytes, and zeros among them, come before the marker itself.
        let Some(at) = rest.iter().position(|&byte| byte != 0xff && byte != 0) else {
            break;
        };
        let marker = rest[at];
        rest = &rest[at + 1..];
        if marker == 0xda {
            break;
        }
        let Some((&length, _)) = rest.split_first_chunk() else {
            break;
        };
        let Some(segment) = rest.get(2..usize::from(u16::from_be_bytes(length))) else {
            break;
        };
        rest = &rest[2 + segment.len()..];
        if marker == 0xe1 && segment.starts_with(EXTENDED_XMP) {
            found += 1;
            if found > max {
                return false;
            }
        }
    }
    true
}

/// Bounds repeated coefficient work while keeping ordinary ten-scan photos.
fn jpeg_scan_limit(width: usize, height: usize) -> usize {
    (640_000_000 / (width * height)).clamp(16, 64)
}

/// Decodes a JPEG, a complete one only ([`ends`]).
fn jpeg(data: &[u8], max_side: usize) -> Option<()> {
    if !ends(data) {
        return None;
    }
    if !few_xmp(data, MAX_JPEG_XMP) {
        return None;
    }
    let mut decoder = JpegDecoder::new(Cursor::new(data));
    decoder.decode_headers().ok()?;
    let (width, height) = decoder.dimensions()?;
    if !fits(width, height, max_side) {
        return None;
    }
    let options = decoder
        .options()
        .jpeg_set_max_scans(jpeg_scan_limit(width, height));
    decoder.set_options(options);
    // Brightness alone still reads every scan and takes a third of the pixels.
    // The decoder has no such output for other colors. Where colors are halved
    // only vertically it can panic on valid files, and for larger ratios it
    // accepts some broken ones. The few files it refuses only this way are
    // decoded in full.
    if matches!(
        decoder.input_colorspace()?,
        ColorSpace::YCbCr | ColorSpace::Luma
    ) && matches!(
        decoder.info()?.sample_ratio,
        SampleRatios::None | SampleRatios::H | SampleRatios::HV
    ) {
        decoder.set_options(options.jpeg_set_out_colorspace(ColorSpace::Luma));
        match decoder.decode() {
            Ok(_) => return Some(()),
            Err(DecodeErrors::Format(message)) if message.starts_with("Too many scans") => {
                return None;
            }
            Err(_) => {}
        }
        decoder = JpegDecoder::new_with_options(Cursor::new(data), options);
    }
    decoder.decode().ok().map(drop)
}

/// Answer of `POST /api/chat/images`.
#[derive(Serialize)]
struct Uploaded {
    id: String,
}

/// `POST /api/chat/images`.
pub async fn upload(State(state): State<Base>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let Some(mime) = media_type(request.headers()) else {
        return http::json(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            r#"{"error":"unsupported_media_type"}"#,
        );
    };
    let Ok(data) = axum::body::to_bytes(request.into_body(), MAX_BYTES).await else {
        return http::json(
            StatusCode::PAYLOAD_TOO_LARGE,
            r#"{"error":"payload_too_large"}"#,
        );
    };
    let staged = async {
        let picture = Picture::decode(mime, data.into()).await?;
        stage(&state.pool, device, &picture).await
    };
    match staged.await {
        Ok(id) => api::respond(StatusCode::OK, &Uploaded { id }),
        Err(fault) => http::fault(fault),
    }
}

/// The type of a picture sent with exactly one `Content-Type`.
fn media_type(headers: &HeaderMap) -> Option<&'static str> {
    let mut values = headers.get_all(header::CONTENT_TYPE).iter();
    let (Some(value), None) = (values.next(), values.next()) else {
        return None;
    };
    known(value.to_str().ok()?)
}

/// `GET /api/chat/images/{cursor}/{index}`. When there is none, `bring` copies
/// what the room of the event has by now, or refuses.
pub async fn read(
    State(state): State<Base>,
    place: Result<Path<(i64, i16)>, PathRejection>,
    headers: HeaderMap,
    bring: impl Future<Output = Result<(), Fault>>,
) -> Response {
    let found = async {
        api::device(&state, &headers).await?;
        let Ok(Path((cursor, index))) = place else {
            return Err(Fault::Invalid);
        };
        if let Some(picture) = visible(&state.pool, cursor, index).await? {
            return Ok(picture);
        }
        // One of a post may have yet to come from another server.
        bring.await?;
        visible(&state.pool, cursor, index)
            .await?
            .ok_or(Fault::Conflict)
    };
    match found.await {
        Ok(picture) => ([(header::CONTENT_TYPE, picture.mime)], picture.data).into_response(),
        Err(fault) => http::fault(fault),
    }
}

/// Picture `index` of the event at `cursor`, if devices may see that event.
async fn visible(pool: &PgPool, cursor: i64, index: i16) -> Result<Option<Picture>, Fault> {
    let row = sqlx::query_as(concat!(
        "SELECT i.mime, i.data FROM croffle.chat_events e \
         JOIN croffle.chat_sessions s ON s.id = e.session_id \
         JOIN croffle.chat_images i ON i.event_cursor = ",
        original!("e"),
        " WHERE e.cursor = $1 AND i.position = $2 \
             AND (NOT s.channel_only OR e.kind = 'ask_resolved')",
    ))
    .bind(cursor)
    .bind(index)
    .fetch_optional(pool)
    .await?;
    row.map(Picture::stored).transpose()
}

/// Picture `index` of the event at `cursor`, if that is a message of chat
/// `session` with pictures: one of the user's, or pictures a bot showed there.
pub async fn of_chat(
    pool: &PgPool,
    session: i64,
    cursor: i64,
    index: i16,
) -> Result<Option<Picture>, Fault> {
    let row = sqlx::query_as(concat!(
        "SELECT i.mime, i.data FROM croffle.events e \
         JOIN croffle.chat_images i ON i.event_cursor = ",
        original!("e"),
        " WHERE e.cursor = $1 AND i.position = $2 AND e.session_id = $3 \
           AND e.kind IN ('user', 'assistant_images')",
    ))
    .bind(cursor)
    .bind(index)
    .bind(session)
    .fetch_optional(pool)
    .await?;
    row.map(Picture::stored).transpose()
}

/// A new random ID of an upload.
pub fn upload_id() -> Result<String, Fault> {
    let mut random = [0; croffle_proto::UPLOAD_ID_BYTES / 2];
    getrandom::fill(&mut random).map_err(|_| Fault::Unavailable)?;
    Ok(hex::encode(random))
}

/// Holds `device` while `tx` stores an upload of it. It can have been revoked
/// while the upload arrived, and the lock makes its uploads count one after
/// another.
pub async fn hold_device(tx: &mut Transaction<'_, Postgres>, device: i64) -> Result<(), Fault> {
    let active: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM croffle.devices WHERE id = $1 AND kind = 'device' FOR NO KEY UPDATE",
    )
    .bind(device)
    .fetch_optional(&mut **tx)
    .await?;
    active.map(drop).ok_or(Fault::Unauthorized)
}

/// Keeps `picture` for the next messages of `device` and names it.
async fn stage(pool: &PgPool, device: i64, picture: &Picture) -> Result<String, Fault> {
    let id = upload_id()?;
    let mut tx = pool.begin().await?;
    hold_device(&mut tx, device).await?;
    sqlx::query(
        "DELETE FROM croffle.chat_images WHERE id IN ( \
             SELECT id FROM croffle.chat_images WHERE expires_at <= now() \
             FOR UPDATE SKIP LOCKED \
         )",
    )
    .execute(&mut *tx)
    .await?;
    let staged: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.chat_images WHERE device_id = $1 AND expires_at > now()",
    )
    .bind(device)
    .fetch_one(&mut *tx)
    .await?;
    if staged >= MAX_STAGED {
        return Err(Fault::Limited);
    }
    sqlx::query(
        "INSERT INTO croffle.chat_images (upload_id, device_id, expires_at, mime, data) \
         VALUES ($1, $2, now() + make_interval(mins => $3), $4, $5)",
    )
    .bind(&id)
    .bind(device)
    .bind(LIFETIME_MINUTES)
    .bind(picture.mime)
    .bind(picture.bytes())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// Copies the pictures of the event at `cursor`, also of one just taken back,
/// to new uploads of `device` and names them in order. They do not have to fit
/// into [`MAX_STAGED`]. The caller holds the device ([`hold_device`]).
pub async fn restage(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    cursor: i64,
) -> Result<Vec<String>, Fault> {
    let positions: Vec<i16> = sqlx::query_scalar(concat!(
        "SELECT i.position FROM croffle.event_records e \
         JOIN croffle.chat_images i ON i.event_cursor = ",
        original!("e"),
        " WHERE e.cursor = $1 ORDER BY i.position",
    ))
    .bind(cursor)
    .fetch_all(&mut **tx)
    .await?;
    if positions.is_empty() {
        return Ok(Vec::new());
    }
    let ids = positions
        .iter()
        .map(|_| upload_id())
        .collect::<Result<Vec<_>, _>>()?;
    sqlx::query(concat!(
        "INSERT INTO croffle.chat_images (upload_id, device_id, expires_at, mime, data) \
         SELECT w.id, $1, now() + make_interval(mins => $3), i.mime, i.data \
         FROM unnest($4::text[], $5::smallint[]) AS w (id, position) \
         JOIN croffle.event_records e ON e.cursor = $2 \
         JOIN croffle.chat_images i ON i.position = w.position AND i.event_cursor = ",
        original!("e"),
    ))
    .bind(device)
    .bind(cursor)
    .bind(LIFETIME_MINUTES)
    .bind(&ids)
    .bind(&positions)
    .execute(&mut **tx)
    .await?;
    Ok(ids)
}

/// Moves the uploads `ids` of `device` to its `user` or `ask_resolved` event
/// at `cursor`, in that order, each for good. An ID that is unknown, expired,
/// already used, repeated, or of another device, or more than [`MAX_TOTAL`]
/// bytes, is `Invalid`; the caller then rolls `tx` back, which leaves the
/// others usable. The event's stored `image_count` must be the number of `ids`.
pub async fn attach(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    cursor: i64,
    ids: &[String],
) -> Result<(), Fault> {
    if !croffle_proto::are_upload_ids(ids) {
        return Err(Fault::Invalid);
    }
    if ids.is_empty() {
        return Ok(());
    }
    let sizes: Vec<i32> = sqlx::query_scalar(
        "UPDATE croffle.chat_images i \
         SET event_cursor = $2, position = (w.place - 1)::smallint, \
             upload_id = NULL, device_id = NULL, expires_at = NULL \
         FROM unnest($3::text[]) WITH ORDINALITY AS w (id, place) \
         WHERE i.upload_id = w.id AND i.device_id = $1 AND i.expires_at > now() \
         RETURNING octet_length(i.data)",
    )
    .bind(device)
    .bind(cursor)
    .bind(ids)
    .fetch_all(&mut **tx)
    .await?;
    let total: i64 = sizes.iter().copied().map(i64::from).sum();
    if sizes.len() != ids.len() || total > MAX_TOTAL as i64 {
        return Err(Fault::Invalid);
    }
    Ok(())
}

/// Stores `pictures`, in order, as those of the `assistant_images` event at
/// `cursor`, whose `image_count` must be their number. More than
/// [`MAX_IMAGES`] or [`MAX_TOTAL`] bytes are `Invalid`.
pub async fn save(
    tx: &mut Transaction<'_, Postgres>,
    cursor: i64,
    pictures: &[Picture],
) -> Result<(), Fault> {
    let total: usize = pictures.iter().map(|picture| picture.data.len()).sum();
    if pictures.len() > MAX_IMAGES || total > MAX_TOTAL {
        return Err(Fault::Invalid);
    }
    for (position, picture) in (0_i16..).zip(pictures) {
        sqlx::query(
            "INSERT INTO croffle.chat_images (event_cursor, position, mime, data) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(cursor)
        .bind(position)
        .bind(picture.mime)
        .bind(picture.bytes())
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// One bounded batch of imported messages with pictures. The message
/// limits and image bytes were checked before opening the transaction.
pub async fn save_imported(
    tx: &mut Transaction<'_, Postgres>,
    cursors: &[i64],
    messages: &[&[Picture]],
) -> Result<(), Fault> {
    let count = messages.iter().map(|m| m.len()).sum();
    let mut events = Vec::with_capacity(count);
    let mut positions = Vec::with_capacity(count);
    let mut types = Vec::with_capacity(count);
    let mut data = Vec::with_capacity(count);
    for (&cursor, pictures) in cursors.iter().zip(messages) {
        for (position, picture) in (0_i16..).zip(pictures.iter()) {
            events.push(cursor);
            positions.push(position);
            types.push(picture.mime());
            data.push(picture.bytes());
        }
    }
    sqlx::query(
        "INSERT INTO croffle.chat_images (event_cursor, position, mime, data) \
         SELECT * FROM unnest($1::bigint[], $2::smallint[], $3::text[], $4::bytea[])",
    )
    .bind(&events)
    .bind(&positions)
    .bind(&types)
    .bind(&data)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The pictures of the event at `cursor`, in order; none for an event
/// without any.
pub async fn load(pool: &PgPool, cursor: i64) -> Result<Vec<Picture>, Fault> {
    let rows: Vec<(String, Vec<u8>)> = sqlx::query_as(concat!(
        "SELECT i.mime, i.data FROM croffle.events e \
         JOIN croffle.chat_images i ON i.event_cursor = ",
        original!("e"),
        " WHERE e.cursor = $1 ORDER BY i.position",
    ))
    .bind(cursor)
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(Picture::stored).collect()
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    /// A 3x2 gray JPEG.
    const GRAY: &str = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAKBueIx4ZKCMgoy0qqC+8P//8Nzc8P//////////////////////////////////////////////////////////wAALCAACAAMBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAAAP/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AP//Z";
    /// Offset of the big-endian height, then the width, in [`GRAY`].
    const GRAY_HEIGHT: usize = 94;

    pub(super) fn jpeg_file() -> Vec<u8> {
        STANDARD.decode(GRAY).expect("base64")
    }

    pub(super) fn progressive_file(scans: usize) -> Vec<u8> {
        let mut file = vec![0xff, 0xd8, 0xff, 0xdb, 0, 0x43, 0];
        file.extend_from_slice(&[1; 64]);
        file.extend_from_slice(&[
            0xff, 0xc2, 0, 0x0b, 8, 0, 8, 0, 8, 1, 1, 0x11, 0, 0xff, 0xc4, 0, 0x14, 0x10, 1,
        ]);
        file.extend_from_slice(&[0; 15]);
        file.push(1);
        for _ in 0..scans {
            file.extend_from_slice(&[0xff, 0xda, 0, 8, 1, 1, 0, 1, 0x3f, 0, 0, 0, 0]);
        }
        file.extend_from_slice(&JPEG_END);
        file
    }

    pub(super) fn camera_progressive_file() -> Vec<u8> {
        // A 16x16 RGB gradient, encoded with the usual ten progressive scans.
        STANDARD.decode("/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAMCAgICAgMCAgIDAwMDBAYEBAQEBAgGBgUGCQgKCgkICQkKDA8MCgsOCwkJDRENDg8QEBEQCgwSExIQEw8QEBD/2wBDAQMDAwQDBAgEBAgQCwkLEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBD/wgARCAAQABADASIAAhEBAxEB/8QAFgABAQEAAAAAAAAAAAAAAAAAAAYH/8QAFQEBAQAAAAAAAAAAAAAAAAAABgf/2gAMAwEAAhADEAAAAcrTxxR//8QAFRABAQAAAAAAAAAAAAAAAAAAABP/2gAIAQEAAQUCuuuu/8QAFhEAAwAAAAAAAAAAAAAAAAAAABZi/9oACAEDAQE/AXyj/8QAFhEAAwAAAAAAAAAAAAAAAAAAABdi/9oACAECAQE/AV1J/8QAFBABAAAAAAAAAAAAAAAAAAAAIP/aAAgBAQAGPwIf/8QAFRABAQAAAAAAAAAAAAAAAAAAAHH/2gAIAQEAAT8hpSlP/9oADAMBAAIAAwAAABDL/8QAFhEAAwAAAAAAAAAAAAAAAAAAABHw/9oACAEDAQE/EJZ//8QAFhEAAwAAAAAAAAAAAAAAAAAAABHw/9oACAECAQE/EJR//8QAFRABAQAAAAAAAAAAAAAAAAAAABH/2gAIAQEAAT8Qllll/9k=").expect("base64")
    }

    fn app1(file: &mut Vec<u8>, payload: &[u8]) {
        file.extend_from_slice(&[0xff, 0xe1]);
        file.extend_from_slice(
            &u16::try_from(payload.len() + 2)
                .expect("APP1 length")
                .to_be_bytes(),
        );
        file.extend_from_slice(payload);
    }

    pub(super) fn fragmented_metadata_file() -> Vec<u8> {
        let mut file = vec![0xff, 0xd8];
        let mut segment = b"http://ns.adobe.com/xmp/extension/\0".to_vec();
        segment.extend_from_slice(&[b'A'; 32]);
        segment.extend_from_slice(&100_u32.to_be_bytes());
        segment.extend_from_slice(&1_u32.to_be_bytes());
        for _ in 0..201 {
            app1(&mut file, &segment);
        }
        file.extend_from_slice(&jpeg_file()[2..]);
        file
    }

    pub(super) fn extended_metadata_file() -> Vec<u8> {
        let mut packet = br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">"#.to_vec();
        let end = b"</rdf:RDF></x:xmpmeta>";
        packet.resize(MAX_BYTES - 8192 - end.len(), b' ');
        packet.extend_from_slice(end);
        // The GUID is the MD5 of this complete XML packet.
        let guid = b"5FC211854D9A1646721B77DADD0B1CB5";
        let mut file = vec![0xff, 0xd8];
        app1(
            &mut file,
            concat!(
                "http://ns.adobe.com/xap/1.0/\0",
                "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF ",
                "xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">",
                "<rdf:Description xmlns:xmpNote=\"http://ns.adobe.com/xmp/note/\" ",
                "xmpNote:HasExtendedXMP=\"5FC211854D9A1646721B77DADD0B1CB5\"/>",
                "</rdf:RDF></x:xmpmeta>"
            )
            .as_bytes(),
        );
        let prefix = b"http://ns.adobe.com/xmp/extension/\0";
        let chunk_size = u16::MAX as usize - 2 - prefix.len() - 40;
        for (index, chunk) in packet.chunks(chunk_size).enumerate() {
            let mut segment = prefix.to_vec();
            segment.extend_from_slice(guid);
            segment.extend_from_slice(&u32::try_from(packet.len()).expect("packet").to_be_bytes());
            segment.extend_from_slice(
                &u32::try_from(index * chunk_size)
                    .expect("offset")
                    .to_be_bytes(),
            );
            segment.extend_from_slice(chunk);
            app1(&mut file, &segment);
        }
        file.extend_from_slice(&jpeg_file()[2..]);
        assert!(file.len() <= MAX_BYTES);
        file.resize(MAX_BYTES, 0);
        file
    }

    #[test]
    fn extended_metadata_is_counted_wherever_the_decoder_finds_it() {
        let mut segment = b"http://ns.adobe.com/xmp/extension/\0".to_vec();
        segment.extend_from_slice(&[0; 40]);
        for before in [&[][..], &[1, 2, 3], &[0xff, 0xff], &[0xff, 0, 0xff, 0]] {
            let mut file = vec![0xff, 0xd8];
            for _ in 0..3 {
                file.extend_from_slice(before);
                app1(&mut file, &segment);
            }
            assert!(few_xmp(&file, 3), "{before:?}");
            assert!(!few_xmp(&file, 2), "{before:?}");
        }
        // Inside another segment it is data; cut anywhere, it is no panic.
        let mut file = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 0xff, 0xe1];
        app1(&mut file, &segment);
        assert!(few_xmp(&file, 1));
        for end in 0..file.len() {
            assert!(few_xmp(&file[..end], 1));
        }
    }

    #[test]
    fn progressive_scan_work_is_bounded() {
        assert!(refused(JPEG, progressive_file(65)));
    }

    #[test]
    fn extended_metadata_fragment_work_is_bounded() {
        assert!(refused(JPEG, fragmented_metadata_file()));
    }

    #[test]
    fn ordinary_progressive_and_full_sized_extended_metadata_are_kept() {
        let progressive = camera_progressive_file();
        assert_eq!(
            progressive
                .windows(2)
                .filter(|pair| *pair == [0xff, 0xda])
                .count(),
            10
        );
        let metadata = extended_metadata_file();
        let mut decoder = JpegDecoder::new(Cursor::new(&metadata[..]));
        decoder.decode_headers().expect("extended XMP headers");
        assert_eq!(
            decoder
                .info()
                .expect("JPEG info")
                .extended_xmp
                .as_ref()
                .map(Vec::len),
            Some(MAX_BYTES - 8192)
        );
        for file in [progressive, metadata] {
            let picture = Picture::new(JPEG, file.clone()).expect("ordinary JPEG");
            assert_eq!(picture.bytes(), file);
        }
    }

    fn png_file(width: u32, height: u32) -> Vec<u8> {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::One);
        let mut writer = encoder.write_header().expect("header");
        let rows = vec![0; width.div_ceil(8) as usize * height as usize];
        writer.write_image_data(&rows).expect("rows");
        writer.finish().expect("end");
        file
    }

    fn refused(mime: &str, data: Vec<u8>) -> bool {
        matches!(Picture::new(mime, data), Err(Fault::Invalid))
    }

    #[test]
    fn complete_files_are_kept_as_they_came() {
        for (mime, file) in [(PNG, png_file(3, 2)), (JPEG, jpeg_file())] {
            let picture = Picture::new(mime, file.clone()).expect(mime);
            assert_eq!((picture.mime(), picture.bytes()), (mime, &file[..]));
        }
        // Phones append their own data to a JPEG.
        let mut appended = jpeg_file();
        appended.extend_from_slice(b"SEFT");
        assert!(Picture::new(JPEG, appended).is_ok());
    }

    #[test]
    fn the_bytes_must_be_what_the_type_says() {
        assert!(refused(PNG, jpeg_file()));
        assert!(refused(JPEG, png_file(3, 2)));
        for mime in ["image/gif", "image/svg+xml", "IMAGE/PNG", ""] {
            assert!(refused(mime, png_file(3, 2)), "{mime}");
        }
        for mime in [PNG, JPEG] {
            assert!(refused(mime, Vec::new()), "{mime}");
            assert!(refused(mime, b"<svg/>".to_vec()), "{mime}");
        }
    }

    #[test]
    fn broken_and_truncated_files_are_refused() {
        for (mime, file) in [(PNG, png_file(3, 2)), (JPEG, jpeg_file())] {
            for kept in [file.len() / 2, file.len() - 2] {
                assert!(refused(mime, file[..kept].to_vec()), "{mime} {kept}");
            }
        }
        let mut flipped = png_file(3, 2);
        // In the data of the IDAT chunk, which its checksum covers.
        let end = flipped.len() - 12;
        flipped[end - 6] ^= 1;
        assert!(refused(PNG, flipped));
    }

    #[test]
    fn size_limits_hold_before_anything_is_decoded() {
        assert!(Picture::new(PNG, png_file(8000, 1)).is_ok());
        assert!(refused(PNG, png_file(8001, 1)));
        assert!(refused(PNG, png_file(1, 8001)));
        // Each side fits, but not their product.
        assert!(refused(PNG, png_file(8000, 5001)));

        let mut huge = jpeg_file();
        assert_eq!(huge[GRAY_HEIGHT..GRAY_HEIGHT + 4], [0, 2, 0, 3]);
        huge[GRAY_HEIGHT..GRAY_HEIGHT + 4].copy_from_slice(&[0x1f, 0x41, 0, 3]);
        assert!(refused(JPEG, huge));

        let mut long = jpeg_file();
        long.resize(MAX_BYTES, 0);
        assert!(Picture::new(JPEG, long.clone()).is_ok());
        long.push(0);
        assert!(refused(JPEG, long));
    }

    #[tokio::test]
    async fn a_smaller_side_limit_applies_to_both_formats() {
        for (mime, data) in [(PNG, png_file(2, 3)), (JPEG, jpeg_file())] {
            assert!(matches!(
                Picture::decode_bounded(mime, data.clone(), 2).await,
                Err(Fault::Invalid)
            ));
            let accepted = Picture::decode_bounded(mime, data, 3).await.expect(mime);
            assert_eq!(accepted.mime(), mime);
        }
    }

    #[test]
    fn debug_output_has_no_bytes() {
        let picture = Picture::new(PNG, png_file(3, 2)).expect("png");
        let shown = format!("{picture:?}");
        assert_eq!(
            shown,
            format!(
                "Picture {{ mime: \"image/png\", len: {} }}",
                picture.bytes().len()
            )
        );
    }
}
