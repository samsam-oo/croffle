//! Opt-in Apple and Android notifications through a gateway and direct Web Push.
//!
//! [`GATEWAY_URL`] names the gateway's HTTPS origin; unset or empty leaves
//! only Web Push available. The Apple app registers with the
//! gateway by itself and hands the engine a send token and optionally an
//! app-generated key. The engine sends `POST <origin>/v1/notifications/send`
//! with that token as bearer, a `kind` (`reply_finished` or `answer_needed`)
//! and an opaque `id` stable across retries. Only with a key does it include
//! `sealed`: the authenticated alert with its click target, title and body,
//! encrypted for the app, not the gateway. Web Push encrypts those fields
//! and the kind and ID directly for the browser.
//!
//! An alert has `scheduled: true` only for a reply to a scheduled prompt or
//! a check-back, and `question: {"request_id","mode"}` only for a question
//! that its body tells in full: `mode` is `text`, `boolean` or `choice`, and
//! the body starts with the card's title if that is another one, as in
//! `Deploy · Continue?`. Any other question has to be answered in the chat,
//! and its body is only its own title. A pending approval is also
//! `answer_needed`, with `approval: true` and a fixed body: the action is
//! only shown, and only decided, in the app. An approval or question of a
//! channel's hidden session has the `session_id` `0`, as its event has for
//! devices, and a fixed body: it is decided or answered among the app's
//! channel approvals.
//!
//! An alert's title is `Chat · Bot`, and `Chat · Bot · Label` for one that is
//! no ordinary reply. A direct chat without a title of its own goes by the bot
//! alone, and a channel's hidden session is never named. Labels and fixed
//! bodies are in the language of the receiving device (module `language`),
//! read again for each attempt. Web Push also has `"language":"ko"` beside the
//! ID, for the browser's own buttons; it is left out for English.
//!
//! Routes, for active devices only and about the calling device alone (see
//! [`crate::api`] for the shared body and error rules):
//!
//! - `GET /api/notifications` answers `{"gateway":"…"|null,"enabled":bool}`
//!   and, for a while after a test push, `tested` with its result;
//! - `POST /api/notifications` `{"send_token":"…"|null}`, at most
//!   [`MAX_NOTIFICATIONS_BYTES`], answers the same status. A token is `s1.`
//!   and 64 to 6144 characters of unpadded base64url, which mean nothing to
//!   the engine, and replaces the earlier one; without a gateway it is
//!   `unavailable`. With a token, `preview_key` may be given as 64 lowercase
//!   hex characters. `{"send_token":null}` removes both.
//! - `GET` and `POST /api/notifications/security` read and change the workspace's
//!   default-off Vault use notices with `{"enabled":bool}`. No values or fields
//!   are included, and Vault activity is unaffected (module `security`).
//! - `GET /api/notifications/binding` answers `{"binding":"…"}` for the
//!   current pairing, so an old click cannot open a chat after re-pairing.
//! - `POST /api/notifications/preview` `{"cursor":"…"}` or `{"item":"…"}`
//!   answers with the alert for a live Mac or HTTP tab, or `invalid` for an
//!   ineligible or suppressed event.
//! - `GET` and `POST /api/inbox/alerts` read and change this pairing's
//!   categories, chat overrides and short-lived foreground views, and the
//!   workspace's `phone_after`; devices also report input and the language of
//!   the app there (module `policy`).
//! - `GET /api/notifications/web` answers `{"public_key":"…"|null,"enabled":bool}`.
//!   Only over HTTPS does the engine offer its VAPID public key or accept a
//!   subscription. No gateway or additional secret is needed.
//! - `POST /api/notifications/web` `{"subscription":{"endpoint":"…","keys":
//!   {"p256dh":"…","auth":"…"}}}` replaces this browser's subscription.
//!   `"push_only":true` beside it is for a browser that is not a computer.
//!   `{"subscription":null}` removes it. Same limit; answers the GET status.
//!
//! A token and its optional key are sealed like the engine's other secrets,
//! in `<AI home>/notifications/<generation>` ([`Vault`]), bound to its device
//! and to the gateway it was stored for: after [`GATEWAY_URL`] changes, no
//! earlier token is used. A Web Push subscription is sealed the same way,
//! bound to the VAPID public key instead. Neither is logged or answered.
//!
//! # What is sent
//!
//! A finished reply is an `assistant` event, in direct and group chats, that
//! devices can see and that is nonblank or ends a turn in which its bot
//! showed images (`assistant_images`). Parts of a reply, cancelled ones,
//! channel conversations, replies in hidden chats (`chat/hidden.rs`) but to a
//! reminder, replies to another bot or to a notice from another chat, and work one bot delegated to
//! another, whose outcome the delegating bot reports, send nothing.
//!
//! Questions and approvals are sent for any session and turn, channels, hidden
//! chats and delegated work included, since only a device can answer or decide
//! them.
//! A question is an `ask_requested` event, whose text names its row
//! in `croffle.asking`, for as long as that row is `pending` and before any
//! explicit deadline: one that was answered on any device, cancelled, or expired
//! sends nothing more. An approval is an `approval_requested` event.
//! It is sent while it is `pending` and the AI turn it is bound to, if any,
//! runs. The log is read from its end at startup, so nothing is ever sent
//! for anything earlier.
//!
//! A post in a friend or group chat alerts by its cursor too, once those are
//! read from the log (module `rooms`). It tells neither who wrote nor what, and
//! opens the chat; `kind` is `answer_needed`, so that no quick reply is offered.
//! Until then, and for what only a bot's owner can decide, the Inbox does it.
//!
//! Other Inbox activity (social items and actionable failures) uses fixed
//! text and an open-only `inbox` target. No WebSocket receipt covers those
//! occurrences. Foreground views and the pairing's delivery policy apply to
//! every transport, not to the feed. Workspace Vault use notices are off by
//! default (`security`); opted-in reads also use Important activity delivery.
//! Sent values never alert, even when their Inbox notices are enabled.
//!
//! A Mac or legacy device that has the event already gets no gateway
//! notification. Mobile shells set `push_only: true` when registering:
//! receiving a WebSocket event is not a local notification there. A live
//! `/ws` connection pings the device after streaming one, and the answer
//! ([`Notifications::acknowledge`]) shows that the device, not just an open
//! connection of a suspended app, received the log up to there. A ping
//! without an answer has no other effect. A notification waits
//! [`Timing::grace`] for the answer. It is tried again only after
//! [`Timing::retries`], with every condition checked again each time: a device
//! that reconnected, was revoked, or replaced or removed its token gets
//! nothing more. What waits is kept in memory only and lost on a restart.
//! At most 64 wait or are being sent; further ones are dropped.
//! A token the gateway answers `401` or `410` for is removed: it does not
//! take that token, or no longer. The app sees that the engine has none and
//! registers its device again. Web Push uses the same events and retry
//! checks, except that receiving a WebSocket frame never silences a push:
//! even an idle browser tab can answer pings. A `404` or `410` from the
//! push service ends that subscription.
//!
//! # Phones while a computer is in use
//!
//! A `push_only` destination, over either transport, is a phone. After the
//! grace period its alert is dropped if any device had input in that chat or
//! the Inbox later than what it tells of. A read mark is not enough. It is
//! withheld while another device is a computer in use that alerts for the
//! same itself: it had input within the last `phone_after` minutes (1, 3, 5
//! or 10), its last `/ws` connection did not close more than 15 seconds ago,
//! and its categories and chat overrides, whatever view it shows, allow it.
//!
//! What is withheld waits in `croffle.phone_alert_holds`: the newest reply of
//! each chat, and every question, approval and other Inbox item by itself.
//! Each is sent, without another grace period, once no computer covers it,
//! after every condition above was checked again. It survives a restart, but
//! not a new registration of the phone nor 24 hours. Phones do not share
//! those 64 places with other destinations, and what exceeds theirs waits
//! there too. Once taken from there it is in memory only, like any other.
//!
//! A test that the user asks for skips all of this ([`trial`]).

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::db::PgPool;
use axum::Extension;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use futures_util::future::Either;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use tokio::task::JoinSet;
use tokio::time::{self, MissedTickBehavior};
use url::{Host, Url};
use zeroize::{Zeroize as _, Zeroizing};

