//! Shared rooms between accounts or independent engines. Only the owner's paired devices
//! see [`Local`] and [`Pending`]. The separate machine route exchanges the
//! public [`Timeline`], never a device key, private brief or draft. Times and
//! quotes of posts are kept beside it and never leave this engine.

mod ai;
pub(crate) mod edits;
pub(crate) mod files;
mod heads;
pub mod invitation_rooms;
pub mod live;
pub mod log;
mod parts;
mod policy;
pub(crate) mod questions;
pub(crate) mod reads;
mod transport;
mod turn;
mod workflow;

use std::collections::{BTreeMap, HashMap};
use std::iter::repeat_n;
use std::time::Duration;

use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgExecutor, Postgres, Transaction};
use tokio::task::{JoinError, JoinSet};
use tokio::time::{self, MissedTickBehavior};

use crate::accounts::social::Object;
use crate::auth::Kind;
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::settings::present;
use crate::{Fault, api, guard};

pub(crate) use crate::events::posts::NO_REPLY;
use crate::events::posts::RoomFile;
use files::Uploads;
use heads::Head;
pub use parts::stream_from_env;
pub(crate) use policy::{LARGE, MAX_MEMBERS, REJOIN, label, valid_id};
use transport::Publication;
pub(crate) use transport::{
    Ask, ChatMode, Place, Spot, ask, chat_bots, closures, deliverable, exchange, expand,
    normalize_roster, outdated_crowd, outdated_guests, private_chats, receive, rejected, review,
    roster, sever, shared_rooms, simplify, withdrawn,
};
pub(crate) use transport::{close_invitations, refresh};

/// Longest a request waits for its question to be worded.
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
    /// Local history preceding admission is visible, not new activity.
    #[serde(
        default,
        deserialize_with = "joined_after",
        skip_serializing_if = "is_zero"
    )]
    joined_after: usize,
    /// The author's seat remains for attribution, never for new deliveries.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    left_after: Option<usize>,
    /// Memberships before the present one, of someone who came back. Only
    /// rooms whose servers all support [`policy::REJOIN`] have any.
    #[serde(
        default,
        deserialize_with = "periods",
        skip_serializing_if = "Vec::is_empty"
    )]
    earlier: Vec<Period>,
    #[serde(deserialize_with = "Option::deserialize")]
    bot: Option<String>,
    allow_bots: bool,
    #[serde(
        default,
        deserialize_with = "room_bots",
        skip_serializing_if = "Vec::is_empty"
    )]
    bots: Vec<RoomBot>,
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

// Zero is encoded only by omission, so an exchange cannot pass an
// explicitly supplied local field through the policy check.
fn joined_after<'de, D: serde::Deserializer<'de>>(de: D) -> Result<usize, D::Error> {
    Ok(std::num::NonZeroUsize::deserialize(de)?.get())
}

// Absent for whoever never came back, as an older server knows it.
fn periods<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Vec<Period>, D::Error> {
    let periods = Vec::deserialize(de)?;
    if !(1..policy::MAX_PERIODS).contains(&periods.len()) {
        return Err(serde::de::Error::custom("invalid membership count"));
    }
    Ok(periods)
}

/// A membership that ended before its owner was invited again. The messages of
/// that time always name the exact bot, also when there was only one.
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Period {
    joined_after: usize,
    left_after: usize,
    bots: Vec<RoomBot>,
}

impl Member {
    fn has_bots(&self) -> bool {
        self.bot.is_some() || !self.bots.is_empty()
    }

    /// Whether they were there from the place `from` in the timeline to `at`,
    /// without a break.
    fn stayed(&self, from: usize, at: usize) -> bool {
        (self.joined_after <= from && self.left_after.is_none_or(|end| at < end))
            || self
                .earlier
                .iter()
                .any(|period| period.joined_after <= from && at < period.left_after)
    }

    /// The name of the bot a post calls `id`, whenever it took part.
    fn bot_name(&self, id: Option<i64>) -> Option<&str> {
        let former = self.earlier.iter().flat_map(|period| &period.bots);
        self.bots
            .iter()
            .chain(former)
            .find(|bot| Some(bot.id) == id)
            .map(|bot| bot.name.as_str())
            .or(self.bot.as_deref())
    }
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct RoomBot {
    id: i64,
    name: String,
    allow_bots: bool,
}

// Absence means the original single-bot protocol. An explicit empty list
// must not disappear before the exchange policy checks the roster.
fn room_bots<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Vec<RoomBot>, D::Error> {
    let bots = Vec::deserialize(de)?;
    if !(2..=policy::MAX_BOTS).contains(&bots.len()) {
        return Err(serde::de::Error::custom("invalid room bot count"));
    }
    Ok(bots)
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
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    target_bot: Option<i64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    author_bot: Option<i64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    batch: Option<String>,
    /// The post a person's own post replies to. Like `sent_at` and the kind
    /// `note` it goes into a room only as [`policy::equip`] allows; without
    /// them the engine keeps both beside the timeline.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    quote: Option<String>,
    /// When the ordering engine accepted it, in Unix milliseconds.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    sent_at: Option<i64>,
    /// Pictures and files of a person's own post, on the first entry of a
    /// batch. Never empty.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    files: Option<Vec<RoomFile>>,
    /// The post that an entry of [`edits`] is about, and what a reaction adds
    /// (`on`) or takes back.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    of: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    emoji: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    on: Option<bool>,
}

/// The text of a `note`, as JSON: the room has a new name.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Renamed {
    from: String,
    to: String,
}

