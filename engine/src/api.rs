//! JSON API: pairing and the shared bot roster.
//!
//! - `POST /api/pair` `{"token":"<pairing token>","kind":"device"|"node"}`
//!   redeems a pairing token issued for exactly that kind and answers
//!   `{"id":n,"key":"<device key>","kind":"device"|"node"}`. A token of the
//!   other kind is `unauthorized` like an unknown one, counts against the
//!   limiter, and stays unused. Owner setup and member invitations instead
//!   return 422 until the recipient supplies both `username` and `name`.
//!   Only those links accept these two extra fields. A member workspace
//!   that cannot be initialized gets 503 `member_setup_unavailable`.
//! - `POST /api/nodes/pair` `{}` mints a single-use node pairing token,
//!   valid for five minutes, and answers `{"token":"<pairing token>"}`. It
//!   never mints device tokens; while
//!   [`MAX_NODE_INVITES`](crate::auth::MAX_NODE_INVITES) node tokens are
//!   unexpired it is `limited`.
//! - `GET /api/nodes/linked` answers the calling device and its linked node,
//!   the node of its own computer, as `{"device_id":n,"node_id":n|null}`.
//! - `POST /api/nodes/linked` `{}` mints a single-use token, valid for five
//!   minutes, that pairs the calling device's linked node through
//!   `POST /api/pair` as kind `node`, and answers
//!   `{"token":"<pairing token>"}`. The device's earlier such token stops
//!   working. It is `conflict` while the device has a linked node. The new
//!   node starts pending like any other.
//! - `GET /api/bots` lists the shared roster as
//!   `[{"id":n,"name":"…","session_id":n}]`, initially `[]`.
//! - `POST /api/bots` `{"name":"…","ai":{"account_id":n,"model":"…"}}` adds
//!   a bot with a session and answers `201 {"session_id":n}`. `ai` is
//!   optional, never `null`: without it the bot follows the engine's
//!   default AI; with it the bot is stored together with that account and
//!   model as its only AI step (an empty model is the CLI's default), of
//!   the account's provider. An unknown account or a malformed model is
//!   `invalid` and an account not signed in is `conflict`; neither adds a
//!   bot.
//! - `POST /api/bots/delete` `{"bot_id":n}` permanently retires the bot
//!   and every private chat containing it, including archived and group
//!   chats. History stays in storage. Answers `200 {"ok":true}`, `invalid`
//!   for an unknown or already deleted bot, or `conflict` for a bot still
//!   in use or assigned to a channel.
//! - `POST /api/bots/import` adds a new bot as above with at least one of
//!   `soul`, `memory` (Markdown), `skills` (up to 64 disabled drafts
//!   with `title`, `summary`, and `content`), `notes` (up to 512 plain
//!   documents with `title` and `content`), or `chats` (up to 512 private
//!   chats with `title` and `messages`). The 50,000 messages allowed in
//!   total carry `role`, `text`, `created_at_ms`, and optional `images`
//!   with `mime` and base64 `data`. No message starts a turn. Imported
//!   chats start archived. The returned session is the new, unarchived
//!   primary chat. Nothing is imported on error.
//! - `GET /api/devices` lists every active device and node, oldest first,
//!   as `[{"id":n,"kind":"device"|"node","paired_at":ms,
//!   "last_ip":"…"|null,"client":"…"|null,"last_connected_at":ms|null,
//!   "name":"…"|null,"hostname":"…"|null,"linked_device_id"?:n}]`,
//!   never with key material. Times are Unix milliseconds. `last_ip` is
//!   the admitted client address of the last authenticated `/ws` (device)
//!   or `/node` (node) connection, or of the pairing before the first
//!   one; `client` is a coarse description such as `"Chrome on macOS"`
//!   (see [`crate::user_agent`]), for devices only; both are `null` for
//!   rows paired before they were kept. `name` and `hostname` are a node's
//!   names as in [`crate::nodes`], always `null` for devices.
//!   `linked_device_id` is the device a linked node belongs to, left out
//!   for every other row.
//! - `POST /api/devices/{id}/revoke` `{}` revokes a device or node (the
//!   caller itself included), deleting it from the list and the database,
//!   a device together with its linked node, and answers `{"id":n}`.
//!   Repeating it answers the same; an ID that was never paired is
//!   `invalid`. Live connections of a revoked key close at their next
//!   check.
//! - `POST /api/chat/history` `{"session_id":n,"before":n}` or
//!   `{"session_id":n,"after":n}` pages through one session's events,
//!   which a fresh `/ws` replay leaves out beyond its newest ones. It
//!   answers `{"events":[{"cursor":n,"actor_id":n,"kind":"…","bot_id":n,
//!   "session_id":n,"approval_id":n,"text":"…","created_at_ms":ms,
//!   "image_count":n,"call_id":n,"file_count":n,"reply_to":n}],"more":bool}`
//!   with up to 40 of the session's events with a cursor below `before` (positive) or above `after` (not
//!   negative), the ones closest to it, oldest first;
//!   `more` tells whether the session has further events in that
//!   direction. `created_at_ms` is when the engine stored the event or
//!   the source time of an imported message, in Unix milliseconds, or 0
//!   when unknown. `image_count` and
//!   `file_count` are how many images and files the event has. `call_id`
//!   is the cursor of the `ai_tool` event a `result` or `error` answers, or 0
//!   where it names none. `reply_to` names the message a `user` event
//!   answers, as `SendChat.reply_to` does, or is 0. Exactly one of `before`
//!   and `after` is given; an unknown session is `invalid`.
//!
//! The node routes in [`crate::nodes`] reuse `device`, `read_json`, and
//! `respond` from here.
//!
//! The bot, device, chat history, node invite, and linked node routes need
//! `Authorization: Bearer <key>` of an active device; node keys are
//! refused. Request bodies must be
//! `application/json`, at most
//! [`MAX_JSON_BYTES`](crate::http::MAX_JSON_BYTES) (for bot import,
//! [`http::MAX_BOT_IMPORT_BYTES`]), and contain exactly the documented
//! fields. Errors are `{"error":"<code>"}` (see
//! [`Fault::code`]); keys, tokens, and names are never logged.