use crate::Fault;
use crate::api::{device, read_json_within, respond};
use crate::auth;
use crate::http::{self, AppState, MAX_NOTIFICATIONS_BYTES};
use crate::ingress::ClientAddr;
use crate::mcp::oauth::store::{Stored, Vault};
use crate::secrets::{self, NOTIFICATION_DIR as DIR, NOTIFICATION_DOMAIN as DOMAIN, VAPID_DOMAIN};

mod apple;
mod content;
mod extras;
mod hold;
mod language;
pub(crate) mod live;
pub(crate) mod policy;
mod rooms;
pub(crate) mod security;
pub(crate) mod trial;
mod web_push;
pub(crate) use content::reply::said;
pub(crate) use content::text::{body, named, title};
pub(crate) use language::Language;
pub use web_push::SUBJECT as WEB_PUSH_SUBJECT;
use web_push::Subscription;

/// Name of the variable holding the gateway's HTTPS origin.
pub const GATEWAY_URL: &str = "CROFFLE_GATEWAY_URL";

/// Starts every send token and names its format. The gateway's revoke
/// tokens start differently and are never accepted here.
const TOKEN_PREFIX: &str = "s1.";
/// Shortest and longest rest of a send token, in characters.
const TOKEN_REST: RangeInclusive<usize> = 64..=6144;
/// Fixed plaintext size for both transports. The longest title and body
/// take 864 UTF-8 bytes, leaving room for the envelope and Web Push delimiter.
const PADDED_BYTES: usize = 1536;
/// Longest wait the gateway may ask for; asked for more, the notification
/// is dropped, since it would come too late to be of use.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(5 * 60);
/// Most notifications waiting or being sent at once, for phones and for
/// other destinations each; further ones are queued for phones and dropped
/// for the others.
const MAX_PENDING: usize = 64;
/// How many of a phone's places withheld ones may fill, so that new ones
/// find some.
const MAX_RELEASED: usize = MAX_PENDING / 2;
/// Interval of the removal of token files that revoked devices left behind.
const SWEEP: Duration = Duration::from_secs(60 * 60);

/// Every finished reply, question and approval request after cursor `$1`
/// (at `$1` itself, only for registrations after device `$6` and transport
/// `$7`) and up to `$2`, for each token for gateway `$3` or
/// subscription for VAPID key `$4`. A reply belongs to the latest
/// turn its bot started before it in that chat, whose text names the event
/// that caused the turn, unless a user's message right before it did. None
/// tells of work between bots, nor of a report on what such work handed on.
/// A question or approval counts whatever caused its turn; of the replies in a
/// hidden chat, only one to a reminder does. A copy is no news.
const DUE: &str = "\
    SELECT n.device_id, n.web_push, n.generation, n.push_only, e.cursor \
    FROM croffle.notifications n \
    CROSS JOIN croffle.events e \
    JOIN croffle.sessions s ON s.id = e.session_id \
        AND (e.kind IN ('approval_requested', 'ask_requested') OR NOT s.channel_only) \
    WHERE n.scope = CASE WHEN n.web_push THEN $4::text ELSE $3::text END \
        AND e.cursor >= $1 AND (e.cursor, n.device_id, n.web_push) > ($1, $6, $7) \
        AND e.cursor <= $2 AND e.origin = 0 AND e.created_at_ms >= n.enabled_at_ms \
        AND (e.kind IN ('approval_requested', 'ask_requested') OR ( \
        e.kind = 'assistant' AND (e.text ~ '\\S' OR EXISTS ( \
            SELECT 1 FROM croffle.events i \
            WHERE i.session_id = e.session_id AND i.bot_id = e.bot_id \
                AND i.kind = 'assistant_images' AND i.cursor < e.cursor AND i.cursor > ( \
                    SELECT t.cursor FROM croffle.events t \
                    WHERE t.session_id = e.session_id AND t.bot_id = e.bot_id \
                        AND t.kind = 'ai_started' AND t.cursor < e.cursor \
                    ORDER BY t.cursor DESC LIMIT 1 \
                ) \
        )) \
        AND (NOT s.hidden OR (SELECT CASE WHEN t.text ~ '^[0-9]{1,18}$' THEN \
                (SELECT c.kind FROM croffle.events c WHERE c.cursor = t.text::bigint) END \
            FROM croffle.events t \
            WHERE t.session_id = e.session_id AND t.bot_id = e.bot_id \
                AND t.kind = 'ai_started' AND t.cursor < e.cursor \
            ORDER BY t.cursor DESC LIMIT 1) = 'check_back') \
        AND NOT EXISTS ( \
            SELECT 1 FROM ( \
                SELECT t.cursor, CASE WHEN t.text ~ '^[0-9]{1,18}$' THEN t.text::bigint END \
                    AS cause \
                FROM croffle.events t \
                WHERE t.session_id = e.session_id AND t.bot_id = e.bot_id \
                    AND t.kind = 'ai_started' AND t.cursor < e.cursor \
                ORDER BY t.cursor DESC LIMIT 1 \
            ) t JOIN croffle.events c ON c.cursor = t.cause \
            WHERE c.kind IN ('assignment', 'channel', 'bot_message', 'notice') \
                OR (c.kind = 'report' AND croffle.nested_report(t.cursor)) \
        ))) \
    ORDER BY e.cursor, n.device_id, n.web_push LIMIT $5";

