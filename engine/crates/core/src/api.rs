//! Reading a JSON request of an active device and answering it.

use std::marker::PhantomData;

use axum::body::Bytes;
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use croffle_proto::v1;
use serde::de::value::MapAccessDeserializer;
use serde::de::{DeserializeOwned, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::Fault;
use crate::auth::Kind;
use crate::http::{self, MAX_JSON_BYTES};
use crate::state::Base;

/// A field that may be absent but must otherwise be a JSON object: neither
/// `null` nor an array, which a derived struct alone would also accept.
pub fn optional_object<'de, D, T>(de: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    object(de).map(Some)
}

pub fn object<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Object<T>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
        type Value = T;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an object")
        }

        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    de.deserialize_map(Object(PhantomData))
}

/// The active device named by exactly one `Authorization: Bearer <key>`, or
/// the one the engine itself calls the handler for ([`AppState::acting`]).
pub async fn device(state: &Base, headers: &HeaderMap) -> Result<i64, Fault> {
    if let Some(device) = state.device {
        state.auth.check(device, Kind::Device).await?;
        return Ok(device);
    }
    let principal = state.auth.verify(bearer(headers)?).await?;
    if principal.kind != Kind::Device {
        return Err(Fault::Forbidden);
    }
    Ok(principal.id)
}

pub fn bearer(headers: &HeaderMap) -> Result<&str, Fault> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let (Some(value), None) = (values.next(), values.next()) else {
        return Err(Fault::Unauthorized);
    };
    value
        .to_str()
        .ok()
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or(Fault::Unauthorized)
}

/// Reads a JSON object of at most [`MAX_JSON_BYTES`] into `T`, rejecting
/// other media types, other JSON values, unknown or duplicate fields, and
/// trailing data.
pub async fn read_json<T: DeserializeOwned>(request: Request) -> Result<T, Response> {
    read_json_within(request, MAX_JSON_BYTES).await
}

/// [`read_json`] for a route that takes a body of at most `limit` bytes,
/// the limit [`http`] lets through for that route.
pub async fn read_json_within<T: DeserializeOwned>(
    request: Request,
    limit: usize,
) -> Result<T, Response> {
    let bytes = read_json_bytes(request, limit).await?;
    // Derived structs also deserialize from arrays; only objects are valid.
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return Err(http::fault(Fault::Invalid));
    }
    serde_json::from_slice(&bytes).map_err(|_| http::fault(Fault::Invalid))
}

/// The body of a JSON request of at most `limit` bytes, not yet parsed;
/// other media types are refused.
pub async fn read_json_bytes(request: Request, limit: usize) -> Result<Bytes, Response> {
    let is_json = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value.eq_ignore_ascii_case("application/json")
                || value.eq_ignore_ascii_case("application/json; charset=utf-8")
        });
    if !is_json
        || request
            .headers()
            .get_all(header::CONTENT_TYPE)
            .iter()
            .count()
            != 1
    {
        return Err(http::json(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            r#"{"error":"unsupported_media_type"}"#,
        ));
    }
    axum::body::to_bytes(request.into_body(), limit)
        .await
        .map_err(|_| {
            http::json(
                StatusCode::PAYLOAD_TOO_LARGE,
                r#"{"error":"payload_too_large"}"#,
            )
        })
}

pub fn respond(status: StatusCode, body: &impl Serialize) -> Response {
    match serde_json::to_vec(body) {
        Ok(bytes) => http::json(status, bytes),
        Err(_) => http::fault(Fault::Unavailable),
    }
}

/// [`v1::Post`]; what is absent has no field.
#[derive(Serialize)]
pub struct HistoryPost {
    room_seq: i64,
    author: String,
    author_bot: i64,
    id: String,
    step: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    to: String,
    #[serde(skip_serializing_if = "zero")]
    to_bot: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    answers: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    quote: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    batch: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<HistoryFile>,
    #[serde(skip_serializing_if = "String::is_empty")]
    of: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    emoji: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    on: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    deleted: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    edited: bool,
    #[serde(skip_serializing_if = "zero")]
    changed: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reactions: Vec<HistoryReaction>,
}

/// [`v1::PostReaction`].
#[derive(Serialize)]
pub struct HistoryReaction {
    emoji: String,
    by: Vec<String>,
}

/// [`v1::ChatReactions`] in the snake_case domain history representation.
#[derive(Serialize)]
pub struct HistoryChatReactions {
    changed: i64,
    reactions: Vec<HistoryReaction>,
}

impl From<v1::PostReaction> for HistoryReaction {
    fn from(reaction: v1::PostReaction) -> Self {
        Self {
            emoji: reaction.emoji,
            by: reaction.by,
        }
    }
}

impl From<v1::ChatReactions> for HistoryChatReactions {
    fn from(reactions: v1::ChatReactions) -> Self {
        Self {
            changed: reactions.changed,
            reactions: reactions
                .reactions
                .into_iter()
                .map(HistoryReaction::from)
                .collect(),
        }
    }
}

/// [`v1::PostFile`].
#[derive(Serialize)]
struct HistoryFile {
    id: String,
    name: String,
    r#type: String,
    size: u32,
    image: bool,
}

impl From<v1::PostFile> for HistoryFile {
    fn from(file: v1::PostFile) -> Self {
        Self {
            id: file.id,
            name: file.name,
            r#type: file.r#type,
            size: file.size,
            image: file.image,
        }
    }
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn zero(number: &i64) -> bool {
    *number == 0
}

impl From<v1::Post> for HistoryPost {
    fn from(post: v1::Post) -> Self {
        Self {
            room_seq: post.room_seq,
            author: post.author,
            author_bot: post.author_bot,
            id: post.id,
            step: post.step,
            to: post.to,
            to_bot: post.to_bot,
            answers: post.answers,
            quote: post.quote,
            batch: post.batch,
            files: post.files.into_iter().map(HistoryFile::from).collect(),
            of: post.of,
            emoji: post.emoji,
            on: post.on,
            deleted: post.deleted,
            edited: post.edited,
            changed: post.changed,
            reactions: post
                .reactions
                .into_iter()
                .map(HistoryReaction::from)
                .collect(),
        }
    }
}