impl Message {
    /// Whether this entry of a room is `sent`, which its author stored before
    /// the ordering engine gave it a time.
    fn numbered(&self, sent: &Self) -> bool {
        let sent_at = self.sent_at;
        *self
            == Self {
                sent_at,
                ..sent.clone()
            }
    }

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
            target_bot: None,
            author_bot: None,
            batch: None,
            quote: None,
            sent_at: None,
            files: None,
            of: None,
            emoji: None,
            on: None,
        })
    }
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Timeline {
    id: String,
    title: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    direct: bool,
    host: String,
    status: String,
    members: Vec<Member>,
    messages: Vec<Message>,
    /// How many messages of the room come before `messages`. Not zero only in
    /// what [`head`] and the directory's `recent` load.
    #[serde(skip)]
    past: usize,
}

impl Timeline {
    /// Messages in the whole room, and so the place of the next one.
    fn count(&self) -> usize {
        self.past + self.messages.len()
    }

    /// Whether everyone in `people` has been there ever since `message`.
    /// Leaving ends what is open, and coming back does not open it again.
    fn stayed(&self, message: &Message, people: &[&str]) -> bool {
        // Most rooms can tell without looking for the message.
        let mut place = None;
        self.members
            .iter()
            .filter(|member| people.contains(&member.id.as_str()))
            .all(|member| {
                member.left_after.is_none()
                    && (member.joined_after == 0
                        || (*place.get_or_insert_with(|| {
                            let place = self.messages.iter().position(|m| m.id == message.id);
                            place.map(|at| self.past + at)
                        }))
                        .is_some_and(|at| member.joined_after <= at))
            })
    }
}

#[derive(Serialize, sqlx::FromRow)]
struct Local {
    #[serde(rename = "local", serialize_with = "is_local")]
    local_policy: Option<i64>,
    me: String,
    bot_id: Option<i64>,
    revision: i64,
    #[sqlx(json)]
    room: Timeline,
    /// Arrival here in Unix milliseconds, one per message; zero is unknown.
    sent_at: Vec<i64>,
    /// From a message to the one it answers, always an earlier one.
    #[sqlx(json)]
    quotes: BTreeMap<String, String>,
    /// For the view only. Posting checks the room itself again.
    replies: bool,
}

impl Local {
    /// Older workspace copies projected per-viewer flags until the next
    /// delivery. Only an invitation roster carries a binding choice.
    fn clear_viewer_flags(&mut self) {
        if self.local_policy.is_some() {
            for member in &mut self.room.members {
                member.allow_bots = false;
                for bot in &mut member.bots {
                    bot.allow_bots = false;
                }
            }
        }
    }

    /// For a multi-bot owner, bot_id is a worker marker, never a default
    /// speaker. Only a local roster may supply another private bot ID.
    fn acting(&self, bot: Option<i64>) -> Result<i64, Fault> {
        let first = self.bot_id.ok_or(Fault::Forbidden)?;
        let me = self
            .room
            .members
            .iter()
            .find(|m| m.id == self.me)
            .ok_or(Fault::Forbidden)?;
        match bot {
            None if me.bot.is_some() && me.bots.is_empty() => Ok(first),
            Some(id)
                if self.local_policy.is_some()
                    && me.bot.is_none()
                    && me.bots.first().is_some_and(|b| b.id == first)
                    && me.bots.iter().any(|b| b.id == id) =>
            {
                Ok(id)
            }
            _ => Err(Fault::Invalid),
        }
    }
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
    #[serde(skip_serializing_if = "Option::is_none")]
    target_bot: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    author_bot: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<RoomFile>,
    draft: String,
}

#[derive(Serialize, sqlx::FromRow)]
struct Notice {
    room: String,
    bot_id: i64,
}

pub(crate) fn id() -> Result<String, Fault> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| Fault::Unavailable)?;
    Ok(hex::encode(bytes))
}