/// When notifications are sent. The engine always uses the default; tests
/// shorten it.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// Interval of the check for finished replies and new requests.
    pub poll: Duration,
    /// Time a connected device has to answer the ping after a reply or
    /// request; longer than a connection takes to notice an event of
    /// another engine ([`crate::socket::POLL_INTERVAL`]).
    pub grace: Duration,
    /// Waits before each further attempt after a passing failure.
    pub retries: [Duration; 3],
    /// Time to leave a phone app, which shows no push while it is open,
    /// before a test is sent to it.
    pub leave: Duration,
    /// Least time between two tests of one device.
    pub trial_every: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            poll: Duration::from_secs(2),
            grace: Duration::from_secs(3),
            retries: [5, 30, 120].map(Duration::from_secs),
            leave: Duration::from_secs(8),
            trial_every: Duration::from_secs(30),
        }
    }
}

/// Handle to Web Push and the optional gateway; the default is unconfigured.
#[derive(Clone, Default)]
pub struct Notifications {
    service: Option<Arc<Service>>,
}

struct Service {
    gateway: Option<Gateway>,
    web: web_push::Sender,
    timing: Timing,
    presence: hold::Presence,
    trials: trial::Trials,
}

/// An open WebSocket of a device, until dropped.
pub(crate) struct Connected {
    service: Arc<Service>,
    device: i64,
}

impl Drop for Connected {
    fn drop(&mut self) {
        self.service.presence.close(self.device);
    }
}

struct Gateway {
    client: reqwest::Client,
    origin: String,
    send: Url,
    /// The highest event cursor each device is known to have received.
    received: Mutex<HashMap<i64, i64>>,
}

/// The registration to recheck on each attempt.
#[derive(Clone, sqlx::FromRow)]
struct Due {
    device_id: i64,
    web_push: bool,
    generation: String,
    /// A phone. Never changes within a generation.
    push_only: bool,
}

#[derive(sqlx::FromRow)]
struct Logged {
    #[sqlx(flatten)]
    due: Due,
    cursor: i64,
}

/// The last event and registration looked at, in the order of [`DUE`].
struct Position {
    cursor: i64,
    device: i64,
    web_push: bool,
}

impl Position {
    /// Past every registration for the event at `cursor`.
    fn after(cursor: i64) -> Self {
        Self {
            cursor,
            device: i64::MAX,
            web_push: true,
        }
    }
}

enum Cause {
    Event(i64),
    Inbox(Arc<extras::Occurrence>),
}

impl Due {
    fn acknowledged(&self, received: &Mutex<HashMap<i64, i64>>, cause: &Cause) -> bool {
        let Cause::Event(cursor) = cause else {
            return false;
        };
        !self.web_push
            && received
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&self.device_id)
                .is_some_and(|known| known >= cursor)
    }

    fn expired(&self, status: StatusCode) -> bool {
        status == StatusCode::GONE
            || if self.web_push {
                status == StatusCode::NOT_FOUND
            } else {
                status == StatusCode::UNAUTHORIZED
            }
    }
}

/// Sent only inside Web Push encryption, never to the Apple gateway.
fn web_payload(
    id: &str,
    alert: &content::Alert,
    language: Language,
) -> Result<Zeroizing<Vec<u8>>, Fault> {
    #[derive(Serialize)]
    struct Payload<'a> {
        id: &'a str,
        /// For the worker's own buttons, which are English without it.
        #[serde(skip_serializing_if = "Option::is_none")]
        language: Option<Language>,
        #[serde(flatten)]
        alert: &'a content::Alert,
    }

    let mut payload = Zeroizing::new(Vec::with_capacity(PADDED_BYTES));
    let message = Payload {
        id,
        language: (language != Language::En).then_some(language),
        alert,
    };
    serde_json::to_writer(&mut *payload, &message).map_err(|_| Fault::Unavailable)?;
    Ok(payload)
}

#[derive(Serialize)]
struct Status<'a> {
    gateway: Option<&'a str>,
    enabled: bool,
    /// Always true. An engine without `NotificationTest` closes the
    /// connection of a page that calls it, so the page looks here first.
    test: bool,
    /// What became of this device's last test, for a phone that had to leave
    /// the app before it was told. Absent while it is on its way.
    #[serde(skip_serializing_if = "Option::is_none")]
    tested: Option<trial::Outcome>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration {
    /// Required: a body without it must not remove the token.
    #[serde(deserialize_with = "Option::deserialize")]
    send_token: Option<String>,
    #[serde(default, deserialize_with = "apple::read_key")]
    preview_key: Option<apple::PreviewKey>,
    #[serde(default)]
    push_only: bool,
}

#[derive(Serialize)]
struct WebStatus<'a> {
    public_key: Option<&'a str>,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WebRegistration {
    #[serde(deserialize_with = "Option::deserialize")]
    subscription: Option<Subscription>,
    #[serde(default)]
    push_only: bool,
}

