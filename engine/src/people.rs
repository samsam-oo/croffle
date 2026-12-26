//! Shared rooms between accounts or independent engines. Only the owner's paired devices
//! see [`Local`] and [`Pending`]. The separate machine route exchanges the
//! public [`Timeline`], never a device key, private brief, policy or draft.

mod ai;
mod policy;
mod transport;
mod workflow;

use std::time::Duration;

use axum::Extension;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use tokio::task::JoinSet;
use tokio::time::{self, MissedTickBehavior};

use crate::auth::Kind;
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::{Fault, api, guard};

pub(crate) use policy::label;
pub(crate) use transport::refresh;
pub(crate) use transport::{chat, exchange, post_question};

pub(crate) const AI_TIMEOUT: Duration = Duration::from_secs(90);
pub(crate) const MAX_TEXT: usize = 4096;
const CONFIRM: &str = "Yes, please ask.";
const CANCEL: &str = "No, thanks.";

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    id: String,
    name: String,
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Member {
    id: String,
    name: String,
    #[serde(deserialize_with = "Option::deserialize")]
    bot: Option<String>,
    allow_bots: bool,
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Message {
    id: String,
    author: String,
    kind: String,
    #[serde(deserialize_with = "Option::deserialize")]
    target: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    reply_to: Option<String>,
    text: String,
    via_bot: bool,
}

impl Message {
    fn question(
        author: String,
        target: Option<String>,
        text: String,
        via_bot: bool,
    ) -> Result<Self, Fault> {
        Ok(Self {
            id: id()?,
            author,
            kind: "message".into(),
            target,
            reply_to: None,
            text,
            via_bot,
        })
    }
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Timeline {
    id: String,
    title: String,
    host: String,
    status: String,
    members: Vec<Member>,
    messages: Vec<Message>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Local {
    #[serde(rename = "local", serialize_with = "is_local")]
    local_policy: Option<i64>,
    me: String,
    bot_id: Option<i64>,
    rules: String,
    revision: i64,
    #[sqlx(json)]
    room: Timeline,
}

fn is_local<S: serde::Serializer>(policy: &Option<i64>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_bool(policy.is_some())
}

#[derive(Serialize)]
struct Pending {
    room: String,
    request: String,
    question: String,
    requester: String,
    via_bot: bool,
    draft: String,
    rule: String,
}

#[derive(Serialize)]
struct Notice {
    room: String,
    bot_id: i64,
}

fn id() -> Result<String, Fault> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| Fault::Unavailable)?;
    Ok(hex::encode(bytes))
}

pub(crate) fn check_text(text: &str, max: usize) -> Result<(), Fault> {
    if text.len() > max
        || text.trim().is_empty()
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(Fault::Invalid);
    }
    guard::check(text)
}

/// Both ends of a local test request must be on loopback. In particular a
/// loopback peer behind a proxy does not make its remote client local.
fn loopback(headers: &HeaderMap, client: &ClientAddr) -> bool {
    client.ip().is_loopback()
        && http::own_origin(headers, client)
            .as_ref()
            .is_some_and(http::loopback_origin)
}

/// A private decision, policy change or delegated post must still have
/// device authority at commit. Take this lock before the room lock.
async fn device(tx: &mut Transaction<'_, Postgres>, device: i64) -> Result<(), Fault> {
    sqlx::query_scalar::<_, i64>(
        "SELECT id FROM croffle.devices WHERE id = $1 AND kind = 'device' FOR SHARE",
    )
    .bind(device)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Unauthorized)?;
    Ok(())
}

async fn local(state: &AppState, room: &str) -> Result<Local, Fault> {
    sqlx::query_as("SELECT me, bot_id, rules, revision, local_policy, timeline AS room FROM croffle.people_rooms WHERE id = $1")
        .bind(room)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(Fault::Invalid)
}

