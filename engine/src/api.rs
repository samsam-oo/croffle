//! JSON API: pairing and the shared bot roster.
//!
//! - `POST /api/pair` `{"token":"<pairing token>","kind":"device"|"node"}`
//!   redeems a pairing token issued for exactly that kind and answers
//!   `{"id":n,"key":"<device key>","kind":"device"|"node"}`. A token of the
//!   other kind is `unauthorized` like an unknown one, counts against the
//!   limiter, and stays unused.
//! - `POST /api/nodes/pair` `{}` mints a single-use node pairing token,
//!   valid for five minutes, and answers `{"token":"<pairing token>"}`. It
//!   never mints device tokens; while
//!   [`MAX_NODE_INVITES`](crate::auth::MAX_NODE_INVITES) node tokens are
//!   unexpired it is `limited`.
//! - `GET /api/bots` lists the shared roster (bootstrapping the default bot
//!   once) as `[{"id":n,"name":"…","session_id":n}]`.
//! - `POST /api/bots` `{"name":"…"}` adds a bot with a session and answers
//!   `201 {"session_id":n}`.
//! - `GET /api/devices` lists every active device and node, oldest first,
//!   as `[{"id":n,"kind":"device"|"node","paired_at":ms,
//!   "last_ip":"…"|null,"client":"…"|null,"last_connected_at":ms|null,
//!   "name":"…"|null,"hostname":"…"|null}]`,
//!   never with key material. Times are Unix milliseconds. `last_ip` is
//!   the admitted client address of the last authenticated `/ws` (device)
//!   or `/node` (node) connection, or of the pairing before the first
//!   one; `client` is a coarse description such as `"Chrome on macOS"`
//!   (see [`crate::user_agent`]), for devices only; both are `null` for
//!   rows paired before they were kept. `name` and `hostname` are a node's
//!   names as in [`crate::nodes`], always `null` for devices.
//! - `POST /api/devices/{id}/revoke` `{}` revokes a device or node (the
//!   caller itself included), deleting it from the list and the database,
//!   and answers `{"id":n}`. Repeating it answers the same; an ID that was
//!   never paired is `invalid`. Live connections of the revoked key close
//!   at their next check.
//! - `POST /api/chat/history` `{"session_id":n,"before":n}` or
//!   `{"session_id":n,"after":n}` pages through one session's events,
//!   which a fresh `/ws` replay leaves out beyond its newest ones. It
//!   answers `{"events":[{"cursor":n,"actor_id":n,"kind":"…","bot_id":n,
//!   "session_id":n,"approval_id":n,"text":"…","created_at_ms":ms}],
//!   "more":bool}` with up to 40 of the session's events with a cursor
//!   below `before` (positive) or above `after` (not negative), the ones
//!   closest to it, oldest first;
//!   `more` tells whether the session has further events in that
//!   direction. `created_at_ms` is when the engine stored the event, in
//!   Unix milliseconds, or 0 when unknown (events stored before the time
//!   was kept). Exactly one of `before` and `after` is given; an unknown
//!   session is `invalid`.
//!
//! The node routes in [`crate::nodes`] reuse `device`, `read_json`, and
//! `respond` from here.
//!
//! The bot, device, chat history, and node invite routes need
//! `Authorization: Bearer <key>` of an active device; node keys are
//! refused. Request bodies must be
//! `application/json`, at most
//! [`MAX_JSON_BYTES`](crate::http::MAX_JSON_BYTES), and contain exactly the
//! documented fields. Errors are `{"error":"<code>"}` (see
//! [`Fault::code`]); keys, tokens, and names are never logged.

use axum::Extension;
use axum::body::Bytes;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use croffle_proto::v1;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::Fault;
use crate::auth::{Contact, DeviceInfo, Kind};
use crate::events::Bound;
use crate::http::{self, AppState, MAX_JSON_BYTES};
use crate::ingress::ClientAddr;
use crate::user_agent::Client;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PairRequest {
    token: String,
    kind: Kind,
}

#[derive(Serialize)]
struct Paired<'a> {
    id: i64,
    key: &'a str,
    kind: &'static str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateBot {
    name: String,
}

#[derive(Serialize)]
struct Created {
    session_id: i64,
}