/// Sealed representation: keep existing Apple tokens as bare strings.
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(untagged, deny_unknown_fields)]
enum Credential {
    Apple(String),
    ApplePreview {
        token: String,
        key: apple::PreviewKey,
    },
    Web(Subscription),
}

impl Credential {
    fn valid(&self) -> bool {
        match self {
            Self::Apple(token) | Self::ApplePreview { token, .. } => valid_token(token),
            Self::Web(subscription) => subscription.validate().is_ok(),
        }
    }
}

impl Drop for Credential {
    fn drop(&mut self) {
        if let Self::Apple(token) | Self::ApplePreview { token, .. } = self {
            token.zeroize();
        }
    }
}

impl Notifications {
    /// Web Push and the gateway named by the process environment. Requires
    /// the engine's secret key to have been initialized.
    pub fn configured(client: reqwest::Client) -> Result<Self, Fault> {
        let origin = configured_origin(std::env::var_os(GATEWAY_URL))?;
        let seed = secrets::key(VAPID_DOMAIN).ok_or(Fault::Unavailable)?;
        Self::with_origin(client, origin, Timing::default(), seed)
    }

    /// Never reuse a primary device's acknowledgement or the VAPID key
    /// that its browser bound to a subscription on this origin.
    pub(crate) fn for_member(client: reqwest::Client, pool: &PgPool) -> Result<Self, Fault> {
        if secrets::home().is_none() {
            return Ok(Self::default());
        }
        let id = crate::accounts::member_id(pool).ok_or(Fault::Invalid)?;
        let root = secrets::member_root(&id)?;
        let seed = secrets::derive(&root, VAPID_DOMAIN)?;
        let origin = configured_origin(std::env::var_os(GATEWAY_URL))?;
        Self::with_origin(client, origin, Timing::default(), &seed)
    }

    /// Web Push and the gateway at `origin_url`: an HTTPS origin, or a
    /// loopback `http` origin for mock gateways in tests.
    pub fn new(client: reqwest::Client, origin_url: &str, timing: Timing) -> Result<Self, Fault> {
        let seed = secrets::key(VAPID_DOMAIN).ok_or(Fault::Unavailable)?;
        Self::with_origin(client, Some(origin(origin_url, true)?), timing, seed)
    }

    fn with_origin(
        client: reqwest::Client,
        origin: Option<Url>,
        timing: Timing,
        seed: &[u8; 32],
    ) -> Result<Self, Fault> {
        let gateway = match origin {
            Some(origin) => Some(Gateway {
                client,
                origin: origin.origin().ascii_serialization(),
                send: origin
                    .join("v1/notifications/send")
                    .map_err(|_| Fault::Invalid)?,
                received: Mutex::default(),
            }),
            None => None,
        };
        Ok(Self {
            service: Some(Arc::new(Service {
                gateway,
                web: web_push::Sender::new(seed)?,
                timing,
                presence: hold::Presence::default(),
                trials: trial::Trials::default(),
            })),
        })
    }

    /// Watches for replies and requests from now on, even without a gateway.
    pub async fn start(&self, state: &AppState) -> Result<(), Fault> {
        let mut tasks = JoinSet::new();
        self.workers(state, &mut tasks).await?;
        tasks.detach_all();
        Ok(())
    }

    /// Stop watching and cancel pending deliveries on workspace suspension.
    pub(crate) async fn workers(
        &self,
        state: &AppState,
        tasks: &mut JoinSet<()>,
    ) -> Result<(), Fault> {
        if let Some(service) = self.service.clone() {
            hold::restart(&state.pool).await?;
            let after = Position::after(state.events.latest().await?);
            let mut extras = extras::Watch::default();
            if let Err(fault) = extras.poll(state, &service).await {
                // The first successful poll establishes the baseline. An
                // unavailable social source must not stop log delivery.
                tracing::warn!(
                    fault = fault.code(),
                    "Inbox notification baseline unavailable"
                );
            }
            tasks.spawn(service.run(Arc::new(state.clone()), after, extras));
        }
        Ok(())
    }

    fn gateway(&self) -> Option<&Gateway> {
        self.service.as_ref()?.gateway.as_ref()
    }

    fn public_key(&self, client: &ClientAddr) -> Option<&str> {
        let service = self.service.as_ref()?;
        client.https().then(|| service.web.public_key())
    }

    /// Only gateway notifications need WebSocket probes.
    pub(crate) fn is_configured(&self) -> bool {
        self.gateway().is_some()
    }

    /// Counts a WebSocket of `device` until the result is dropped.
    pub(crate) fn connected(&self, device: i64) -> Option<Connected> {
        let service = Arc::clone(self.service.as_ref()?);
        service.presence.open(device);
        Some(Connected { service, device })
    }

    /// Records that `device` received every visible event up to `cursor`.
    pub(crate) fn acknowledge(&self, device: i64, cursor: i64) {
        if let Some(gateway) = self.gateway() {
            let mut received = gateway
                .received
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let known = received.entry(device).or_default();
            *known = cursor.max(*known);
        }
    }

    async fn status(&self, pool: &PgPool, device: i64) -> Result<Status<'_>, Fault> {
        let gateway = self.gateway().map(|gateway| gateway.origin.as_str());
        Ok(Status {
            gateway,
            enabled: enabled(pool, device, false, gateway).await?,
            test: true,
            tested: self
                .service
                .as_ref()
                .and_then(|service| service.trials.last(device)),
        })
    }

    /// Whether the system shows `device` its pushes while the app is open.
    async fn pushed_while_open(&self, pool: &PgPool, device: i64) -> Result<bool, Fault> {
        let Some(gateway) = self.gateway() else {
            return Ok(false);
        };
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM croffle.notifications \
                 WHERE device_id = $1 AND NOT web_push AND scope = $2 AND NOT push_only)",
        )
        .bind(device)
        .bind(&gateway.origin)
        .fetch_one(pool)
        .await?)
    }
}

async fn enabled(
    pool: &PgPool,
    device: i64,
    web_push: bool,
    scope: Option<&str>,
) -> Result<bool, Fault> {
    let Some(scope) = scope else {
        return Ok(false);
    };
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.notifications \
             WHERE device_id = $1 AND web_push = $2 AND scope = $3)",
    )
    .bind(device)
    .bind(web_push)
    .bind(scope)
    .fetch_one(pool)
    .await?)
}