async fn locked(tx: &mut Transaction<'_, Postgres>, room: &str) -> Result<Local, Fault> {
    sqlx::query_as("SELECT me, bot_id, rules, revision, local_policy, timeline AS room FROM croffle.people_rooms WHERE id = $1 FOR UPDATE")
        .bind(room)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Fault::Invalid)
}

/// Both the settings editor and a permanent grant compare-and-set the same
/// private policy. An empty string withdraws all instructions.
async fn rules(
    tx: &mut Transaction<'_, Postgres>,
    room: &str,
    rules: &str,
    revision: i64,
) -> Result<(), Fault> {
    if !rules.is_empty() {
        check_text(rules, MAX_TEXT)?;
    }
    let changed = sqlx::query(
        "UPDATE croffle.people_rooms SET rules = $2, revision = revision + 1 \
         WHERE id = $1 AND revision = $3 AND status = 'active' AND bot_id IS NOT NULL",
    )
    .bind(room)
    .bind(rules)
    .bind(revision)
    .execute(&mut **tx)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(Fault::Conflict);
    }
    Ok(())
}

#[derive(Serialize)]
struct Overview {
    profile: Profile,
    rooms: Vec<Local>,
    pending: Vec<Pending>,
}

pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match overview(&state, &headers).await {
        Ok(response) => response,
        Err(fault) => http::fault(fault),
    }
}

/// A weak validator for the owner's view. Timelines are append-only; the
/// room version covers roster growth, messages and status. Opening or
/// deciding a private request may precede its visible effect in the room.
/// Read the validator *first* so a concurrent change cannot be missed by the
/// next poll. Unchanged polls never fetch a transcript, draft or rule.
async fn overview(state: &AppState, headers: &HeaderMap) -> Result<Response, Fault> {
    api::device(state, headers).await?;
    let profile = transport::profile(state).await?;
    transport::refresh(state).await?;
    let mut hash = Sha256::new();
    hash.update(&profile.id);
    hash.update(&profile.name);
    hash.update([0]);
    let visible: Vec<(String, i32, i64)> = sqlx::query_as(
        "SELECT id, version, revision FROM croffle.people_rooms \
         WHERE status <> 'closed' OR id IN (SELECT id FROM croffle.people_rooms \
             WHERE status = 'closed' ORDER BY created_at DESC, id DESC LIMIT 32) \
         ORDER BY created_at DESC, id DESC",
    )
    .fetch_all(&state.pool)
    .await?;
    let mut ids = Vec::with_capacity(visible.len());
    for (room, version, revision) in visible {
        hash.update(&room);
        hash.update(version.to_be_bytes());
        hash.update(revision.to_be_bytes());
        ids.push(room);
    }
    hash.update([0]);
    let inbox: Vec<(String, String)> = sqlx::query_as(
        "SELECT room, confirmation FROM croffle.people_requests \
         WHERE confirmation IS NOT NULL AND decision IS NULL AND room = ANY($1) \
         ORDER BY room, confirmation",
    )
    .bind(&ids)
    .fetch_all(&state.pool)
    .await?;
    for (room, request) in inbox {
        hash.update(room);
        hash.update(request);
    }
    let tag = HeaderValue::from_str(&format!("W/\"{}\"", hex::encode(hash.finalize())))
        .map_err(|_| Fault::Unavailable)?;
    let mut response = if headers.get(header::IF_NONE_MATCH) == Some(&tag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let rooms = sqlx::query_as(
            "SELECT me, bot_id, rules, revision, local_policy, timeline AS room FROM croffle.people_rooms \
             WHERE id = ANY($1) ORDER BY created_at DESC, id DESC",
        )
        .bind(&ids)
        .fetch_all(&state.pool)
        .await?;
        let pending = workflow::pending(state, &rooms).await?;
        api::respond(
            StatusCode::OK,
            &Overview {
                profile,
                rooms,
                pending,
            },
        )
    };
    response.headers_mut().insert(header::ETAG, tag);
    Ok(response)
}

#[derive(Serialize)]
struct Notices {
    pending: Vec<Notice>,
}