/// Body of `POST /api/chat/history`: the session and exactly one bound.
#[derive(Deserialize)]
#[serde(untagged)]
enum HistoryRequest {
    Before(Older),
    After(Newer),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Older {
    session_id: i64,
    before: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Newer {
    session_id: i64,
    after: i64,
}

#[derive(Serialize)]
struct History {
    events: Vec<HistoryEvent>,
    more: bool,
}

#[derive(Serialize)]
struct HistoryEvent {
    cursor: i64,
    actor_id: i64,
    kind: String,
    bot_id: i64,
    session_id: i64,
    approval_id: i64,
    text: String,
    created_at_ms: i64,
}

impl From<v1::Event> for HistoryEvent {
    fn from(event: v1::Event) -> Self {
        Self {
            cursor: event.cursor,
            actor_id: event.actor_id,
            kind: event.kind,
            bot_id: event.bot_id,
            session_id: event.session_id,
            approval_id: event.approval_id,
            text: event.text,
            created_at_ms: event.created_at_ms,
        }
    }
}

/// The only accepted body of `POST /api/devices/{id}/revoke` and
/// `POST /api/nodes/pair`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Serialize)]
struct Invite {
    token: String,
}

/// Answer of `POST /api/devices/{id}/revoke`.
#[derive(Serialize)]
struct Revoked {
    id: i64,
}

#[derive(Serialize)]
struct Listed {
    id: i64,
    kind: &'static str,
    paired_at: i64,
    /// Serialized as its text form.
    last_ip: Option<std::net::IpAddr>,
    client: Option<String>,
    last_connected_at: Option<i64>,
    name: Option<String>,
    hostname: Option<String>,
}

impl From<DeviceInfo> for Listed {
    fn from(device: DeviceInfo) -> Self {
        Self {
            id: device.id,
            kind: device.kind.as_str(),
            paired_at: device.paired_at,
            last_ip: device.last_ip,
            client: device.client,
            last_connected_at: device.last_connected_at,
            name: device.name,
            hostname: device.hostname,
        }
    }
}

/// `POST /api/pair`.
pub(crate) async fn pair(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    request: Request,
) -> Response {
    let from = Contact {
        ip: client.ip(),
        client: Client::from_headers(request.headers()),
    };
    let body: PairRequest = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match state.auth.redeem(&body.token, body.kind, from).await {
        Ok(credentials) => respond(
            StatusCode::OK,
            &Paired {
                id: credentials.id,
                key: &credentials.key,
                kind: credentials.kind.as_str(),
            },
        ),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/nodes/pair`.
pub(crate) async fn pair_node(State(state): State<AppState>, request: Request) -> Response {
    if let Err(fault) = device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let Empty {} = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match state.auth.invite_node().await {
        Ok(token) => respond(StatusCode::OK, &Invite { token }),
        Err(fault) => http::fault(fault),
    }
}

/// `GET /api/bots`.
pub(crate) async fn bots(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let listed = async {
        let device = device(&state, &headers).await?;
        state.chat.bootstrap(device).await?;
        state.chat.list(device).await
    };
    match listed.await {
        Ok(bots) => respond(StatusCode::OK, &bots),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/bots`.
pub(crate) async fn create_bot(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let body: CreateBot = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match state.chat.create(device, &body.name).await {
        Ok(session_id) => respond(StatusCode::CREATED, &Created { session_id }),
        Err(fault) => http::fault(fault),
    }
}

/// `GET /api/devices`.
pub(crate) async fn devices(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let listed = async {
        device(&state, &headers).await?;
        state.auth.devices().await
    };
    match listed.await {
        Ok(devices) => respond(
            StatusCode::OK,
            &devices.into_iter().map(Listed::from).collect::<Vec<_>>(),
        ),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/devices/{id}/revoke`.
pub(crate) async fn revoke_device(
    State(state): State<AppState>,
    target: Result<Path<i64>, PathRejection>,
    request: Request,
) -> Response {
    if let Err(fault) = device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let Ok(Path(target)) = target else {
        return http::fault(Fault::Invalid);
    };
    let Empty {} = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match state.auth.revoke(target).await {
        Ok(()) => respond(StatusCode::OK, &Revoked { id: target }),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/chat/history`.
pub(crate) async fn chat_history(State(state): State<AppState>, request: Request) -> Response {
    if let Err(fault) = device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let (session_id, bound) = match read_json(request).await {
        Ok(HistoryRequest::Before(Older { session_id, before })) => {
            (session_id, Bound::Before(before))
        }
        Ok(HistoryRequest::After(Newer { session_id, after })) => (session_id, Bound::After(after)),
        Err(response) => return response,
    };
    match state.events.history(session_id, bound).await {
        Ok((events, more)) => respond(
            StatusCode::OK,
            &History {
                events: events.into_iter().map(HistoryEvent::from).collect(),
                more,
            },
        ),
        Err(fault) => http::fault(fault),
    }
}

/// The active device named by exactly one `Authorization: Bearer <key>`.
pub(crate) async fn device(state: &AppState, headers: &HeaderMap) -> Result<i64, Fault> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let (Some(value), None) = (values.next(), values.next()) else {
        return Err(Fault::Unauthorized);
    };
    let key = value
        .to_str()
        .ok()
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or(Fault::Unauthorized)?;
    let principal = state.auth.verify(key).await?;
    if principal.kind != Kind::Device {
        return Err(Fault::Forbidden);
    }
    Ok(principal.id)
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