/// What a private chat that begins with the question `text` is called in the
/// list of its asker, as `croffle.asked_title` has it.
pub(crate) fn asked_title(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = line.char_indices().nth(80).map_or(line.len(), |(at, _)| at);
    line[..end].trim_end().to_owned()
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

/// A private decision or delegated post must still have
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

/// The room with its latest messages, for what needs no others.
async fn head(db: impl PgExecutor<'_>, room: &str) -> Result<Local, Fault> {
    #[derive(sqlx::FromRow)]
    struct Recent {
        #[sqlx(flatten)]
        local: Local,
        past_count: i32,
    }
    let Recent {
        mut local,
        past_count,
    } = sqlx::query_as(
        "SELECT me, bot_id, revision, local_policy, timeline AS room, '{}'::bigint[] AS sent_at, \
             '{}'::jsonb AS quotes, replies, past_count FROM croffle.people_rooms WHERE id = $1",
    )
    .bind(room)
    .fetch_optional(db)
    .await?
    .ok_or(Fault::Invalid)?;
    local.room.past = past_count as usize;
    local.clear_viewer_flags();
    Ok(local)
}

async fn local(state: &AppState, room: &str) -> Result<Local, Fault> {
    let mut local: Local = sqlx::query_as("SELECT me, bot_id, revision, local_policy, croffle.room_document(timeline, past) AS room, sent_at, quotes, replies FROM croffle.people_rooms WHERE id = $1")
        .bind(room)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(Fault::Invalid)?;
    local.clear_viewer_flags();
    Ok(local)
}

async fn locked(tx: &mut Transaction<'_, Postgres>, room: &str) -> Result<Local, Fault> {
    let mut local: Local = sqlx::query_as("SELECT me, bot_id, revision, local_policy, croffle.room_document(timeline, past) AS room, sent_at, quotes, replies FROM croffle.people_rooms WHERE id = $1 FOR UPDATE")
        .bind(room)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Fault::Invalid)?;
    local.clear_viewer_flags();
    Ok(local)
}

/// Direct owners receive only enough to identify each confirmed request.
/// The worker marker and title can also identify other bots.
fn review_stub(local: &mut Local, pending: &[Pending]) -> bool {
    if !local.room.direct || local.bot_id.is_none() {
        return true;
    }
    let Some(owner) = local.room.members.iter_mut().find(|m| m.id == local.me) else {
        return false;
    };
    let confirmed = |bot| {
        pending
            .iter()
            .any(|p| p.room == local.room.id && p.target_bot == bot)
    };
    local.room.messages.clear();
    local.sent_at.clear();
    local.quotes.clear();
    local.replies = false;
    local.revision = 0;
    if owner.bot.is_some() {
        return confirmed(None);
    }
    owner.bots.retain(|bot| confirmed(Some(bot.id)));
    let Some(first) = owner.bots.first() else {
        return false;
    };
    local.bot_id = Some(first.id);
    local.room.title.clear();
    local.room.title.push_str("Bot review");
    true
}

#[derive(Serialize)]
struct Overview {
    profile: Profile,
    rooms: Vec<Listed>,
    pending: Vec<Pending>,
}

/// What a page asks for with an optional body.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct View {
    /// Rooms whose posts are in the log come without them, but with a [`Head`].
    #[serde(default)]
    log: bool,
}

/// A room as a page gets it.
#[derive(Serialize)]
struct Listed {
    #[serde(flatten)]
    local: Local,
    #[serde(flatten)]
    head: Option<Head>,
}

pub(crate) async fn get(State(state): State<AppState>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let view = match to_bytes(body, http::MAX_JSON_BYTES).await {
        Ok(body) if body.is_empty() => View::default(),
        Ok(body) => match serde_json::from_slice(&body) {
            Ok(view) => view,
            Err(_) => return http::fault(Fault::Invalid),
        },
        Err(_) => return http::fault(Fault::Invalid),
    };
    match overview(&state, &parts.headers, view.log).await {
        Ok(response) => response,
        Err(fault) => http::fault(fault),
    }
}