impl Service {
    async fn run(
        self: Arc<Self>,
        state: Arc<AppState>,
        mut after: Position,
        mut extras: extras::Watch,
    ) {
        let mut poll = time::interval(self.timing.poll);
        poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut sweep = time::interval(SWEEP);
        let mut pending = JoinSet::new();
        let mut phones = JoinSet::new();
        loop {
            tokio::select! {
                _ = sweep.tick() => {
                    tidy(&state.pool, None).await;
                    if let Err(error) = sqlx::query("DELETE FROM croffle.alert_views WHERE expires_at <= now()")
                        .execute(&state.pool).await
                    {
                        tracing::warn!(fault = Fault::from(error).code(), "foreground view cleanup failed");
                    }
                    if let Err(fault) = hold::sweep(&state.pool).await {
                        tracing::warn!(fault = fault.code(), "withheld alert cleanup failed");
                    }
                }
                Some(_) = pending.join_next() => {}
                Some(_) = phones.join_next() => {}
                _ = poll.tick() => {
                    // First, so that a device that is back counts below.
                    if let Err(fault) = self.presence.store(&state.pool).await {
                        tracing::warn!(fault = fault.code(), "connection times were not stored");
                    }
                    let events = match self.due(&state, &after).await {
                        Ok((due, through)) => {
                            after = through;
                            due
                        }
                        Err(fault) => {
                            tracing::warn!(fault = fault.code(), "notification check failed");
                            Vec::new()
                        }
                    };
                    let extra = extras.poll(&state, &self).await.unwrap_or_else(|fault| {
                        tracing::warn!(fault = fault.code(), "Inbox notification check failed");
                        Vec::new()
                    });
                    let logged = events.into_iter().map(|row| (row.due, Cause::Event(row.cursor)));
                    let inbox = extra.into_iter().map(|(due, item)| (due, Cause::Inbox(item)));
                    let mut dropped = false;
                    for (due, cause) in logged.chain(inbox) {
                        let places = if due.push_only { &mut phones } else { &mut pending };
                        if places.len() >= MAX_PENDING {
                            if !due.push_only {
                                dropped = true;
                                continue;
                            }
                            match hold::queue(&state, &due, &cause).await {
                                Ok(()) => continue,
                                // Its own attempts can still reach the queue.
                                Err(fault) => tracing::warn!(
                                    fault = fault.code(),
                                    "a phone notification was not queued"
                                ),
                            }
                        }
                        let (service, state) = (Arc::clone(&self), Arc::clone(&state));
                        places.spawn(async move {
                            service.deliver(&state, &due, &cause, service.timing.grace).await;
                        });
                    }
                    if dropped {
                        tracing::warn!("too many notifications waiting; dropped the rest");
                    }
                    let free = MAX_RELEASED.saturating_sub(phones.len());
                    let released = self.release(&state.pool, free).await.unwrap_or_else(|fault| {
                        tracing::warn!(fault = fault.code(), "withheld alert check failed");
                        Vec::new()
                    });
                    for (due, cause) in released {
                        let (service, state) = (Arc::clone(&self), Arc::clone(&state));
                        phones.spawn(async move {
                            service.deliver(&state, &due, &cause, Duration::ZERO).await;
                        });
                    }
                },
            }
        }
    }

    async fn release(&self, pool: &PgPool, limit: usize) -> Result<Vec<(Due, Cause)>, Fault> {
        let gateway = self.gateway.as_ref().map(|gateway| gateway.origin.as_str());
        hold::release(pool, gateway, self.web.public_key(), limit).await
    }

    /// What to send for the events after `after`, and where to continue: a
    /// longer list goes on with the next check.
    async fn due(
        &self,
        state: &AppState,
        after: &Position,
    ) -> Result<(Vec<Logged>, Position), Fault> {
        const LIMIT: usize = MAX_PENDING + 1;
        // Read first: cursors commit in order, so the later snapshot holds
        // every event up to it.
        let through = state.events.latest().await?;
        if through <= after.cursor && after.device == i64::MAX {
            return Ok((Vec::new(), Position::after(after.cursor)));
        }
        let pool = &state.pool;
        let gateway = self.gateway.as_ref().map(|gateway| gateway.origin.as_str());
        let web = self.web.public_key();
        let mut due: Vec<Logged> = sqlx::query_as(DUE)
            .bind(after.cursor)
            .bind(through)
            .bind(gateway)
            .bind(web)
            .bind(LIMIT as i64)
            .bind(after.device)
            .bind(after.web_push)
            .fetch_all(pool)
            .await?;
        let posts = rooms::due(pool, &state.accounts, after, through, (gateway, web), LIMIT);
        let posts = posts.await?;
        if !posts.is_empty() {
            due.extend(posts);
            due.sort_unstable_by_key(|row| (row.cursor, row.due.device_id, row.due.web_push));
            due.truncate(LIMIT);
        }
        let next = match due.last() {
            Some(last) if due.len() == LIMIT => Position {
                cursor: last.cursor,
                device: last.due.device_id,
                web_push: last.due.web_push,
            },
            _ => Position::after(through),
        };
        Ok((due, next))
    }

    async fn deliver(&self, state: &AppState, due: &Due, cause: &Cause, grace: Duration) {
        let id = delivery_id(due, cause);
        let mut asked = Duration::ZERO;
        for wait in std::iter::once(grace).chain(self.timing.retries) {
            if asked > MAX_RETRY_AFTER {
                break;
            }
            time::sleep(wait.max(asked)).await;
            asked = Duration::ZERO;
            let response = match self.attempt(state, due, cause, &id).await {
                Ok(Some(response)) => response,
                Ok(None) => return,
                // Never log transport errors: they could contain a URL.
                Err(_) => continue,
            };
            let status = response.status();
            if status.is_success() {
                return;
            }
            if due.expired(status) {
                if let Err(fault) = forget(&state.pool, due).await {
                    tracing::warn!(
                        fault = fault.code(),
                        "an expired registration was not removed"
                    );
                }
                return;
            }
            if status != StatusCode::TOO_MANY_REQUESTS && !status.is_server_error() {
                tracing::warn!(
                    notifications.status = status.as_u16(),
                    "the push service refused a notification"
                );
                return;
            }
            asked = retry_after(response.headers());
        }
        tracing::warn!("the push service did not take a notification; dropped it");
    }