/// Only enough to show a notice by the owner's bot while outside a room.
pub(crate) async fn pending(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(fault) = api::device(&state, &headers).await {
        return http::fault(fault);
    }
    match workflow::notices(&state).await {
        Ok(pending) => api::respond(StatusCode::OK, &Notices { pending }),
        Err(fault) => http::fault(fault),
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Profile {
        name: String,
    },
    Create {
        title: String,
        #[serde(deserialize_with = "Option::deserialize")]
        bot_id: Option<i64>,
        allow_bots: bool,
    },
    Invite {
        room: String,
    },
    Join {
        code: String,
        #[serde(deserialize_with = "Option::deserialize")]
        bot_id: Option<i64>,
        allow_bots: bool,
    },
    Start {
        room: String,
    },
    Close {
        room: String,
    },
    Rules {
        room: String,
        rules: String,
        revision: i64,
    },
    Send {
        room: String,
        #[serde(deserialize_with = "Option::deserialize")]
        target: Option<String>,
        text: String,
        via_bot: bool,
    },
    Confirm {
        room: String,
        offer: String,
    },
    Cancel {
        room: String,
        offer: String,
    },
    Preview {
        room: String,
        request: String,
        text: String,
    },
    Resolve {
        room: String,
        request: String,
        action: String,
        text: String,
        rule: String,
    },
}

impl Change {
    fn validate_ids(&self) -> Result<(), Fault> {
        let (room, reference) = match self {
            Self::Profile { .. } | Self::Create { .. } | Self::Join { .. } => return Ok(()),
            Self::Invite { room }
            | Self::Start { room }
            | Self::Close { room }
            | Self::Rules { room, .. } => (room, None),
            Self::Send { room, target, .. } => (room, target.as_deref()),
            Self::Confirm { room, offer } | Self::Cancel { room, offer } => {
                (room, Some(offer.as_str()))
            }
            Self::Preview { room, request, .. } | Self::Resolve { room, request, .. } => {
                (room, Some(request.as_str()))
            }
        };
        if !policy::valid_id(room) || !reference.is_none_or(policy::valid_id) {
            return Err(Fault::Invalid);
        }
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum Receipt {
    Profile(Profile),
    Room { room: String },
    Invite { code: String },
    Preview { text: String },
    Done {},
}

pub(crate) async fn post(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    request: Request,
) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let origin = http::own_origin(request.headers(), &client);
    let change = match api::read_json_within(request, http::MAX_PEOPLE_BYTES).await {
        Ok(change) => change,
        Err(response) => return response,
    };
    let local_client =
        client.ip().is_loopback() && origin.as_ref().is_some_and(http::loopback_origin);
    match apply(&state, device, change, origin, local_client).await {
        Ok(receipt) => api::respond(StatusCode::OK, &receipt),
        Err(fault) => http::fault(fault),
    }
}

async fn apply(
    state: &AppState,
    device: i64,
    change: Change,
    origin: Option<url::Url>,
    local_client: bool,
) -> Result<Receipt, Fault> {
    change.validate_ids()?;
    let _pass = state.drain().interactive()?;
    state.auth.check(device, Kind::Device).await?;
    transport::refresh(state).await?;
    match change {
        Change::Profile { name } => {
            let profile = transport::rename(state, device, name).await?;
            return Ok(Receipt::Profile(profile));
        }
        Change::Create {
            title,
            bot_id,
            allow_bots,
        } => {
            let room = transport::create(state, title, bot_id, allow_bots).await?;
            return Ok(Receipt::Room { room });
        }
        Change::Invite { room } => {
            let origin = origin
                .filter(|url| url.scheme() == "https" || local_client)
                .ok_or(Fault::Forbidden)?;
            let code =
                transport::invite(state, &room, &origin.origin().ascii_serialization()).await?;
            return Ok(Receipt::Invite { code });
        }
        Change::Join {
            code,
            bot_id,
            allow_bots,
        } => {
            let room = transport::join(state, &code, bot_id, allow_bots, local_client).await?;
            return Ok(Receipt::Room { room });
        }
        Change::Start { room } => transport::start(state, &room).await?,
        Change::Close { room } => transport::close(state, &room).await?,
        Change::Rules {
            room,
            rules: text,
            revision,
        } => {
            let mut tx = state.pool.begin().await?;
            self::device(&mut tx, device).await?;
            rules(&mut tx, &room, &text, revision).await?;
            tx.commit().await?;
        }
        Change::Send {
            room,
            target,
            text,
            via_bot,
        } => {
            send(state, device, &room, target, text, via_bot).await?;
        }
        Change::Confirm { room, offer } => respond_to_offer(state, &room, offer, true).await?,
        Change::Cancel { room, offer } => respond_to_offer(state, &room, offer, false).await?,
        Change::Preview {
            room,
            request,
            text,
        } => {
            let text = workflow::preview(state, &room, &request, &text).await?;
            state.auth.check(device, Kind::Device).await?;
            check_text(&text, MAX_TEXT)?;
            return Ok(Receipt::Preview { text });
        }
        Change::Resolve {
            room,
            request,
            action,
            text,
            rule,
        } => {
            workflow::resolve(state, &room, &request, &action, &text, &rule, device).await?;
        }
    }
    Ok(Receipt::Done {})
}

async fn send(
    state: &AppState,
    device: i64,
    room: &str,
    target: Option<String>,
    text: String,
    via_bot: bool,
) -> Result<(), Fault> {
    check_text(&text, MAX_TEXT)?;
    let owner = local(state, room).await?;
    policy::can_send(&owner.room, &owner.me, target.as_deref(), via_bot)?;
    let text = if via_bot {
        let target = target.as_deref().ok_or(Fault::Invalid)?;
        let public = ai::delegate(state, &owner, target, &text).await?;
        check_text(&public, MAX_TEXT)?;
        // No lock during inference. A closed room, revoked device or changed
        // policy must not silently authorize publication of the old result.
        if owner.local_policy.is_some() {
            transport::refresh(state).await?;
        } else {
            transport::sync(state, room).await?;
        }
        state.auth.check(device, Kind::Device).await?;
        let now = local(state, room).await?;
        if owner.revision != now.revision
            || owner.bot_id != now.bot_id
            || owner.me != now.me
            || owner.room.members != now.room.members
        {
            return Err(Fault::Conflict);
        }
        policy::can_send(&now.room, &now.me, Some(target), true)?;
        public
    } else {
        text
    };
    let message = Message::question(owner.me, target, text, via_bot)?;
    if via_bot {
        transport::post_delegated(state, room, message, owner.revision, device).await
    } else {
        transport::post(state, room, message).await
    }
}

async fn respond_to_offer(
    state: &AppState,
    room: &str,
    offer: String,
    confirm: bool,
) -> Result<(), Fault> {
    let author = state.accounts.id().await?;
    let (kind, text) = if confirm {
        ("confirm", CONFIRM)
    } else {
        ("cancel", CANCEL)
    };
    // post checks this exact offer and its original requester under the
    // local room lock before anything can go to the host.
    transport::post(
        state,
        room,
        Message {
            id: id()?,
            author,
            kind: kind.into(),
            target: None,
            reply_to: Some(offer),
            text: text.into(),
            via_bot: false,
        },
    )
    .await
}

const POLL: Duration = Duration::from_secs(2);
const MAX_RUNNING: usize = 4;

/// All guests poll, including one retrying a leave. A host already has the
/// authoritative timeline and only needs a worker for its own bot.
async fn due(state: &AppState) -> Result<Vec<String>, Fault> {
    match state.auth.active().await {
        Ok(()) => transport::refresh(state).await?,
        Err(Fault::Forbidden) => return Ok(Vec::new()),
        Err(fault) => return Err(fault),
    }
    Ok(sqlx::query_scalar(
        "SELECT id FROM croffle.people_rooms \
         WHERE (worker_until IS NULL OR worker_until <= now()) AND (close_pending \
           OR (origin IS NOT NULL AND status <> 'closed') \
           OR (bot_id IS NOT NULL AND status = 'active' AND version >= 100)) \
         ORDER BY worker_until DESC NULLS LAST, id DESC",
    )
    .fetch_all(&state.pool)
    .await?)
}

/// Keep a bounded number of rooms in flight. Refill as soon as each one
/// finishes; a slow host or AI does not stall polling of the other rooms.
pub async fn worker(state: AppState) {
    let mut poll = time::interval(POLL);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut running: JoinSet<Result<(), Fault>> = JoinSet::new();
    let mut ready = Vec::new();
    loop {
        tokio::select! {
            _ = poll.tick(), if ready.is_empty() => match due(&state).await {
                Ok(rooms) => ready = rooms,
                Err(fault) => tracing::warn!(people.fault = fault.code(), "shared room scan failed"),
            },
            Some(result) = running.join_next(), if !running.is_empty() => match result {
                Ok(Ok(())) => {},
                Ok(Err(fault)) => tracing::warn!(people.fault = fault.code(), "shared room update failed"),
                Err(_) => tracing::error!("shared room worker interrupted"),
            },
        }
        while running.len() < MAX_RUNNING
            && let Some(room) = ready.pop()
        {
            let state = state.clone();
            running.spawn(async move { poll_room(&state, &room).await });
        }
    }
}

/// One complete pass, waiting for every update it starts. As in [`worker`],
/// a busy room is left for the next pass and failures do not cancel peers.
pub async fn tick(state: &AppState) -> Result<(), Fault> {
    let mut rooms = stream::iter(due(state).await?)
        .map(|room| async move { poll_room(state, &room).await })
        .buffer_unordered(MAX_RUNNING);
    let mut result = Ok(());
    while let Some(update) = rooms.next().await {
        result = result.and(update);
    }
    result
}

/// A database lease covers overlapping engines as well as concurrent passes.
/// Never hold a connection or row lock across a host request or an AI run.
async fn poll_room(state: &AppState, room: &str) -> Result<(), Fault> {
    let Ok(_pass) = state.drain().automatic() else {
        return Ok(());
    };
    let lease: Option<String> = sqlx::query_scalar(
        "UPDATE croffle.people_rooms SET worker_until = clock_timestamp() + make_interval(secs => $2) \
         WHERE id = $1 AND (worker_until IS NULL OR worker_until <= now()) RETURNING worker_until::text",
    )
    .bind(room)
    .bind((http::PEOPLE_TIMEOUT + POLL).as_secs_f64())
    .fetch_optional(&state.pool)
    .await?;
    let Some(lease) = lease else { return Ok(()) };
    let update = async {
        transport::sync(state, room).await?;
        // Do not fetch and decode transcripts in a lobby, on a leave,
        // or on an engine that participates without a bot.
        let owner: Option<Local> = sqlx::query_as(
            "SELECT me, bot_id, rules, revision, local_policy, timeline AS room FROM croffle.people_rooms \
             WHERE id = $1 AND status = 'active' AND bot_id IS NOT NULL AND version >= 100",
        )
        .bind(room)
        .fetch_optional(&state.pool)
        .await?;
        if let Some(owner) = owner {
            workflow::advance(state, &owner).await?;
        }
        Ok(())
    };
    let result = time::timeout(http::PEOPLE_TIMEOUT, update)
        .await
        .unwrap_or(Err(Fault::Unavailable));
    // A failed room backs off independently. Never release a later lease.
    sqlx::query(
        "UPDATE croffle.people_rooms SET worker_until = clock_timestamp() + \
         CASE WHEN $3 THEN interval '60 seconds' ELSE interval '0 seconds' END \
         WHERE id = $1 AND worker_until::text = $2",
    )
    .bind(room)
    .bind(lease)
    .bind(result.is_err())
    .execute(&state.pool)
    .await?;
    result
}