/// A weak validator for the owner's view. The room version covers people,
/// messages and status; revision also covers bot-only additions. Times and
/// quotes only change with a message. Opening or deciding a private request
/// may precede its visible effect in the room, and its question can have a new
/// text. Read the validator *first* so
/// a concurrent change cannot be missed by the next poll. Unchanged polls
/// never fetch a transcript or draft. With `log`, what a [`Head`] has counts
/// too, and a transcript is only read to check a pending request.
async fn overview(state: &AppState, headers: &HeaderMap, log: bool) -> Result<Response, Fault> {
    api::device(state, headers).await?;
    let log = log && log::in_log(state.accounts.control()).await?;
    let profile = transport::profile(state).await?;
    transport::refresh(state).await?;
    let mut hash = Sha256::new();
    // Version the representation independently of room and worker revisions.
    hash.update(b"people:v3\0");
    hash.update(&profile.id);
    hash.update(&profile.name);
    hash.update([0]);
    // A bot's private worker replica is not a chat for its owner. Even
    // during review, unrelated posts must not change the owner's validator
    // or displace a visible room from the closed-room history.
    let visible: Vec<(String, i32, i64, bool, Option<String>)> = sqlx::query_as(
        "SELECT r.id, CASE WHEN r.direct_owner THEN (p.question ? 'target_bot')::int ELSE r.version END, \
                CASE WHEN r.direct_owner THEN 0 ELSE r.revision END, \
                r.replies AND NOT r.direct_owner, \
                CASE WHEN p.confirmation IS NOT NULL THEN p.confirmation || ':' || (SELECT count(*) \
                    FROM jsonb_array_elements(croffle.room_document(r.timeline, r.past)->'messages') q \
                    JOIN jsonb_array_elements(croffle.room_document(r.timeline, r.past)->'messages') e \
                        ON e->>'kind' = 'edit' AND e->>'of' = q->>'id' \
                    WHERE q->>'id' = p.question_id OR q->>'batch' = p.question->>'batch') END \
         FROM croffle.people_rooms r LEFT JOIN croffle.people_requests p \
           ON r.status = 'active' AND p.room = r.id AND p.confirmation IS NOT NULL AND p.decision IS NULL \
         WHERE p.confirmation IS NOT NULL OR (NOT r.direct_owner AND (r.status <> 'closed' OR r.id IN ( \
             SELECT id FROM croffle.people_rooms WHERE status = 'closed' AND NOT direct_owner \
             ORDER BY created_at DESC, id DESC LIMIT 32))) \
         ORDER BY r.id, p.confirmation",
    )
    .fetch_all(&state.pool)
    .await?;
    let mut ids = Vec::with_capacity(visible.len());
    let mut requested = Vec::new();
    for (room, version, revision, replies, request) in visible {
        if ids.last() != Some(&room) {
            hash.update([0]);
            hash.update(&room);
            hash.update(version.to_be_bytes());
            hash.update(revision.to_be_bytes());
            hash.update([u8::from(replies)]);
            ids.push(room);
        }
        if let Some(request) = request {
            hash.update(request);
            requested.extend(ids.last().cloned());
        }
    }
    let mut heads = Vec::new();
    if log {
        heads = heads::load(state, &ids).await?;
        hash.update(b"\0log");
        for head in &heads {
            hash.update(head.stamp()?);
        }
    }
    let tag = HeaderValue::from_str(&format!("W/\"{}\"", hex::encode(hash.finalize())))
        .map_err(|_| Fault::Unavailable)?;
    let mut response = if headers.get(header::IF_NONE_MATCH) == Some(&tag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let logged: Vec<&str> = heads.iter().map(|head| head.room.as_str()).collect();
        let without: Vec<&str> = logged
            .into_iter()
            .filter(|room| !requested.iter().any(|other| other == room))
            .collect();
        let mut rooms: Vec<Local> = sqlx::query_as(
            "SELECT me, bot_id, revision, local_policy, sent_at, quotes, replies, \
                 CASE WHEN id = ANY($2) THEN jsonb_set(timeline, '{messages}', '[]') \
                      ELSE croffle.room_document(timeline, past) END AS room \
             FROM croffle.people_rooms WHERE id = ANY($1) ORDER BY CASE WHEN NOT direct_owner THEN created_at END DESC NULLS LAST, id DESC",
        )
        .bind(&ids)
        .bind(&without)
        .fetch_all(&state.pool)
        .await?;
        // Validate the exact consent chain against the full log first. A
        // concurrent decision or closure may already have ended the review.
        let pending = workflow::pending(state, &rooms).await?;
        rooms.retain_mut(|local| {
            local.clear_viewer_flags();
            review_stub(local, &pending)
        });
        let mut heads: HashMap<String, Head> = heads
            .into_iter()
            .map(|head| (head.room.clone(), head))
            .collect();
        let rooms = rooms
            .into_iter()
            .map(|mut local| {
                let mut head = heads.remove(&local.room.id);
                if let Some(head) = &mut head {
                    head.complete(&local);
                    local.room.messages.clear();
                    local.sent_at.clear();
                    local.quotes.clear();
                }
                edits::redact(&mut local.room.messages);
                Listed { local, head }
            })
            .collect();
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

#[derive(Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Address {
    user: String,
    #[serde(default, deserialize_with = "present")]
    bot_id: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendRequest {
    room: String,
    #[serde(deserialize_with = "Option::deserialize")]
    target: Option<String>,
    #[serde(default, deserialize_with = "present")]
    target_bot: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    author_bot: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    targets: Option<Vec<Object<Address>>>,
    /// The post of the same room that this one answers.
    #[serde(default, deserialize_with = "present")]
    quote: Option<String>,
    /// Uploads of this device, as `SendChat` names them.
    #[serde(default)]
    image_ids: Vec<String>,
    #[serde(default)]
    file_ids: Vec<String>,
    /// Empty only beside uploads.
    text: String,
    via_bot: bool,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Profile {
        name: String,
    },
    Start {
        room: String,
    },
    Close {
        room: String,
    },
    Send(SendRequest),
    Confirm {
        room: String,
        offer: String,
    },
    Cancel {
        room: String,
        offer: String,
    },
    Resolve {
        room: String,
        request: String,
        action: String,
        text: String,
    },
    /// Names the room for everyone in it.
    Rename {
        room: String,
        title: String,
    },
    /// The user writes in the room now. Nothing is stored.
    Typing {
        room: String,
    },
    /// One's own posts that have no number in the room yet.
    Unsent {
        room: String,
    },
    Resend {
        room: String,
        id: String,
    },
    Discard {
        room: String,
        id: String,
    },
    /// Asks the other server again for the files the room lacks.
    Fetch {
        room: String,
    },
    /// Gives one's own post another text.
    Edit {
        room: String,
        post: String,
        text: String,
    },
    /// Takes one's own post, or that of one's bot, away for everyone.
    Delete {
        room: String,
        post: String,
    },
    React {
        room: String,
        post: String,
        emoji: String,
        on: bool,
    },
}

impl Change {
    fn validate_ids(&self) -> Result<(), Fault> {
        let (room, references) = match self {
            Self::Profile { .. } => return Ok(()),
            Self::Start { room }
            | Self::Close { room }
            | Self::Rename { room, .. }
            | Self::Typing { room }
            | Self::Fetch { room }
            | Self::Unsent { room } => (room, [None, None]),
            Self::Resend { room, id } | Self::Discard { room, id } => {
                (room, [Some(id.as_str()), None])
            }
            Self::Send(send) => (&send.room, [send.target.as_deref(), send.quote.as_deref()]),
            Self::Confirm { room, offer } | Self::Cancel { room, offer } => {
                (room, [Some(offer.as_str()), None])
            }
            Self::Resolve { room, request, .. } => (room, [Some(request.as_str()), None]),
            Self::Edit { room, post, .. }
            | Self::Delete { room, post }
            | Self::React { room, post, .. } => (room, [Some(post.as_str()), None]),
        };
        if !policy::valid_id(room) || !references.into_iter().flatten().all(policy::valid_id) {
            return Err(Fault::Invalid);
        }
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum Receipt {
    Profile(Profile),
    Unsent {
        posts: Vec<transport::PendingPost>,
    },
    /// Nothing was done: the servers of these people are too old for it.
    Outdated {
        error: &'static str,
        people: Vec<String>,
    },
    Done {},
}

pub(crate) async fn post(State(state): State<AppState>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let change = match api::read_json_within(request, http::MAX_PEOPLE_BYTES).await {
        Ok(change) => change,
        Err(response) => return response,
    };
    match apply(&state, device, change).await {
        Ok(refusal @ Receipt::Outdated { .. }) => api::respond(StatusCode::CONFLICT, &refusal),
        Ok(receipt) => api::respond(StatusCode::OK, &receipt),
        Err(fault) => http::fault(fault),
    }
}

async fn apply(state: &AppState, device: i64, change: Change) -> Result<Receipt, Fault> {
    change.validate_ids()?;
    let _pass = state.drain().interactive()?;
    state.auth.check(device, Kind::Device).await?;
    if let Change::Typing { room } = change {
        typing(state, room).await?;
        return Ok(Receipt::Done {});
    }
    transport::refresh(state).await?;
    match change {
        Change::Profile { name } => {
            let profile = transport::rename(state, device, name).await?;
            return Ok(Receipt::Profile(profile));
        }
        Change::Start { room } => transport::start(state, &room).await?,
        Change::Close { room } => transport::close(state, &room).await?,
        Change::Unsent { room } => {
            let posts = transport::unsent(state, &room).await?;
            return Ok(Receipt::Unsent { posts });
        }
        Change::Rename { room, title } => return rename(state, device, &room, &title).await,
        Change::Resend { room, id } => transport::resend(state, device, &room, &id).await?,
        Change::Discard { room, id } => transport::discard(state, &room, &id).await?,
        Change::Send(request) => return send(state, device, request).await,
        Change::Edit { room, post, text } => {
            let change = edits::Change::Edit(text);
            return edits::change(state, device, &room, &post, change).await;
        }
        Change::Delete { room, post } => {
            return edits::change(state, device, &room, &post, edits::Change::Delete).await;
        }
        Change::React {
            room,
            post,
            emoji,
            on,
        } => {
            let change = edits::Change::React { emoji, on };
            return edits::change(state, device, &room, &post, change).await;
        }
        Change::Fetch { room } => {
            if local(state, &room).await?.local_policy.is_none() {
                return Err(Fault::Forbidden);
            }
            files::retry(state.accounts.control(), &room).await?;
        }
        Change::Confirm { room, offer } => {
            respond_to_offer(state, device, &room, offer, true).await?;
        }
        Change::Cancel { room, offer } => {
            respond_to_offer(state, device, &room, offer, false).await?;
        }
        Change::Resolve {
            room,
            request,
            action,
            text,
        } => {
            workflow::resolve(state, &room, &request, &action, &text, device).await?;
        }
        // Told above, before anything else is looked at.
        Change::Typing { .. } => return Err(Fault::Invalid),
    }
    Ok(Receipt::Done {})
}

/// Only people a room shows as writing: nobody sees that in a private chat
/// with a friend's bot. The directory knows at once who has left, the copy in
/// the workspace a little later.
async fn typing(state: &AppState, room: String) -> Result<(), Fault> {
    let control = state.accounts.control();
    if !log::in_log(control).await? {
        return Err(Fault::Invalid);
    }
    let me = state.accounts.id().await?;
    let private: bool = sqlx::query_scalar(
        "SELECT r.timeline->>'direct' IS NOT NULL FROM croffle.local_members m \
         JOIN croffle.local_rooms r ON r.id = m.room \
         WHERE m.room = $1 AND m.user_id = $2 AND NOT m.departed AND r.status = 'active'",
    )
    .bind(&room)
    .bind(&me)
    .fetch_optional(control)
    .await?
    .ok_or(Fault::Invalid)?;
    if private {
        return Err(Fault::Forbidden);
    }
    state.live.typing(room, me);
    Ok(())
}

/// The new name is an entry of the room, which only servers that know such
/// entries can take. `post` checks the old one under the room lock.
async fn rename(state: &AppState, device: i64, room: &str, title: &str) -> Result<Receipt, Fault> {
    if !log::in_log(state.accounts.control()).await? {
        return Err(Fault::Invalid);
    }
    let title = title.trim();
    policy::label(title, 120)?;
    let owner = head(&state.pool, room).await?;
    if owner.local_policy.is_none() {
        return Err(Fault::Forbidden);
    }
    if owner.room.title == title {
        return Ok(Receipt::Done {});
    }
    if let Some(people) = heads::without(state.accounts.control(), &owner, "room_log").await? {
        return Ok(Receipt::Outdated {
            error: "old_server",
            people,
        });
    }
    let text = serde_json::to_string(&Renamed {
        from: owner.room.title,
        to: title.to_owned(),
    })
    .map_err(|_| Fault::Invalid)?;
    let mut note = Message::question(owner.me, None, text, false)?;
    policy::NOTE.clone_into(&mut note.kind);
    transport::post_by(state, room, note, device).await?;
    Ok(Receipt::Done {})
}

/// A batch is one human post, with one independent question and consent
/// chain per address. Check the entire selection before building the log.
fn batch(owner: Local, targets: Vec<Object<Address>>, text: String) -> Result<Vec<Message>, Fault> {
    if owner.local_policy.is_none() {
        return Err(Fault::Forbidden);
    }
    if !(2..=policy::MAX_BOTS).contains(&targets.len()) {
        return Err(Fault::Invalid);
    }
    for (index, target) in targets.iter().enumerate() {
        let address = &target.0;
        if !policy::valid_id(&address.user) || targets[..index].contains(target) {
            return Err(Fault::Invalid);
        }
        policy::can_address(
            &owner.room,
            &owner.me,
            Some(&address.user),
            false,
            None,
            address.bot_id,
            true,
        )?;
    }
    let shared = repeat_n((owner.me, text, id()?), targets.len());
    targets
        .into_iter()
        .zip(shared)
        .map(|(Object(address), (author, text, batch))| {
            let mut question = Message::question(author, Some(address.user), text, false)?;
            question.target_bot = address.bot_id;
            question.batch = Some(batch);
            Ok(question)
        })
        .collect()
}

/// The uploads of `request`. Only what is read from the log can show them.
async fn uploads(
    state: &AppState,
    device: i64,
    request: &SendRequest,
) -> Result<Option<Uploads>, Fault> {
    let count = request.image_ids.len() + request.file_ids.len();
    if count == 0 {
        return Ok(None);
    }
    if request.via_bot
        || count > croffle_proto::MAX_CHAT_ATTACHMENTS
        || !log::in_log(state.accounts.control()).await?
    {
        return Err(Fault::Invalid);
    }
    let files = files::describe(&state.pool, device, &request.image_ids, &request.file_ids).await?;
    Ok(Some(Uploads { device, files }))
}

async fn send(state: &AppState, device: i64, request: SendRequest) -> Result<Receipt, Fault> {
    let uploads = uploads(state, device, &request).await?;
    if uploads.is_none() || !request.text.is_empty() {
        check_text(&request.text, MAX_TEXT)?;
    }
    let room = &request.room;
    // Only a bot reads what was said before.
    let owner = if request.via_bot {
        local(state, room).await?
    } else {
        head(&state.pool, room).await?
    };
    if uploads.is_some()
        && let Some(people) =
            heads::without(state.accounts.control(), &owner, files::FEATURE).await?
    {
        return Ok(Receipt::Outdated {
            error: "old_server",
            people,
        });
    }
    if owner.room.direct && owner.bot_id.is_some() {
        return Err(Fault::Forbidden);
    }
    // Only a person answers a post by naming it.
    if request.via_bot && request.quote.is_some() {
        return Err(Fault::Invalid);
    }
    let quote = request.quote.as_deref();
    if let Some(targets) = request.targets {
        if request.target.is_some()
            || request.via_bot
            || request.author_bot.is_some()
            || request.target_bot.is_some()
        {
            return Err(Fault::Invalid);
        }
        let mut messages = batch(owner, targets, request.text)?;
        messages[0].files = uploads.as_ref().map(|uploads| uploads.files.clone());
        let publication = Publication::Batch(messages);
        transport::post_quoting(state, room, publication, quote, uploads).await?;
        return Ok(Receipt::Done {});
    }
    let authorize = |local: &Local| {
        policy::can_address(
            &local.room,
            &local.me,
            request.target.as_deref(),
            request.via_bot,
            request.author_bot,
            request.target_bot,
            local.local_policy.is_some(),
        )
    };
    authorize(&owner)?;
    let text = if request.via_bot {
        let target = request.target.as_deref().ok_or(Fault::Invalid)?;
        let public = ai::delegate(
            state,
            &owner,
            target,
            &request.text,
            request.author_bot,
            request.target_bot,
        )
        .await?;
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
            || owner.local_policy != now.local_policy
            || owner.bot_id != now.bot_id
            || owner.me != now.me
            || owner.room.members != now.room.members
        {
            return Err(Fault::Conflict);
        }
        authorize(&now)?;
        public
    } else {
        request.text
    };
    let mut message = Message::question(owner.me, request.target, text, request.via_bot)?;
    message.author_bot = request.author_bot;
    message.target_bot = request.target_bot;
    if request.via_bot {
        transport::post_delegated(state, room, message, owner.revision, device).await?;
    } else {
        message.files = uploads.as_ref().map(|uploads| uploads.files.clone());
        let publication = Publication::Single(message.into());
        transport::post_quoting(state, room, publication, quote, uploads).await?;
    }
    Ok(Receipt::Done {})
}

/// Two buttons under the offer, of a page or an offer from before the engine
/// asked with a card.
async fn respond_to_offer(
    state: &AppState,
    device: i64,
    room: &str,
    offer: String,
    confirm: bool,
) -> Result<(), Fault> {
    if questions::respond(state, device, room, &offer, confirm).await? {
        return Ok(());
    }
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
            target_bot: None,
            author_bot: None,
            batch: None,
            quote: None,
            sent_at: None,
            files: None,
            of: None,
            emoji: None,
            on: None,
        },
    )
    .await
}

const POLL: Duration = Duration::from_secs(2);
/// Longest pass over one room, without the turns that answer in it.
const PASS: Duration = Duration::from_secs(30);
/// Most rooms polled at once, and besides them most questions answered.
const MAX_RUNNING: usize = 4;

/// All guests poll, including one retrying a leave. A host already has the
/// authoritative timeline and only needs a worker for its own bot.
async fn due(state: &AppState) -> Result<Vec<String>, Fault> {
    match state.auth.active().await {
        Ok(()) => transport::refresh(state).await?,
        Err(Fault::Forbidden) => return Ok(Vec::new()),
        Err(fault) => return Err(fault),
    }
    log::catch_up(state).await?;
    questions::catch_up(state).await?;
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
/// finishes; a slow host does not stall polling of the other rooms. Answers
/// have places of their own, since a turn may wait for its owner for long. A
/// question that finds none is found again by a later pass.
pub async fn worker(state: AppState) {
    let mut poll = time::interval(POLL);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut running: JoinSet<Result<Vec<Asked>, Fault>> = JoinSet::new();
    let mut answering: JoinSet<Result<(), Fault>> = JoinSet::new();
    let mut ready = Vec::new();
    loop {
        tokio::select! {
            _ = poll.tick(), if ready.is_empty() => match due(&state).await {
                Ok(rooms) => ready = rooms,
                Err(fault) => tracing::warn!(people.fault = fault.code(), "shared room scan failed"),
            },
            Some(result) = running.join_next(), if !running.is_empty() => {
                for asked in finished(result).unwrap_or_default() {
                    if answering.len() < MAX_RUNNING {
                        let state = state.clone();
                        answering.spawn(async move { answer(&state, asked).await });
                    }
                }
            },
            Some(result) = answering.join_next(), if !answering.is_empty() => {
                finished(result);
            },
        }
        while running.len() < MAX_RUNNING
            && let Some(room) = ready.pop()
        {
            let state = state.clone();
            running.spawn(async move { poll_room(&state, room).await });
        }
    }
}

fn finished<T>(result: Result<Result<T, Fault>, JoinError>) -> Option<T> {
    match result {
        Ok(Ok(done)) => return Some(done),
        Ok(Err(fault)) => {
            tracing::warn!(people.fault = fault.code(), "shared room update failed");
        }
        Err(_) => tracing::error!("shared room worker interrupted"),
    }
    None
}

/// One complete pass, with the answers to what it finds, followed by delivery
/// of queued federation changes. As in [`worker`], a busy room is left for
/// the next pass and failures do not cancel peers. The listener runs delivery
/// independently in production.
pub async fn tick(state: &AppState) -> Result<(), Fault> {
    let mut rooms = stream::iter(due(state).await?)
        .map(|room| poll_room(state, room))
        .buffer_unordered(MAX_RUNNING);
    let mut result = Ok(());
    let mut questions = Vec::new();
    while let Some(update) = rooms.next().await {
        match update {
            Ok(asked) => questions.extend(asked),
            Err(fault) => result = result.and(Err(fault)),
        }
    }
    let mut answers = stream::iter(questions)
        .map(|asked| answer(state, asked))
        .buffer_unordered(MAX_RUNNING);
    while let Some(update) = answers.next().await {
        result = result.and(update);
    }
    result.and(crate::federation::tick(state).await)
}

/// A question in a room that waits for one of this owner's bots.
struct Asked {
    room: String,
    question: Message,
}

/// The claim of the question, not the lease of the room, keeps others from
/// answering it, so the room is polled meanwhile.
async fn answer(state: &AppState, asked: Asked) -> Result<(), Fault> {
    let Ok(_pass) = state.drain().automatic() else {
        return Ok(());
    };
    let result = Box::pin(workflow::answer(state, &asked.room, &asked.question)).await;
    if result.is_err() {
        // As in `poll_room`; a pass under way keeps its lease.
        sqlx::query(
            "UPDATE croffle.people_rooms \
             SET worker_until = clock_timestamp() + interval '60 seconds' \
             WHERE id = $1 AND (worker_until IS NULL OR worker_until <= clock_timestamp())",
        )
        .bind(&asked.room)
        .execute(&state.pool)
        .await?;
    }
    result
}

/// A database lease covers overlapping engines as well as concurrent passes.
/// Never hold a connection or row lock across a host request.
async fn poll_room(state: &AppState, room: String) -> Result<Vec<Asked>, Fault> {
    let Ok(_pass) = state.drain().automatic() else {
        return Ok(Vec::new());
    };
    let lease: Option<String> = sqlx::query_scalar(
        "UPDATE croffle.people_rooms SET worker_until = clock_timestamp() + make_interval(secs => $2) \
         WHERE id = $1 AND (worker_until IS NULL OR worker_until <= now()) RETURNING worker_until::text",
    )
    .bind(&room)
    .bind((PASS + POLL).as_secs_f64())
    .fetch_optional(&state.pool)
    .await?;
    let Some(lease) = lease else {
        return Ok(Vec::new());
    };
    let update = async {
        transport::sync(state, &room).await?;
        // Do not fetch and decode transcripts in a lobby, on a leave,
        // or on an engine that participates without a bot.
        let owner: Option<Local> = sqlx::query_as(
            "SELECT me, bot_id, revision, local_policy, \
                 croffle.room_document(timeline, past) AS room, sent_at, quotes, replies \
             FROM croffle.people_rooms \
             WHERE id = $1 AND status = 'active' AND bot_id IS NOT NULL AND version >= 100",
        )
        .bind(&room)
        .fetch_optional(&state.pool)
        .await?;
        match owner {
            Some(owner) => workflow::advance(state, owner).await,
            None => Ok(Vec::new()),
        }
    };
    let result = time::timeout(PASS, update)
        .await
        .unwrap_or(Err(Fault::Unavailable));
    // A failed room backs off independently. Never release a later lease.
    sqlx::query(
        "UPDATE croffle.people_rooms SET worker_until = clock_timestamp() + \
         CASE WHEN $3 THEN interval '60 seconds' ELSE interval '0 seconds' END \
         WHERE id = $1 AND worker_until::text = $2",
    )
    .bind(&room)
    .bind(lease)
    .bind(result.is_err())
    .execute(&state.pool)
    .await?;
    let asked = |question| Asked {
        room: room.clone(),
        question,
    };
    Ok(result?.into_iter().map(asked).collect())
}