    /// What registrations of the transport are bound to, if there is any.
    fn scope(&self, web_push: bool) -> Option<&str> {
        if web_push {
            Some(self.web.public_key())
        } else {
            self.gateway.as_ref().map(|gateway| gateway.origin.as_str())
        }
    }

    /// The pairing and language of a registration that still stands: a
    /// replacement has another generation; disabling or revoking removes the
    /// row. Check it before every send.
    async fn recipient(
        &self,
        pool: &PgPool,
        due: &Due,
    ) -> Result<Option<(String, Language)>, Fault> {
        Ok(sqlx::query_as(
            "SELECT d.notification_binding, d.language \
             FROM croffle.notifications n JOIN croffle.devices d ON d.id = n.device_id \
             WHERE n.device_id = $1 AND n.web_push = $2 AND n.generation = $3 AND n.scope = $4",
        )
        .bind(due.device_id)
        .bind(due.web_push)
        .bind(&due.generation)
        .bind(self.scope(due.web_push))
        .fetch_optional(pool)
        .await?)
    }

    /// Opens the sealed registration, or removes one that cannot be used.
    async fn credential(&self, pool: &PgPool, due: &Due) -> Result<Option<Credential>, Fault> {
        let scope = self.scope(due.web_push).ok_or(Fault::Unavailable)?;
        let credential = open(&vault(pool)?, due.device_id, scope, &due.generation)?
            .filter(|credential| matches!(credential, Credential::Web(_)) == due.web_push);
        if credential.is_none() {
            tracing::warn!("a stored registration cannot be used; removed it");
            forget(pool, due).await?;
        }
        Ok(credential)
    }

    /// Sends one alert. A registration without a preview key gets only its
    /// kind, and `alert` is not made.
    async fn push(
        &self,
        credential: &Credential,
        id: &str,
        kind: &'static str,
        language: Language,
        alert: impl Future<Output = Result<content::Alert, Fault>>,
    ) -> Result<reqwest::Response, Fault> {
        let (token, message) = match credential {
            Credential::Apple(token) => (token, apple::Message::generic(id, kind)),
            Credential::ApplePreview { token, key } => {
                (token, apple::Message::sealed(id, &alert.await?, key)?)
            }
            Credential::Web(subscription) => {
                let payload = web_payload(id, &alert.await?, language)?;
                return self.web.send(subscription, &payload).await;
            }
        };
        let gateway = self.gateway.as_ref().ok_or(Fault::Unavailable)?;
        gateway
            .client
            .post(gateway.send.clone())
            .bearer_auth(token)
            .json(&message)
            .send()
            .await
            .map_err(|_| Fault::Unavailable)
    }

    /// `None` once this delivery must not be attempted again.
    async fn attempt(
        &self,
        state: &AppState,
        due: &Due,
        cause: &Cause,
        id: &str,
    ) -> Result<Option<reqwest::Response>, Fault> {
        let pool = &state.pool;
        let Some((binding, language)) = self.recipient(pool, due).await? else {
            return Ok(None);
        };
        if !due.push_only
            && let Some(gateway) = &self.gateway
            && due.acknowledged(&gateway.received, cause)
        {
            return Ok(None);
        }
        let Some(credential) = self.credential(pool, due).await? else {
            return Ok(None);
        };
        // Recheck eligibility even for keyless Apple registrations, which
        // need the kind but cannot receive any chat content.
        let with_text = !matches!(credential, Credential::Apple(_));
        let (kind, alert) = match cause {
            Cause::Event(cursor) => {
                let Some(source) =
                    content::subject(state, *cursor, with_text, due.device_id).await?
                else {
                    return Ok(None);
                };
                if due.push_only && hold::withheld(pool, due, cause, &source.topic()).await? {
                    return Ok(None);
                }
                (
                    source.kind(),
                    Either::Left(source.alert(pool, binding, language)),
                )
            }
            Cause::Inbox(item) => {
                if !item.eligible(state, due.device_id).await?
                    || due.push_only && hold::withheld(pool, due, cause, &item.topic).await?
                {
                    return Ok(None);
                }
                (
                    extras::KIND,
                    Either::Right(async move { Ok(extras::alert(binding, language)) }),
                )
            }
        };
        self.push(&credential, id, kind, language, alert)
            .await
            .map(Some)
    }
}

/// The gateway's name for this notification: the same for every attempt,
/// also of another engine on the same database, and without meaning to
/// anyone who does not know the generation, which never leaves the engine.
fn delivery_id(due: &Due, cause: &Cause) -> String {
    let mut digest = Sha256::new();
    digest.update(&due.generation);
    match cause {
        Cause::Event(cursor) => {
            digest.update(b" ");
            digest.update(cursor.to_string());
        }
        Cause::Inbox(item) => {
            digest.update(b" inbox ");
            digest.update(&item.id);
        }
    }
    hex::encode(digest.finalize())
}

/// The wait in seconds a response asks for, zero without one.
fn retry_after(headers: &HeaderMap) -> Duration {
    headers
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
        .map_or(Duration::ZERO, Duration::from_secs)
}

