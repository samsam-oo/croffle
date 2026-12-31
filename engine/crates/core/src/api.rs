//! Reading a JSON request of an active device and answering it.

use std::marker::PhantomData;

use axum::body::Bytes;
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use serde::de::value::MapAccessDeserializer;
use serde::de::{DeserializeOwned, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::Fault;
use crate::auth::Kind;
use crate::http::{self, MAX_JSON_BYTES};
use crate::state::Base;

/// A field that may be absent but must otherwise be a JSON object: neither
/// `null` nor an array, which a derived struct alone would also accept.
pub(crate) fn optional_object<'de, D, T>(de: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    object(de).map(Some)
}

pub(crate) fn object<'de, D, T>(de: D) -> Result<T, D::Error>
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
pub(crate) async fn device(state: &Base, headers: &HeaderMap) -> Result<i64, Fault> {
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

pub(crate) fn bearer(headers: &HeaderMap) -> Result<&str, Fault> {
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
pub(crate) async fn read_json<T: DeserializeOwned>(request: Request) -> Result<T, Response> {
    read_json_within(request, MAX_JSON_BYTES).await
}

/// [`read_json`] for a route that takes a body of at most `limit` bytes,
/// the limit [`http`] lets through for that route.
pub(crate) async fn read_json_within<T: DeserializeOwned>(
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
pub(crate) async fn read_json_bytes(request: Request, limit: usize) -> Result<Bytes, Response> {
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

pub(crate) fn respond(status: StatusCode, body: &impl Serialize) -> Response {
    match serde_json::to_vec(body) {
        Ok(bytes) => http::json(status, bytes),
        Err(_) => http::fault(Fault::Unavailable),
    }
}