use std::marker::PhantomData;

use axum::Extension;
use axum::body::Bytes;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use croffle_proto::v1;
use serde::de::value::MapAccessDeserializer;
use serde::de::{DeserializeOwned, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use tokio::sync::Semaphore;

use crate::Fault;
use crate::ai::data::BotModel;
use crate::auth::{Contact, DeviceInfo, Kind};
use crate::documents::import::{BotImport, Note, Skill};
use crate::events::{Bound, import};
use crate::http::{self, AppState, MAX_JSON_BYTES};
use crate::ingress::ClientAddr;
use crate::user_agent::Client;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PairRequest {
    token: String,
    kind: Kind,
    #[serde(default, deserialize_with = "crate::settings::present")]
    username: Option<String>,
    #[serde(default, deserialize_with = "crate::settings::present")]
    name: Option<String>,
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
    #[serde(default, deserialize_with = "optional_object")]
    ai: Option<BotModel>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteBot {
    bot_id: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportRequest {
    name: String,
    #[serde(default, deserialize_with = "optional_object")]
    ai: Option<BotModel>,
    #[serde(default, deserialize_with = "crate::settings::present")]
    soul: Option<String>,
    #[serde(default, deserialize_with = "crate::settings::present")]
    memory: Option<String>,
    #[serde(default)]
    skills: Vec<Skill>,
    #[serde(default)]
    notes: Vec<Note>,
    #[serde(default)]
    chats: import::Chats,
}

// Bound memory for simultaneous full-sized bodies, parsed text and images.
static IMPORTS: Semaphore = Semaphore::const_new(2);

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

#[derive(Serialize)]
struct Created {
    session_id: i64,
}

/// Body of `POST /api/chat/history`: the session and exactly one bound.
#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum HistoryRequest {
    Before(Older),
    After(Newer),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Older {
    session_id: i64,
    before: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Newer {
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
    image_count: u32,
    call_id: i64,
    file_count: u32,
    reply_to: i64,
    /// Only for an entry of a room.
    #[serde(skip_serializing_if = "Option::is_none")]
    post: Option<HistoryPost>,
}

/// [`v1::Post`]; what is absent has no field.
#[derive(Serialize)]
pub(crate) struct HistoryPost {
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
struct HistoryReaction {
    emoji: String,
    by: Vec<String>,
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
                .map(|reaction| HistoryReaction {
                    emoji: reaction.emoji,
                    by: reaction.by,
                })
                .collect(),
        }
    }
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
            image_count: event.image_count,
            call_id: event.call_id,
            file_count: event.file_count,
            reply_to: event.reply_to,
            post: event.post.map(|post| HistoryPost::from(*post)),
        }
    }
}

/// The only accepted body of `POST /api/devices/{id}/revoke`,
/// `POST /api/nodes/pair`, and `POST /api/nodes/linked`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Serialize)]
struct Invite {
    token: String,
}

/// Answer of `GET /api/nodes/linked`.
#[derive(Serialize)]
struct Linked {
    device_id: i64,
    node_id: Option<i64>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    linked_device_id: Option<i64>,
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
            linked_device_id: device.linked_device_id,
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
    let read = tokio::time::timeout(http::REQUEST_TIMEOUT, read_json(request));
    let body: PairRequest = match read.await {
        Ok(Ok(body)) => body,
        Ok(Err(response)) => return response,
        Err(_) => return http::timed_out(),
    };
    let profile = match (body.username.as_deref(), body.name.as_deref()) {
        (Some(username), Some(name)) => Some((username, name)),
        (None, None) => None,
        _ => return http::fault(Fault::Invalid),
    };
    match crate::accounts::routing::pair(&state, &body.token, body.kind, profile, from).await {
        Ok(None) => http::json(
            StatusCode::UNPROCESSABLE_ENTITY,
            r#"{"error":"profile_required"}"#,
        ),
        Ok(Some(credentials)) => respond(
            StatusCode::OK,
            &Paired {
                id: credentials.id,
                key: &credentials.key,
                kind: credentials.kind.as_str(),
            },
        ),
        Err(error) => error.response(),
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

/// `GET /api/nodes/linked`.
pub(crate) async fn linked_node(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let device_id = match device(&state, &headers).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    match state.auth.linked_node(device_id).await {
        Ok(node_id) => respond(StatusCode::OK, &Linked { device_id, node_id }),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/nodes/linked`.
pub(crate) async fn invite_linked_node(
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let Empty {} = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match state.auth.invite_linked_node(device).await {
        Ok(token) => respond(StatusCode::OK, &Invite { token }),
        Err(fault) => http::fault(fault),
    }
}

/// `GET /api/bots`.
pub(crate) async fn bots(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let listed = async {
        let device = device(&state, &headers).await?;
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
    match state.chat.create_with(device, &body.name, body.ai).await {
        Ok(session_id) => respond(StatusCode::CREATED, &Created { session_id }),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/bots/delete`.
pub(crate) async fn delete_bot(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let DeleteBot { bot_id } = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match crate::chat::delete_bot(&state, device, bot_id).await {
        Ok(()) => http::json(StatusCode::OK, r#"{"ok":true}"#),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/bots/import`. Only a device may submit the reviewed text.
pub(crate) async fn import_bot(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let Ok(permit) = IMPORTS.acquire().await else {
        return http::fault(Fault::Unavailable);
    };
    let bytes = match read_json_bytes(request, http::MAX_BOT_IMPORT_BYTES).await {
        Ok(bytes) => bytes,
        Err(response) => return response,
    };
    // Parsing and credential checks can scan tens of MiB. Keep that work
    // off the async executor, and finish all decoding before taking locks.
    let checked = tokio::task::spawn_blocking(move || {
        if !bytes.trim_ascii_start().starts_with(b"{") {
            return Err(Fault::Invalid);
        }
        let body: ImportRequest = serde_json::from_slice(&bytes).map_err(|_| Fault::Invalid)?;
        if bytes.len() > http::MAX_BOT_PROFILE_IMPORT_BYTES
            && body.chats.is_empty()
            && body.notes.is_empty()
        {
            return Ok(None);
        }
        let documents = BotImport::new(
            body.soul,
            body.memory,
            &body.skills,
            body.notes,
            !body.chats.is_empty(),
        )?;
        Ok(Some((permit, body.name, body.ai, documents, body.chats)))
    })
    .await;
    let (_permit, name, ai, documents, chats) = match checked {
        Ok(Ok(Some(input))) => input,
        Ok(Ok(None)) => {
            return http::json(
                StatusCode::PAYLOAD_TOO_LARGE,
                r#"{"error":"payload_too_large"}"#,
            );
        }
        Ok(Err(fault)) => return http::fault(fault),
        Err(_) => return http::fault(Fault::Unavailable),
    };
    let chats = match chats.decode().await {
        Ok(chats) => chats,
        Err(fault) => return http::fault(fault),
    };
    match state
        .chat
        .create_seeded(device, &name, ai, Some((documents, chats)))
        .await
    {
        Ok(session_id) => respond(StatusCode::CREATED, &Created { session_id }),
        Err(fault) => http::fault(fault),
    }
}

/// `GET /api/devices`.
pub(crate) async fn devices(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let listed = async {
        device(&state, &headers).await?;
        listed_devices(&state).await
    };
    match listed.await {
        Ok(devices) => respond(StatusCode::OK, &devices),
        Err(fault) => http::fault(fault),
    }
}

/// What [`devices`] answers.
pub(crate) async fn listed_devices(state: &AppState) -> Result<impl Serialize, Fault> {
    let devices = state.auth.devices().await?;
    Ok(devices.into_iter().map(Listed::from).collect::<Vec<_>>())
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
    let asked: HistoryRequest = match read_json(request).await {
        Ok(asked) => asked,
        Err(response) => return response,
    };
    match history(&state, asked).await {
        Ok(history) => respond(StatusCode::OK, &history),
        Err(fault) => http::fault(fault),
    }
}

/// What [`chat_history`] answers `asked`.
pub(crate) async fn history(
    state: &AppState,
    asked: HistoryRequest,
) -> Result<impl Serialize, Fault> {
    let (session_id, bound) = match asked {
        HistoryRequest::Before(Older { session_id, before }) => (session_id, Bound::Before(before)),
        HistoryRequest::After(Newer { session_id, after }) => (session_id, Bound::After(after)),
    };
    let (events, more) = state.events.history(session_id, bound).await?;
    Ok(History {
        events: events.into_iter().map(HistoryEvent::from).collect(),
        more,
    })
}

/// The active device named by exactly one `Authorization: Bearer <key>`, or
/// the one the engine itself calls the handler for ([`AppState::acting`]).
pub(crate) async fn device(state: &AppState, headers: &HeaderMap) -> Result<i64, Fault> {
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