/// Replace only this device's registration for this transport. A sync of
/// the same credential keeps its generation and any retries in flight.
async fn store(
    pool: &PgPool,
    device: i64,
    scope: &str,
    credential: &Credential,
    push_only: bool,
) -> Result<(), Fault> {
    let vault = vault(pool)?;
    let web_push = matches!(credential, Credential::Web(_));
    let old: Option<(String, String, bool)> = sqlx::query_as(
        "SELECT scope, generation, push_only FROM croffle.notifications \
         WHERE device_id = $1 AND web_push = $2",
    )
    .bind(device)
    .bind(web_push)
    .fetch_optional(pool)
    .await?;
    if let Some((stored_for, generation, mobile)) = &old
        && stored_for == scope
        && *mobile == push_only
        && open(&vault, device, scope, generation)?.as_ref() == Some(credential)
    {
        return Ok(());
    }
    let generation = hex::encode(auth::secret()?);
    vault.write(&device.to_string(), scope, &generation, credential)?;
    let written = sqlx::query(
        "WITH old AS (DELETE FROM croffle.phone_alert_holds WHERE device_id = $1 AND web_push = $2) \
         INSERT INTO croffle.notifications (device_id, web_push, scope, generation, push_only) \
         SELECT id, $2, $3, $4, $5 FROM croffle.devices WHERE id = $1 \
         ON CONFLICT (workspace_id, device_id, web_push) DO UPDATE \
         SET scope = EXCLUDED.scope, generation = EXCLUDED.generation, push_only = EXCLUDED.push_only",
    )
    .bind(device)
    .bind(web_push)
    .bind(scope)
    .bind(&generation)
    .bind(push_only)
    .execute(pool)
    .await;
    // Whichever of the two is no longer named goes, also after a failure.
    tidy(pool, Some(&generation)).await;
    if let Some((_, old, _)) = &old {
        tidy(pool, Some(old)).await;
    }
    if written?.rows_affected() == 0 {
        return Err(Fault::Unauthorized);
    }
    Ok(())
}

/// Removes this transport's registration, even after its scope changed.
async fn remove(pool: &PgPool, device: i64, web_push: bool) -> Result<(), Fault> {
    let generation: Option<String> = sqlx::query_scalar(
        "DELETE FROM croffle.notifications WHERE device_id = $1 AND web_push = $2 RETURNING generation",
    )
    .bind(device)
    .bind(web_push)
    .fetch_optional(pool)
    .await?;
    if let Some(generation) = generation {
        tidy(pool, Some(&generation)).await;
    }
    Ok(())
}

/// Removes the token of `due`, unless the device has another one by now.
async fn forget(pool: &PgPool, due: &Due) -> Result<(), Fault> {
    sqlx::query("DELETE FROM croffle.notifications WHERE device_id = $1 AND generation = $2")
        .bind(due.device_id)
        .bind(&due.generation)
        .execute(pool)
        .await?;
    tidy(pool, Some(&due.generation)).await;
    Ok(())
}

/// Missing files, broken seals and obsolete credential formats all require
/// a new registration.
fn open(
    vault: &Vault,
    device: i64,
    scope: &str,
    generation: &str,
) -> Result<Option<Credential>, Fault> {
    let Stored::Found(credential) =
        vault.read::<Credential>(&device.to_string(), scope, generation)?
    else {
        return Ok(None);
    };
    Ok(credential.valid().then_some(credential))
}

/// Deletes the token file of `generation`, and files a revocation or crash
/// left behind once they are old enough, unless a row names them. Best
/// effort: nothing is deleted when the rows cannot be read.
async fn tidy(pool: &PgPool, generation: Option<&str>) {
    let Ok(vault) = vault(pool) else {
        return;
    };
    let named: Result<Vec<String>, sqlx::Error> =
        sqlx::query_scalar("SELECT generation FROM croffle.notifications")
            .fetch_all(pool)
            .await;
    if let Ok(named) = named {
        let named: HashSet<String> = named.into_iter().collect();
        if let Some(generation) = generation
            && !named.contains(generation)
        {
            vault.delete(generation);
        }
        vault.sweep(&named);
    }
}

fn vault(pool: &PgPool) -> Result<Vault, Fault> {
    Vault::for_pool(pool, DIR, DOMAIN)
}

fn configured_origin(raw: Option<OsString>) -> Result<Option<Url>, Fault> {
    let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
        return Ok(None);
    };
    origin(raw.to_str().ok_or(Fault::Invalid)?, false).map(Some)
}

/// An origin URL: HTTPS (or loopback `http` when `loopback_http`), with a
/// host and nothing but an empty path.
fn origin(raw: &str, loopback_http: bool) -> Result<Url, Fault> {
    let url = Url::parse(raw).map_err(|_| Fault::Invalid)?;
    let loopback = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(_)) => false,
        None => return Err(Fault::Invalid),
    };
    let scheme_ok =
        url.scheme() == "https" || (loopback_http && loopback && url.scheme() == "http");
    if !scheme_ok
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Fault::Invalid);
    }
    Ok(url)
}

/// Whether `token` has the format of the gateway's send tokens.
fn valid_token(token: &str) -> bool {
    token.strip_prefix(TOKEN_PREFIX).is_some_and(|rest| {
        TOKEN_REST.contains(&rest.len())
            && rest
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    })
}

/// `GET /api/notifications`.
pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let status = async {
        let device = device(&state, &headers).await?;
        state.notifications.status(&state.pool, device).await
    };
    match status.await {
        Ok(status) => respond(StatusCode::OK, &status),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/notifications`.
pub(crate) async fn set(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let registration: Registration = match read_json_within(request, MAX_NOTIFICATIONS_BYTES).await
    {
        Ok(body) => body,
        Err(response) => return response,
    };
    let status = async {
        match (registration.send_token, registration.preview_key) {
            (None, None) if !registration.push_only => remove(&state.pool, device, false).await?,
            (None, _) => return Err(Fault::Invalid),
            (Some(token), key) => {
                let credential = match key {
                    Some(key) => Credential::ApplePreview { token, key },
                    None => Credential::Apple(token),
                };
                if !credential.valid() {
                    return Err(Fault::Invalid);
                }
                let gateway = state.notifications.gateway().ok_or(Fault::Unavailable)?;
                store(
                    &state.pool,
                    device,
                    &gateway.origin,
                    &credential,
                    registration.push_only,
                )
                .await?;
            }
        }
        state.notifications.status(&state.pool, device).await
    };
    match status.await {
        Ok(status) => respond(StatusCode::OK, &status),
        Err(fault) => http::fault(fault),
    }
}

/// `GET /api/notifications/web`.
pub(crate) async fn get_web(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    headers: HeaderMap,
) -> Response {
    let device = match device(&state, &headers).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    web_status(&state, device, &client).await
}

/// `POST /api/notifications/web`.
pub(crate) async fn set_web(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    request: Request,
) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let WebRegistration {
        subscription,
        push_only,
    } = match read_json_within(request, MAX_NOTIFICATIONS_BYTES).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let saved = match subscription {
        None if push_only => Err(Fault::Invalid),
        None => remove(&state.pool, device, true).await,
        Some(_) if !client.https() => Err(Fault::Forbidden),
        Some(subscription) => {
            let Some(service) = &state.notifications.service else {
                return http::fault(Fault::Unavailable);
            };
            if let Err(fault) = service.web.validate(&subscription) {
                return http::fault(fault);
            }
            store(
                &state.pool,
                device,
                service.web.public_key(),
                &Credential::Web(subscription),
                push_only,
            )
            .await
        }
    };
    if let Err(fault) = saved {
        return http::fault(fault);
    }
    web_status(&state, device, &client).await
}

async fn web_status(state: &AppState, device: i64, client: &ClientAddr) -> Response {
    let public_key = state.notifications.public_key(client);
    match enabled(&state.pool, device, true, public_key).await {
        Ok(enabled) => respond(
            StatusCode::OK,
            &WebStatus {
                public_key,
                enabled,
            },
        ),
        Err(fault) => http::fault(fault),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateways_are_https_origins_without_extras() {
        let gateway = |raw: &str| {
            configured_origin(Some(raw.into()))
                .map(|configured| configured.map(|url| url.origin().ascii_serialization()))
        };
        assert_eq!(gateway(""), Ok(None));
        for (raw, expected) in [
            ("https://push.example.com", "https://push.example.com"),
            ("https://push.example.com:443/", "https://push.example.com"),
            (
                "https://push.example.com:8443/",
                "https://push.example.com:8443",
            ),
        ] {
            assert_eq!(gateway(raw), Ok(Some(expected.to_owned())), "{raw}");
        }
        for raw in [
            "push.example.com",
            "http://push.example.com",
            "http://127.0.0.1:9",
            "https://user@push.example.com",
            "https://user:pw@push.example.com",
            "https://push.example.com/api",
            "https://push.example.com/?a=b",
            "https://push.example.com/#x",
            "file:///tmp/x",
        ] {
            assert_eq!(gateway(raw), Err(Fault::Invalid), "{raw}");
        }
        assert!(origin("http://127.0.0.1:9", true).is_ok());
        assert!(origin("http://[::1]:9", true).is_ok());
        assert_eq!(origin("http://push.example.com", true), Err(Fault::Invalid));
    }

    #[test]
    fn send_tokens_have_one_bounded_format() {
        let rest = |length: usize| "aZ9-_".chars().cycle().take(length).collect::<String>();
        for length in [64, 65, 6143, 6144] {
            assert!(valid_token(&format!("s1.{}", rest(length))), "{length}");
        }
        for length in [0, 1, 63, 6145] {
            assert!(!valid_token(&format!("s1.{}", rest(length))), "{length}");
        }
        let rest = rest(64);
        for token in [
            String::new(),
            // The earlier format, and as long as the shortest current one.
            "a".repeat(64),
            "a".repeat(67),
            rest.clone(),
            format!("r1.{rest}"),
            format!("s2.{rest}"),
            format!("S1.{rest}"),
            format!("s1{rest}"),
            format!("s1.s1.{rest}"),
            format!(" s1.{rest}"),
            format!("s1.{rest}\n"),
            format!("s1.{rest}="),
            format!("s1.{rest}+"),
            format!("s1.{rest}/"),
            format!("s1.{rest}é"),
        ] {
            assert!(!valid_token(&token), "{token:?}");
        }
    }

    #[test]
    fn a_stored_token_of_the_earlier_format_is_never_used() {
        const GATEWAY: &str = "https://push.example.com";
        let home = tempfile::tempdir().expect("temporary directory");
        let key = [0x5a; 32];
        let vault = Vault::new(&key, home.path().join("ai"), DIR, DOMAIN).expect("vault");
        let generation = "1".repeat(64);
        for (token, used) in [
            (format!("s1.{}", "a".repeat(6144)), true),
            ("a".repeat(64), false),
        ] {
            vault
                .write("1", GATEWAY, &generation, &token)
                .expect("seal a token");
            let opened = open(&vault, 1, GATEWAY, &generation).expect("read the token");
            assert_eq!(
                opened.as_ref().and_then(|credential| match credential {
                    Credential::Apple(token) => Some(token.as_str()),
                    Credential::ApplePreview { .. } | Credential::Web(_) => None,
                }),
                used.then_some(token.as_str())
            );
            // Neither one keeps an engine from starting.
            assert_eq!(vault.migrate("1", GATEWAY, &generation, &key), Ok(()));
        }
    }

    #[test]
    fn a_live_tab_does_not_silence_web_push_or_change_its_expiry_rules() {
        let received = Mutex::new(HashMap::from([(1, 17)]));
        let mut due = Due {
            device_id: 1,
            web_push: true,
            generation: "1".repeat(64),
            push_only: false,
        };
        let cause = Cause::Event(17);
        assert!(!due.acknowledged(&received, &cause));
        assert!(due.expired(StatusCode::NOT_FOUND));
        assert!(due.expired(StatusCode::GONE));
        assert!(!due.expired(StatusCode::UNAUTHORIZED));
        assert!(!due.expired(StatusCode::SERVICE_UNAVAILABLE));
        due.web_push = false;
        assert!(due.acknowledged(&received, &cause));
        assert!(!due.expired(StatusCode::NOT_FOUND));
        assert!(due.expired(StatusCode::UNAUTHORIZED));
    }

    #[test]
    fn delivery_ids_differ_by_reply_and_token() {
        let id = |generation: &str, cursor| {
            delivery_id(
                &Due {
                    device_id: 1,
                    web_push: false,
                    generation: generation.repeat(64),
                    push_only: false,
                },
                &Cause::Event(cursor),
            )
        };
        let first = id("a", 1);
        assert!(
            first.len() == 64
                && first
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')),
            "{first}"
        );
        assert_eq!(id("a", 1), id("a", 1));
        assert_ne!(id("a", 1), id("a", 2));
        assert_ne!(id("a", 1), id("b", 1));
    }
}
