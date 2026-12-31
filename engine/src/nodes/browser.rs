//! The bots' own browsers: which actions exist, who may act, and the calls
//! of the `browser` tool.
//!
//! A browser is the engine's own one, the default, or that of a paired node
//! ([`Target`]). The default browser is the `croffle-browser` service behind
//! a private Unix socket ([`service`]): it is no device and no node, so it
//! has no pairing, grant, or link. Nothing here ever picks a target or
//! replaces one that is unavailable with another.
//!
//! A browser session belongs to one bot on one target; the engine alone
//! picks the bot in `{"bot_id":n,"action":{…}}`. The agent
//! ([`Hub::browser`]) and the live viewer ([`crate::browser`]) use the same
//! session, each with its own set of [`Action`]s. After an action that worked
//! the agent's tool may read the page by itself with [`Action::Observe`],
//! which goes the same way as an action and is held to the same checks.
//!
//! Only one side acts at a time. The agent's calls share an unprotected session; a
//! viewer's [`Control`] excludes them. Taking control refuses new agent
//! calls at once, waits until those already sent have settled, and fails
//! while another viewer has it. A sent call holds its side until the browser
//! answered or the connection to it ended, for at most [`SETTLE_TIMEOUT`],
//! even when nobody waits for it any more, so an abandoned action never
//! overlaps the other side's. Watching takes no side.
//!
//! A session also knows when it was last used: by a call of either side, for
//! as long as it runs, and by a viewer that opened a view, or took or gave
//! back control. Looks are no use, and neither is a bot that waits for a
//! viewer to give back control. After [`INACTIVE_AFTER`] without use its views
//! end. That gives control back, and the browser, no longer asked for
//! pictures, closes by itself.
//!
//! A viewer looks with [`Action::Watch`], which waits up to a second for a
//! picture newer than the one it has ([`Sight`]). Such calls are nearly always
//! under way, so they have [`MAX_WATCHES`] places of their own per target and
//! take none from the bots' [`MAX_TASKS`](super::MAX_TASKS). A browser from
//! before `watch` refuses it; it is asked for an [`Action::Frame`] instead,
//! which is an ordinary call and has [`MAX_FRAMES`] places among those.
//!
//! A look can be at another tab than the active one, and stays one: only the
//! picture is of that tab. [`Action::Thumbnail`] takes a single picture of any
//! tab from the same places. A browser from before either names no tab, so
//! that nobody can ask, and refuses it otherwise.
//!
//! After a viewer had control the page may be another one. The agent must
//! look at it ([`Action::observes`]) before it may act on it again.
//!
//! The dispatch gate lives in the engine process that holds the socket or
//! node link. The default profile's protection survives that process. Granting
//! control or submitting a secure form takes the exclusive side and durably
//! marks the profile *before* it can acquire cookies. An earlier Auto decision
//! cannot follow it into the protected session.

mod service;

use std::future::ready;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::db::PgPool;
use axum::body::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use tokio::sync::{
    OwnedRwLockReadGuard, OwnedRwLockWriteGuard, OwnedSemaphorePermit, RwLock, Semaphore, oneshot,
};
use tokio::time::{self, Instant};
use url::Url;

use super::{Hub, Shared, TASK_TIMEOUT, ToolOutput, captured};
use crate::Fault;
use crate::auth::{Auth, Kind};
use crate::node_wire::{BROWSER, MAX_TEXT};
use crate::vault;

pub(crate) use service::Secrets;
pub(super) use service::Service;

/// Socket of the `croffle-browser` service in the engine's container; the
/// running engine builds its hub with it ([`Hub::with_browser_socket`]).
pub const SOCKET: &str = "/cache/croffle-browser/control.sock";

/// Time a sent call may hold its side of a session.
pub const SETTLE_TIMEOUT: Duration = Duration::from_secs(40);
/// Time a viewer waits for the agent's sent calls before it gets control.
pub const TAKE_TIMEOUT: Duration = Duration::from_secs(45);
/// [`Action::Watch`] calls under way per target. More viewers than that take
/// turns.
pub const MAX_WATCHES: usize = 16;
/// [`Action::Frame`] calls under way per target, for a browser from before
/// `watch`. Viewers take turns, so watching always leaves task slots for the
/// bots.
pub const MAX_FRAMES: usize = 2;
/// Time without use after which the live views of a browser end. The app names
/// it to the user.
pub const INACTIVE_AFTER: Duration = Duration::from_secs(10 * 60);
/// Time a viewer waits for its turn to look before that is `Limited`.
const LOOK_TIMEOUT: Duration = Duration::from_secs(5);
/// The `type`s of [`Action::looks`].
pub(super) const LOOKS: [&str; 2] = ["watch", "thumbnail"];
/// What a browser answers to an action it does not know. It looks at the
/// fields first, so `watch` gets the second one because of its `seen`. The
/// last one comes from a browser that knows `watch` but no `tab` in it.
const UNKNOWN_ACTION: [&str; 3] = [
    "unknown action type",
    "unknown field in action",
    "seen must be the text of at most 64 bytes from the last answer, or empty",
];

/// Where a bot's browser runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    /// The engine's own browser service, which is not a node.
    Default,
    /// The paired node with this ID, only when asked for by it.
    Node(i64),
}

/// Longest URL, in bytes; the tool takes no longer one.
const MAX_URL: usize = 4096;
/// Longest key name, in bytes.
const MAX_KEY: usize = 64;
/// Longest tab ID, in bytes.
const MAX_TAB: usize = 64;
/// Most digits of an element reference.
const MAX_REF_DIGITS: usize = 9;
/// Longest text one [`Action::Keys`] types or one [`Wait`] looks for, and
/// longest option one [`Action::Select`] names, in characters.
const MAX_WORDS: usize = 500;
/// Largest viewport coordinate, in pixels.
const MAX_PIXEL: u32 = 16_383;
/// Page zooms a viewer can choose, in percent; the node has the same list.
const ZOOMS: [u16; 11] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200];
/// Longest [`Wait`], in milliseconds.
const MAX_WAIT_MS: u32 = 15_000;

/// One browser action, as the `browser` tool takes it. Not `Debug`:
/// it may hold what a person typed.
#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Action {
    Open {
        url: String,
    },
    /// Only the engine chooses this form of `open`, never a viewer.
    #[serde(skip_deserializing)]
    Resume {
        url: String,
    },
    Snapshot {
        /// Byte offset into the whole text, left out at its start: an older
        /// browser does not know the field.
        #[serde(default, skip_serializing_if = "is_start")]
        offset: u64,
    },
    Click {
        #[serde(rename = "ref")]
        target: String,
    },
    Hover {
        #[serde(rename = "ref")]
        target: String,
    },
    Check {
        #[serde(rename = "ref")]
        target: String,
    },
    Uncheck {
        #[serde(rename = "ref")]
        target: String,
    },
    /// Chooses the option with this value or label.
    Select {
        #[serde(rename = "ref")]
        target: String,
        value: String,
    },
    Fill {
        #[serde(rename = "ref")]
        target: String,
        text: String,
    },
    /// Text typed at the focus as key events, for the agent.
    Keys {
        text: String,
    },
    Wait(Wait),
    /// What the page shows after an action. `fresh` when the turn that asks
    /// has seen the page as it was before, so that changes are enough; the
    /// hub drops it when somebody else came first. Only the engine chooses
    /// it, never the model or a viewer.
    Observe {
        fresh: bool,
    },
    Press {
        key: String,
    },
    Scroll {
        /// Vertical pixels, negative for up.
        delta: i32,
    },
    Read {
        #[serde(default, skip_serializing_if = "is_start")]
        offset: u64,
    },
    Screenshot {},
    Tabs {},
    Tab {
        index: u32,
    },
    NewTab {
        url: String,
    },
    CloseTab {
        /// The [`Tab::id`] of another tab than the active one, which stays
        /// active; for viewers.
        #[serde(
            default,
            deserialize_with = "given",
            skip_serializing_if = "Option::is_none"
        )]
        tab: Option<String>,
    },
    Back {},
    Forward {},
    Reload {},
    /// The viewport image with the URL and tabs once there is a newer one
    /// than `seen`, or without an image after a second. Only the engine asks
    /// for it, on behalf of a viewer.
    #[serde(skip_deserializing)]
    Watch {
        seen: String,
        /// The [`Tab::id`] of the tab to look at, left out for the active one:
        /// an older browser does not know the field.
        #[serde(skip_serializing_if = "Option::is_none")]
        tab: Option<Arc<str>>,
    },
    /// One image of a tab, for viewers as well.
    #[serde(skip_deserializing)]
    Thumbnail {
        tab: String,
    },
    /// The same at once and always with an image, from a browser that does
    /// not know [`Action::Watch`].
    #[serde(skip_deserializing)]
    Frame {},
    /// A click at a viewport pixel.
    Pointer {
        x: u32,
        y: u32,
        /// Left out for the left one; any other is only for viewers. An
        /// older browser does not know the field.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        button: Option<Button>,
    },
    /// Text inserted at the focus, for viewers.
    Type {
        text: String,
    },
    /// The page's resolution as one of [`ZOOMS`], for viewers. The bot's next
    /// look sets it back to 100.
    Zoom {
        percent: u16,
    },
}

/// A mouse button other than the left one.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Button {
    Right,
}

/// What a `wait` waits for, exactly one of `text`, `ref`, `ms`, and `load`.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wait {
    /// Text the page shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    /// An element that is visible, or with `gone` no longer is.
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gone: Option<bool>,
    /// Only time.
    #[serde(skip_serializing_if = "Option::is_none")]
    ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    load: Option<Load>,
    /// How long at most, not for `ms`.
    #[serde(skip_serializing_if = "Option::is_none")]
    timeout_ms: Option<u32>,
}

/// How far a page must have loaded.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Load {
    Load,
    Networkidle,
}

impl Wait {
    pub(crate) fn is_valid(&self) -> bool {
        let reasons = [
            self.text.is_some(),
            self.target.is_some(),
            self.ms.is_some(),
            self.load.is_some(),
        ];
        let within = |ms: Option<u32>| ms.is_none_or(|ms| (1..=MAX_WAIT_MS).contains(&ms));
        reasons.into_iter().filter(|given| *given).count() == 1
            && (self.gone.is_none() || self.target.is_some())
            && (self.timeout_ms.is_none() || self.ms.is_none())
            && within(self.ms)
            && within(self.timeout_ms)
            && self.text.as_deref().is_none_or(is_typed)
            && self.target.as_deref().is_none_or(is_ref)
    }
}

/// An optional field that is there, which then must not be `null`.
fn given<'de, D: serde::Deserializer<'de>>(field: D) -> Result<Option<String>, D::Error> {
    String::deserialize(field).map(Some)
}

/// Whether `id` can be the [`Tab::id`] of a tab.
pub(crate) fn is_tab(id: &str) -> bool {
    (1..=MAX_TAB).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Whether an `offset` is that of the first page.
pub(crate) fn is_start(offset: &u64) -> bool {
    *offset == 0
}

/// Whether `text` has 1 to [`MAX_WORDS`] characters and no control one.
pub(crate) fn is_typed(text: &str) -> bool {
    !text.is_empty() && is_line(text)
}

/// Whether `text` has at most [`MAX_WORDS`] characters and no control one.
pub(crate) fn is_line(text: &str) -> bool {
    text.chars().count() <= MAX_WORDS && !text.chars().any(char::is_control)
}

/// Whether a viewport may have the pixel `x`, `y`.
pub(crate) fn is_pixel(x: u32, y: u32) -> bool {
    x <= MAX_PIXEL && y <= MAX_PIXEL
}

impl Action {
    /// An action the agent may take; `Invalid` for anything else.
    fn agent(action: Value) -> Result<Self, Fault> {
        let action = Self::parse(action)?;
        match action {
            Self::Type { .. }
            | Self::Zoom { .. }
            | Self::CloseTab { tab: Some(_) }
            | Self::Pointer {
                button: Some(_), ..
            } => Err(Fault::Invalid),
            Self::Pointer { x, y, .. } if !is_pixel(x, y) => Err(Fault::Invalid),
            Self::Open { url } => Ok(Self::Resume { url }),
            _ => Ok(action),
        }
    }

    /// An action a viewer may take; `Invalid` for anything else.
    pub(crate) fn viewer(action: Value) -> Result<Self, Fault> {
        let action = Self::parse(action)?;
        match action {
            Self::Snapshot { .. }
            | Self::Click { .. }
            | Self::Hover { .. }
            | Self::Check { .. }
            | Self::Uncheck { .. }
            | Self::Select { .. }
            | Self::Fill { .. }
            | Self::Keys { .. }
            | Self::Wait(_)
            | Self::Observe { .. }
            | Self::Read { .. }
            | Self::Screenshot {}
            | Self::Tabs {} => Err(Fault::Invalid),
            _ => Ok(action),
        }
    }

    fn parse(action: Value) -> Result<Self, Fault> {
        // Serde would also take an array, `["reload"]`, for a tagged enum.
        if !action.is_object() {
            return Err(Fault::Invalid);
        }
        let action: Self = serde_json::from_value(action).map_err(|_| Fault::Invalid)?;
        let valid = match &action {
            Self::Open { url } | Self::NewTab { url } => is_url(url),
            Self::Click { target }
            | Self::Hover { target }
            | Self::Check { target }
            | Self::Uncheck { target }
            | Self::Fill { target, .. } => is_ref(target),
            Self::Select { target, value } => is_ref(target) && is_line(value),
            Self::Keys { text } => is_typed(text),
            Self::Wait(wait) => wait.is_valid(),
            Self::Press { key } => {
                (1..=MAX_KEY).contains(&key.len()) && !key.chars().any(char::is_control)
            }
            Self::Type { text } => !text.is_empty(),
            Self::Zoom { percent } => ZOOMS.contains(percent),
            Self::CloseTab { tab: Some(tab) } => is_tab(tab),
            _ => true,
        };
        if valid {
            Ok(action)
        } else {
            Err(Fault::Invalid)
        }
    }

    /// Whether a viewer only looks, which takes no place from the bots' calls.
    fn looks(&self) -> bool {
        matches!(self, Self::Watch { .. } | Self::Thumbnail { .. })
    }

    /// Whether a successful result of the agent's action carries an image.
    fn imaged(&self) -> bool {
        matches!(self, Self::Screenshot {})
    }

    /// Whether after this action of a viewer the page is another one or has
    /// another size, so that a picture from before says nothing about it.
    pub(crate) fn replaces(&self) -> bool {
        matches!(
            self,
            Self::Open { .. }
                | Self::NewTab { .. }
                | Self::Tab { .. }
                | Self::CloseTab { .. }
                | Self::Back {}
                | Self::Forward {}
                | Self::Reload {}
                | Self::Zoom { .. }
        )
    }

    /// Navigation must not replace a page the user just handed back unseen.
    /// [`Action::Observe`] follows an action, so it is no first look at that
    /// page either: what it answers would pass for the action's effect.
    fn observes(&self) -> bool {
        matches!(
            self,
            Self::Snapshot { .. } | Self::Screenshot {} | Self::Read { .. } | Self::Tabs {}
        )
    }

    /// Whether what a turn knew of the page before may no longer hold.
    fn revises(&self) -> bool {
        !self.observes() || matches!(self, Self::Snapshot { .. })
    }
}

/// Whether `url` is an `http` or `https` URL without credentials.
fn is_url(url: &str) -> bool {
    url.len() <= MAX_URL
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
        && Url::parse(url).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none()
        })
}

/// Whether `target` is an element reference of a snapshot, such as `@e1`.
pub(crate) fn is_ref(target: &str) -> bool {
    target.strip_prefix("@e").is_some_and(|digits| {
        (1..=MAX_REF_DIGITS).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
    })
}

/// The exact profile and authorization state checked before asking. Node
/// browsers are independent of Vault.
#[derive(Clone, Copy)]
pub struct Access {
    target: Target,
    bot: i64,
    pub(crate) epoch: i64,
    pub(crate) protected: bool,
    revision: u64,
}

/// In both approval modes the tool must hold the live turn's device and
/// Vault locks through dispatch.
pub struct Private {
    pub(crate) tx: Transaction<'static, Postgres>,
}

async fn profile(pool: &PgPool, bot: i64) -> Result<(i64, bool), Fault> {
    let (epoch, locked, protected): (i64, bool, bool) = sqlx::query_as(
        "SELECT epoch, locked, EXISTS (SELECT 1 FROM croffle.vault_protected_browsers WHERE bot = $1) \
         FROM croffle.vault_control WHERE singleton",
    )
    .bind(bot)
    .fetch_one(pool)
    .await?;
    if protected && locked {
        return Err(Fault::Forbidden);
    }
    Ok((epoch, protected))
}

impl Access {
    /// Ref numbers belong to a particular snapshot of one turn.
    pub(crate) fn version(self) -> Option<(i64, u64)> {
        self.protected.then_some((self.epoch, self.revision))
    }

    /// Every action and snapshot of any turn, submission, and takeover adds
    /// one to it, protected or not.
    pub(crate) fn revision(self) -> u64 {
        self.revision
    }

    /// Whether since `first` exactly `sent` dispatches, those of the caller,
    /// came to this profile, and nobody else's.
    pub(crate) fn follows(self, first: Self, sent: u64) -> bool {
        (self.protected, self.epoch, self.revision)
            == (
                first.protected,
                first.epoch,
                first.revision.wrapping_add(sent),
            )
    }

    /// Whether the profile is still as protected as `first` found it.
    pub(crate) fn alike(self, first: Self) -> bool {
        self.protected == first.protected && (!self.protected || self.epoch == first.epoch)
    }

    /// A bot never inherits an earlier decision across a protection change,
    /// even if a replacement hub is serving the same persistent profile.
    async fn agent_granted(&self, hub: &Hub, pool: &PgPool) -> Result<(), Fault> {
        match self.target {
            Target::Node(node) => hub.allowed_for(pool, node, BROWSER, self.bot).await,
            Target::Default => {
                let (epoch, protected) = profile(pool, self.bot).await?;
                if protected != self.protected || (protected && epoch != self.epoch) {
                    return Err(Fault::Conflict);
                }
                Ok(())
            }
        }
    }

    /// A viewer may keep watching as the profile becomes protected. It
    /// cannot outlive a lock, even if unlocked before the next frame.
    pub(crate) async fn viewer_granted(&self, hub: &Hub, pool: &PgPool) -> Result<(), Fault> {
        match self.target {
            Target::Node(node) => hub.allowed_for(pool, node, BROWSER, self.bot).await,
            Target::Default => {
                let (epoch, protected) = profile(pool, self.bot).await?;
                if protected && epoch != self.epoch {
                    return Err(Fault::Forbidden);
                }
                Ok(())
            }
        }
    }

    /// Never hold the Vault row while waiting for control or for a picture.
    pub(crate) async fn viewer_claim(
        &self,
        pool: &PgPool,
    ) -> Result<Option<Transaction<'static, Postgres>>, Fault> {
        if self.target == Target::Default && (self.protected || profile(pool, self.bot).await?.1) {
            let mut tx = pool.begin().await?;
            require_viewer(&mut tx, self.epoch).await?;
            Ok(Some(tx))
        } else {
            Ok(None)
        }
    }
}

/// The viewer protocol reserves `conflict` for control contention. A
/// retired epoch is a denial, not a reason to keep the connection open.
async fn require_viewer(tx: &mut Transaction<'_, Postgres>, epoch: i64) -> Result<(), Fault> {
    match vault::require_unlocked(tx, epoch).await {
        Err(Fault::Conflict) => Err(Fault::Forbidden),
        result => result,
    }
}

/// Held from before the protection commit until the submission settles.
pub(crate) struct Submission {
    bot: i64,
    _acting: OwnedRwLockWriteGuard<()>,
    _busy: Busy,
}

async fn protect(pool: &PgPool, bot: i64, epoch: i64) -> Result<(), Fault> {
    let mut tx = pool.begin().await?;
    require_viewer(&mut tx, epoch).await?;
    sqlx::query(
        "INSERT INTO croffle.vault_protected_browsers (bot) VALUES ($1) ON CONFLICT DO NOTHING",
    )
    .bind(bot)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Who acts in one bot's browser on one target.
#[derive(Default)]
pub(super) struct Session {
    /// A viewer has control or waits for it.
    held: AtomicBool,
    /// Read by the agent's calls, written by the viewer in control.
    acting: Arc<RwLock<()>>,
    /// A viewer had control since the agent last saw the page.
    changed: AtomicBool,
    /// Counts what [`Action::revises`], a submitted form, and the user taking
    /// control. In a protected profile it invalidates outstanding decisions;
    /// in any it tells whether the page a turn last saw is also the last one
    /// this browser showed the agent.
    revision: AtomicU64,
    usage: Mutex<Usage>,
}

/// When a browser was used.
struct Usage {
    /// Each [`Busy`] there is.
    running: usize,
    /// When the last one ended.
    last: Instant,
}

impl Default for Usage {
    fn default() -> Self {
        Self {
            running: 0,
            last: Instant::now(),
        }
    }
}

/// The browser of its session is in use until this is dropped.
#[must_use]
pub(crate) struct Busy(Arc<Session>);

impl Busy {
    fn new(session: &Arc<Session>) -> Self {
        session.usage().running += 1;
        Self(Arc::clone(session))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        let mut usage = self.0.usage();
        usage.running -= 1;
        usage.last = Instant::now();
    }
}

impl Session {
    fn usage(&self) -> MutexGuard<'_, Usage> {
        self.usage.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// When its views end, unless it is used before. While something runs,
    /// that is the earliest time it could be.
    fn inactive_at(&self) -> Instant {
        let usage = self.usage();
        let last = if usage.running > 0 {
            Instant::now()
        } else {
            usage.last
        };
        last + INACTIVE_AFTER
    }

    fn exclusive(&self, observes: bool) -> Result<OwnedRwLockWriteGuard<()>, Fault> {
        if self.held.load(Ordering::Acquire) {
            return Err(Fault::Conflict);
        }
        let acting = Arc::clone(&self.acting)
            .try_write_owned()
            .map_err(|_| Fault::Conflict)?;
        if !observes && self.changed.load(Ordering::Acquire) {
            return Err(Fault::Conflict);
        }
        Ok(acting)
    }

    /// The agent's side for one call; `Conflict` while a viewer has control
    /// or waits for it, and for an action on a page not observed since.
    fn act(&self, observes: bool) -> Result<OwnedRwLockReadGuard<()>, Fault> {
        if self.held.load(Ordering::Acquire) {
            return Err(Fault::Conflict);
        }
        let acting = Arc::clone(&self.acting)
            .try_read_owned()
            .map_err(|_| Fault::Conflict)?;
        if !observes && self.changed.load(Ordering::Acquire) {
            return Err(Fault::Conflict);
        }
        Ok(acting)
    }
}

/// A viewer's exclusive control of one bot's browser on one target; dropping
/// it, and every call sent with it, lets the agent act again.
pub(crate) struct Control {
    target: Target,
    bot: i64,
    // Declared before `_held`, so that it is free once the session shows as
    // not held.
    _acting: OwnedRwLockWriteGuard<()>,
    _held: Held,
}

impl Control {
    /// Called only once the viewer has acquired the exclusive side.
    pub(crate) async fn protect(&self, pool: &PgPool, epoch: i64) -> Result<(), Fault> {
        if self.target == Target::Default {
            protect(pool, self.bot, epoch).await?;
        }
        Ok(())
    }
}

/// Marks its session as held.
struct Held(Arc<Session>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.held.store(false, Ordering::Release);
        // A view that ends because nobody used the browser gives control back
        // as well. That must not keep the other views of it.
        if Instant::now() < self.0.inactive_at() {
            drop(Busy::new(&self.0));
        }
    }
}

/// The turns of the viewers that look at the browsers of one target, given in
/// the order they were asked for.
pub(super) struct Looks {
    watches: Arc<Semaphore>,
    frames: Arc<Semaphore>,
}

impl Default for Looks {
    fn default() -> Self {
        Self {
            watches: Arc::new(Semaphore::new(MAX_WATCHES)),
            frames: Arc::new(Semaphore::new(MAX_FRAMES)),
        }
    }
}

/// A viewer's turn to look once at a browser of `target`, kept until the call
/// has settled.
pub(crate) struct Turn {
    target: Target,
    _place: OwnedSemaphorePermit,
}

/// The picture a viewer has, so that it gets only a newer one.
pub(crate) enum Sight {
    /// The browser's token of it, empty for none.
    Watch(String),
    /// The picture itself, empty for none: the browser is from before `watch`.
    Frame(Bytes),
}

impl Default for Sight {
    fn default() -> Self {
        Self::Watch(String::new())
    }
}

impl Sight {
    /// The next look brings a picture, even one like the last.
    pub(crate) fn forget(&mut self) {
        match self {
            Self::Watch(seen) => seen.clear(),
            Self::Frame(image) => *image = Bytes::new(),
        }
    }

    /// Whether the viewer has no picture that still counts.
    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Self::Watch(seen) => seen.is_empty(),
            Self::Frame(image) => image.is_empty(),
        }
    }
}

/// The browser's raw answer to one call.
struct Answer {
    /// The JSON-RPC ID of the call.
    id: u64,
    /// The node and the link that answered; none for the default browser.
    link: Option<(i64, u64)>,
    text: String,
    data: Vec<u8>,
}

/// What one look of a viewer brought.
pub(crate) struct View {
    pub(crate) page: Page,
    /// The viewport as PNG or JPEG; none when the viewer has the latest.
    pub(crate) image: Option<Bytes>,
    /// What the viewer has once it was sent this.
    pub(crate) sight: Sight,
}

/// The URL of the tab in the picture, and every tab. What an older browser
/// leaves out is left out for the viewer too.
#[derive(Deserialize, PartialEq, Serialize)]
pub(crate) struct Page {
    url: String,
    tabs: Vec<Tab>,
    /// The [`Tab::id`] of the tab in the picture, unless that is the active
    /// one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shown: Option<String>,
    /// Whether that tab can go back, and forward, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    back: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    forward: Option<bool>,
    /// The width in pixels of a picture at 100 % zoom, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    width: Option<u32>,
}

impl Page {
    /// Whether the tab `id` is still open.
    pub(crate) fn lists(&self, id: &str) -> bool {
        self.tabs.iter().any(|tab| tab.id.as_deref() == Some(id))
    }
}

/// The text of an answer to [`Action::Watch`].
#[derive(Deserialize)]
struct Watched {
    seen: String,
    #[serde(flatten)]
    page: Page,
}

#[derive(Deserialize, PartialEq, Serialize)]
pub(crate) struct Tab {
    index: u32,
    title: String,
    active: bool,
    /// Names the tab for as long as this browser runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    url: Option<String>,
}

impl Hub {
    /// A new hub whose default browser is the service at the Unix socket
    /// `path`; [`Hub::default`] has no default browser.
    #[must_use]
    pub fn with_browser_socket(path: PathBuf) -> Self {
        Self {
            shared: Arc::new(Shared {
                service: Service::at(path),
                ..Shared::default()
            }),
        }
    }

    /// Whether the default browser's service takes connections. This starts
    /// no browser.
    pub async fn default_browser(&self) -> bool {
        self.shared.service.available().await
    }

    /// Checks `bot`'s browser before asking. No other target is looked at.
    /// A locked protected profile is `Forbidden`.
    ///
    /// Faults: `Unavailable` when the default browser or the node is
    /// offline, and for a node also `Invalid` for an unknown, revoked, or
    /// non-node ID and `Forbidden` when the grant or the link lacks
    /// [`BROWSER`] or the node is not open to `bot`.
    pub async fn check_browser(
        &self,
        pool: &PgPool,
        target: Target,
        bot: i64,
    ) -> Result<Access, Fault> {
        if bot <= 0 {
            return Err(Fault::Invalid);
        }
        let (epoch, protected) = match target {
            Target::Default => {
                let state = profile(pool, bot).await?;
                if !self.default_browser().await {
                    return Err(Fault::Unavailable);
                }
                state
            }
            Target::Node(node) => {
                self.allowed_for(pool, node, BROWSER, bot).await?;
                match self.table().links.get(&node) {
                    None => return Err(Fault::Unavailable),
                    Some(link) if link.scopes & BROWSER == 0 => return Err(Fault::Forbidden),
                    Some(_) => (0, false),
                }
            }
        };
        let revision = self.session(target, bot).revision.load(Ordering::Acquire);
        Ok(Access {
            target,
            bot,
            epoch,
            protected,
            revision,
        })
    }

    /// Whether a viewer has control of the browser of `bot` on `target`, or
    /// waits for the agent's last call to end; [`Hub::browser`] is
    /// `Conflict` meanwhile.
    pub fn browser_held(&self, target: Target, bot: i64) -> bool {
        self.table()
            .browsers
            .get(&(target, bot))
            .is_some_and(|session| session.held.load(Ordering::Acquire))
    }

    /// Counts the browser of `bot` on `target` as used, until this is
    /// dropped.
    pub(crate) fn use_browser(&self, target: Target, bot: i64) -> Busy {
        Busy::new(&self.session(target, bot))
    }

    /// Answers once the browser of `bot` on `target` has not been used for
    /// [`INACTIVE_AFTER`].
    pub(crate) async fn browser_inactive(&self, target: Target, bot: i64) {
        let session = self.session(target, bot);
        loop {
            let end = session.inactive_at();
            if end <= Instant::now() {
                return;
            }
            time::sleep_until(end).await;
        }
    }

    /// Runs the agent's `action` in the browser named by `access` for the
    /// active `device`. The text, prefixed with `error: ` when the tool
    /// failed, is for the agent only; the image of a screenshot may also be
    /// shown live as [`ToolOutput::observation`] says. Both are released only
    /// once the device and, for a node, the grant and the link that answered
    /// are confirmed again.
    ///
    /// `used` runs once the node's link or the default browser's socket
    /// carried the whole call, while its answer is awaited. It has ended
    /// when this answers and cannot change the answer. It never runs for a
    /// call that was not sent.
    ///
    /// Faults: `Invalid` for a malformed or viewer-only action or a bot ID
    /// that is not positive, `Unauthorized` for an inactive device,
    /// `Forbidden` when a node's grant or link lacks [`BROWSER`] or the node
    /// is not open to `bot`, `Conflict`, with nothing sent, while a viewer
    /// has control or when the page must be observed first, `Limited` at
    /// [`MAX_TASKS`](super::MAX_TASKS), and `Unavailable` when `target` is
    /// offline, disconnects, answers malformed, or not within
    /// [`TASK_TIMEOUT`].
    pub async fn browser(
        &self,
        pool: &PgPool,
        device: i64,
        access: Access,
        action: Value,
        private: Option<Private>,
        used: impl Future<Output = ()>,
    ) -> Result<ToolOutput, Fault> {
        let mut action = Action::agent(action)?;
        let Access { target, bot, .. } = access;
        let auth = Auth::new(pool.clone());
        let session = self.session(target, bot);
        let (acting, claim) = if access.protected {
            let private = private.ok_or(Fault::Forbidden)?;
            let acting = session.exclusive(action.observes())?;
            if access.revision != session.revision.load(Ordering::Acquire) {
                return Err(Fault::Conflict);
            }
            (OwnedRwLockWriteGuard::downgrade(acting), Some(private.tx))
        } else {
            auth.check(device, Kind::Device).await?;
            let acting = session.act(action.observes())?;
            // Take the side *before* rereading persisted protection. A
            // grant/submit either committed first or cannot start yet.
            access.agent_granted(self, pool).await?;
            (acting, None)
        };
        if action.revises() {
            let before = session.revision.fetch_add(1, Ordering::AcqRel);
            // Another turn's call since `access` was taken may have left the
            // browser with a page to compare with that this turn never saw.
            if let Action::Observe { fresh } = &mut action {
                *fresh &= before == access.revision;
            }
        }
        // Still held here, so no viewer takes control before `changed` is
        // cleared.
        let hold = (acting, Busy::new(&session));
        let (answer, _hold) = self.browse(target, bot, &action, hold, claim, used).await?;
        let link = answer.link;
        let output = captured(answer.id, &answer.text, answer.data, action.imaged())?;
        auth.check(device, Kind::Device).await?;
        access.agent_granted(self, pool).await?;
        self.still_linked(link)?;
        if action.observes() && !output.failed {
            session.changed.store(false, Ordering::Release);
        }
        // A browser pages its own answers. Each fits one response, and cut
        // here it would lose the line that names the next page.
        Ok(output.output(MAX_TEXT))
    }

    fn reserve_submission(&self, bot: i64) -> Result<Submission, Fault> {
        let session = self.session(Target::Default, bot);
        let acting = session.exclusive(false)?;
        session.revision.fetch_add(1, Ordering::Release);
        Ok(Submission {
            bot,
            _acting: acting,
            _busy: Busy::new(&session),
        })
    }

    pub(crate) async fn protect_browser(
        &self,
        pool: &PgPool,
        bot: i64,
        epoch: i64,
    ) -> Result<Submission, Fault> {
        let permit = self.reserve_submission(bot)?;
        protect(pool, bot, epoch).await?;
        Ok(permit)
    }

    /// Only the secure request handler, after rechecking the turn and
    /// device, can submit. Not an `Action`: neither side can deserialize
    /// it, and no node link, tool result, screen event or picture is used.
    /// Dispatch while the caller holds the authorization locks; only the
    /// returned future waits for the browser. It borrows no inputs or locks,
    /// and answers whether the service submitted the values it was also
    /// asked to submit.
    pub(crate) fn dispatch_secrets(
        &self,
        permit: Submission,
        device: i64,
        secrets: Secrets<'_>,
        written: oneshot::Sender<()>,
    ) -> Result<impl Future<Output = Result<bool, Fault>> + use<>, Fault> {
        let Secrets {
            origin,
            binding,
            inputs,
            submit,
        } = secrets;
        let bot = permit.bot;
        if device <= 0
            || bot <= 0
            || binding.len() != 32
            || !binding.bytes().all(|byte| byte.is_ascii_hexdigit())
            || !(1..=16).contains(&inputs.len())
            || !Url::parse(origin).is_ok_and(|url| {
                url.scheme() == "https" && url.origin().ascii_serialization() == origin
            })
        {
            return Err(Fault::Invalid);
        }
        let request = service::submission(bot, secrets)?;
        let hub = self.clone();
        // Keep the side until the socket settles, even on cancellation.
        let settled = tokio::spawn(async move {
            let _permit = permit;
            let (text, data) = hub.shared.service.exchange(request, written, ()).await?;
            let answer = captured(service::ID, &text, data, false)?;
            match (answer.failed, submit, answer.text.as_str()) {
                (false, false, "") | (false, true, "filled") => Ok(false),
                (false, true, "submitted") => Ok(true),
                _ => Err(Fault::Unavailable),
            }
        });
        Ok(async move {
            match time::timeout(TASK_TIMEOUT, settled).await {
                Ok(Ok(result)) => result,
                _ => Err(Fault::Unavailable),
            }
        })
    }

    /// Takes control of the browser of `bot` on `target` for a viewer, once
    /// the agent's sent calls have settled. `Conflict` while another viewer
    /// has it, or when they do not settle within [`TAKE_TIMEOUT`].
    pub(crate) async fn take_browser(&self, target: Target, bot: i64) -> Result<Control, Fault> {
        let session = self.session(target, bot);
        if session.held.swap(true, Ordering::AcqRel) {
            return Err(Fault::Conflict);
        }
        let held = Held(Arc::clone(&session));
        let _busy = Busy::new(&session);
        let acting = Arc::clone(&session.acting).write_owned();
        let acting = time::timeout(TAKE_TIMEOUT, acting)
            .await
            .map_err(|_| Fault::Conflict)?;
        session.changed.store(true, Ordering::Release);
        session.revision.fetch_add(1, Ordering::Release);
        Ok(Control {
            target,
            bot,
            _acting: acting,
            _held: held,
        })
    }

    /// Runs a viewer's `action` in the browser under `control`. Faults as
    /// for [`Hub::browser`], and `Unavailable` when the tool failed.
    pub(crate) async fn control_browser(
        &self,
        control: &Arc<Control>,
        action: &Action,
        claim: Option<Transaction<'static, Postgres>>,
    ) -> Result<(), Fault> {
        let Control { target, bot, .. } = **control;
        let hold = (Arc::clone(control), self.use_browser(target, bot));
        let (answer, _hold) = self
            .browse(target, bot, action, hold, claim, ready(()))
            .await?;
        if captured(answer.id, &answer.text, answer.data, false)?.failed {
            Err(Fault::Unavailable)
        } else {
            Ok(())
        }
    }

    /// The turn for one look of a viewer that has `sight`; `Limited` when it
    /// does not come within [`LOOK_TIMEOUT`]. Ask before taking a claim, which
    /// must not be held while waiting.
    pub(crate) async fn look_turn(&self, target: Target, sight: &Sight) -> Result<Turn, Fault> {
        let places = {
            let mut table = self.table();
            let looks = table.looks.entry(target).or_default();
            Arc::clone(match sight {
                Sight::Watch(_) => &looks.watches,
                Sight::Frame(_) => &looks.frames,
            })
        };
        match time::timeout(LOOK_TIMEOUT, places.acquire_owned()).await {
            Ok(Ok(place)) => Ok(Turn {
                target,
                _place: place,
            }),
            _ => Err(Fault::Limited),
        }
    }

    /// What there is to see of the browser of `bot`, in `tab` or else in the
    /// active one, that a viewer with `sight` does not have, waiting up to a
    /// second for it. `None` when the browser does not know [`Action::Watch`]
    /// or its `tab`; without `tab` a [`Sight::Frame`] is right for it. Faults
    /// as for [`Hub::control_browser`]. Dropping this gives up the picture,
    /// while the sent call keeps `turn` until it has settled.
    pub(crate) async fn watch_browser(
        &self,
        turn: Turn,
        bot: i64,
        sight: &Sight,
        tab: Option<Arc<str>>,
        claim: Option<Transaction<'static, Postgres>>,
    ) -> Result<Option<View>, Fault> {
        let action = match sight {
            Sight::Watch(seen) => Action::Watch {
                seen: seen.clone(),
                tab,
            },
            Sight::Frame(_) => Action::Frame {},
        };
        let target = turn.target;
        let (answer, _turn) = self
            .browse(target, bot, &action, turn, claim, ready(()))
            .await?;
        self.still_linked(answer.link)?;
        // Only `watch` may have nothing new.
        let imaged = matches!(sight, Sight::Frame(_)) || !answer.data.is_empty();
        let output = captured(answer.id, &answer.text, answer.data, imaged)?;
        if output.failed {
            let unknown = UNKNOWN_ACTION.contains(&output.text.as_str());
            return if unknown && matches!(sight, Sight::Watch(_)) {
                Ok(None)
            } else {
                Err(Fault::Unavailable)
            };
        }
        let image = output.image.map(|(_, image)| Bytes::from(image));
        let malformed = |_| Fault::Unavailable;
        Ok(Some(match sight {
            Sight::Watch(_) => {
                let Watched { seen, page } =
                    serde_json::from_str(&output.text).map_err(malformed)?;
                View {
                    page,
                    image,
                    sight: Sight::Watch(seen),
                }
            }
            Sight::Frame(last) => {
                let image = image.ok_or(Fault::Unavailable)?;
                View {
                    page: serde_json::from_str(&output.text).map_err(malformed)?,
                    image: (image != *last).then(|| image.clone()),
                    sight: Sight::Frame(image),
                }
            }
        }))
    }

    /// A picture of the tab `tab` of the browser of `bot`, as PNG or JPEG.
    /// Faults as for [`Hub::control_browser`], also when the tab is gone or
    /// the browser from before [`Action::Thumbnail`].
    pub(crate) async fn thumbnail_browser(
        &self,
        turn: Turn,
        bot: i64,
        tab: String,
        claim: Option<Transaction<'static, Postgres>>,
    ) -> Result<Bytes, Fault> {
        let target = turn.target;
        let action = Action::Thumbnail { tab };
        let (answer, _turn) = self
            .browse(target, bot, &action, turn, claim, ready(()))
            .await?;
        self.still_linked(answer.link)?;
        let output = captured(answer.id, &answer.text, answer.data, true)?;
        let (_, image) = output.image.ok_or(Fault::Unavailable)?;
        Ok(image.into())
    }

    /// `Ok` while the `link` that answered, if any, is still its node's link
    /// with [`BROWSER`].
    fn still_linked(&self, link: Option<(i64, u64)>) -> Result<(), Fault> {
        link.map_or(Ok(()), |(node, conn)| self.current(node, conn, BROWSER))
    }

    fn session(&self, target: Target, bot: i64) -> Arc<Session> {
        Arc::clone(self.table().browsers.entry((target, bot)).or_default())
    }

    /// Sends `action` for `bot` to `target` and waits up to [`TASK_TIMEOUT`]
    /// for its answer, meanwhile running `used` once the node's link or the
    /// default browser's socket carried the call. `hold` comes back with the
    /// answer; when this gives up or is dropped before, `hold` is kept until
    /// the sent call settled.
    async fn browse<H: Send + 'static>(
        &self,
        target: Target,
        bot: i64,
        action: &Action,
        hold: H,
        claim: Option<Transaction<'static, Postgres>>,
        used: impl Future<Output = ()>,
    ) -> Result<(Answer, H), Fault> {
        let params = json!({
            "name": "browser",
            "arguments": { "bot_id": bot, "action": action },
        });
        let looks = action.looks();
        let hub = self.clone();
        let (queue, queued) = oneshot::channel();
        let settled = tokio::spawn(async move {
            // Nobody listens to `queue` once the caller gave up.
            let answer = match target {
                Target::Default => {
                    let (write, written) = oneshot::channel();
                    let _ = queue.send(written);
                    let service = &hub.shared.service;
                    let (text, data) = if looks {
                        service.look(&params, write, claim).await?
                    } else {
                        service.call(&params, write, claim).await?
                    };
                    Answer {
                        id: service::ID,
                        link: None,
                        text,
                        data,
                    }
                }
                Target::Node(node) => {
                    let (sent, written) =
                        hub.send(node, BROWSER, "tools/call", Some(params)).await?;
                    let _ = queue.send(written);
                    let answer = sent.answer(SETTLE_TIMEOUT).await?;
                    Answer {
                        id: answer.id,
                        link: Some((answer.node, answer.conn)),
                        text: answer.text,
                        data: answer.data,
                    }
                }
            };
            Ok::<_, Fault>((answer, hold))
        });
        let announce = async {
            let carried = async { queued.await?.await };
            // The sent call outlives this one's limit; its write does not
            // count after it.
            if let Ok(Ok(())) = time::timeout(TASK_TIMEOUT, carried).await {
                used.await;
            }
        };
        let (settled, ()) = tokio::join!(time::timeout(TASK_TIMEOUT, settled), announce);
        match settled {
            Ok(Ok(outcome)) => outcome,
            _ => Err(Fault::Unavailable),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_side_has_its_own_exact_actions() {
        // Whether the agent and whether a viewer may take it.
        for (action, agent, viewer) in [
            (
                json!({ "type": "open", "url": "https://example.com/a?b#c" }),
                true,
                true,
            ),
            (json!({ "type": "snapshot" }), true, false),
            (json!({ "type": "snapshot", "offset": 20_480 }), true, false),
            (
                json!({ "type": "click", "ref": "@e123456789" }),
                true,
                false,
            ),
            (json!({ "type": "hover", "ref": "@e1" }), true, false),
            (json!({ "type": "check", "ref": "@e1" }), true, false),
            (json!({ "type": "uncheck", "ref": "@e1" }), true, false),
            (
                json!({ "type": "select", "ref": "@e1", "value": "--서울" }),
                true,
                false,
            ),
            (json!({ "type": "keys", "text": "안녕" }), true, false),
            (json!({ "type": "wait", "text": "--done" }), true, false),
            (
                json!({ "type": "wait", "ref": "@e1", "gone": true, "timeout_ms": 15_000 }),
                true,
                false,
            ),
            (json!({ "type": "wait", "ms": 1 }), true, false),
            (
                json!({ "type": "wait", "load": "networkidle" }),
                true,
                false,
            ),
            (json!({ "type": "observe", "fresh": true }), true, false),
            (
                json!({ "type": "fill", "ref": "@e1", "text": "" }),
                true,
                false,
            ),
            (json!({ "type": "press", "key": "Enter" }), true, true),
            (json!({ "type": "scroll", "delta": -300 }), true, true),
            (json!({ "type": "read" }), true, false),
            (json!({ "type": "read", "offset": 9 }), true, false),
            (json!({ "type": "screenshot" }), true, false),
            (json!({ "type": "tabs" }), true, false),
            (json!({ "type": "tab", "index": 0 }), true, true),
            (
                json!({ "type": "new_tab", "url": "http://localhost:3000" }),
                true,
                true,
            ),
            (json!({ "type": "close_tab" }), true, true),
            (json!({ "type": "close_tab", "tab": "t2" }), false, true),
            (json!({ "type": "back" }), true, true),
            (json!({ "type": "forward" }), true, true),
            (json!({ "type": "reload" }), true, true),
            // Only the engine looks for a viewer.
            (json!({ "type": "watch", "seen": "" }), false, false),
            (json!({ "type": "thumbnail", "tab": "t2" }), false, false),
            (json!({ "type": "frame" }), false, false),
            (json!({ "type": "pointer", "x": 0, "y": 719 }), true, true),
            (
                json!({ "type": "pointer", "x": 0, "y": 16_384 }),
                false,
                true,
            ),
            (
                json!({ "type": "pointer", "x": 0, "y": 719, "button": "right" }),
                false,
                true,
            ),
            (json!({ "type": "type", "text": "안녕" }), false, true),
            (json!({ "type": "zoom", "percent": 50 }), false, true),
            (json!({ "type": "zoom", "percent": 200 }), false, true),
        ] {
            assert_eq!(Action::agent(action.clone()).is_ok(), agent, "{action}");
            match Action::viewer(action.clone()) {
                Ok(parsed) => {
                    assert!(viewer, "{action}");
                    // The browser gets exactly what was asked.
                    assert_eq!(serde_json::to_value(parsed).ok(), Some(action));
                }
                Err(fault) => {
                    assert!(!viewer, "{action}");
                    assert_eq!(fault, Fault::Invalid);
                }
            }
        }
    }

    #[test]
    fn refuses_malformed_actions() {
        let mut long_url = "https://example.com/".to_owned();
        long_url.extend(std::iter::repeat_n('a', MAX_URL - long_url.len()));
        let longest = json!({ "type": "open", "url": long_url });
        assert!(Action::agent(longest.clone()).is_ok());
        assert!(Action::viewer(longest).is_ok());
        long_url.push('a');
        for action in [
            json!(null),
            json!("reload"),
            json!(["reload"]),
            json!(["open", "https://example.com"]),
            json!({}),
            json!({ "type": "eval", "script": "1" }),
            json!({ "type": "submit_secrets" }),
            json!({ "type": "submit_secrets", "origin": "https://example.com", "inputs": [["id", "x"]] }),
            json!({ "type": "reload", "profile": "/tmp/x" }),
            json!({ "type": "open" }),
            json!({ "type": "resume", "url": "https://example.com/" }),
            json!({ "type": "open", "url": "https://example.com", "args": [] }),
            json!({ "type": "open", "url": long_url }),
            json!({ "type": "open", "url": "example.com" }),
            json!({ "type": "open", "url": "file:///etc/passwd" }),
            json!({ "type": "open", "url": "javascript:alert(1)" }),
            json!({ "type": "open", "url": "https://user@example.com" }),
            json!({ "type": "open", "url": "https://:pass@example.com" }),
            json!({ "type": "open", "url": " https://example.com" }),
            json!({ "type": "open", "url": "java\nscript:alert(1)" }),
            json!({ "type": "click", "ref": "e1" }),
            json!({ "type": "click", "ref": "@e" }),
            json!({ "type": "click", "ref": "#submit" }),
            json!({ "type": "click", "ref": "@e1 --headed" }),
            json!({ "type": "press", "key": "" }),
            json!({ "type": "press", "key": "a".repeat(MAX_KEY + 1) }),
            json!({ "type": "scroll", "delta": 1.5 }),
            json!({ "type": "click", "ref": "@e1234567890" }),
            json!({ "type": "snapshot", "offset": -1 }),
            json!({ "type": "select", "ref": "@e1", "value": "a\nb" }),
            json!({ "type": "keys", "text": "" }),
            json!({ "type": "keys", "text": "a\tb" }),
            json!({ "type": "keys", "text": "가".repeat(MAX_WORDS + 1) }),
            json!({ "type": "wait" }),
            json!({ "type": "wait", "text": "" }),
            json!({ "type": "wait", "text": "a", "ms": 5 }),
            json!({ "type": "wait", "text": "a", "gone": true }),
            json!({ "type": "wait", "ref": "e1" }),
            json!({ "type": "wait", "ms": 0 }),
            json!({ "type": "wait", "ms": 15_001 }),
            json!({ "type": "wait", "ms": 5, "timeout_ms": 5 }),
            json!({ "type": "wait", "load": "domcontentloaded" }),
            json!({ "type": "wait", "load": "load", "timeout_ms": 0 }),
            json!({ "type": "wait", "ms": 5, "url": "https://example.com" }),
            json!({ "type": "observe" }),
            json!({ "type": "tab", "index": -1 }),
            json!({ "type": "close_tab", "tab": null }),
            json!({ "type": "close_tab", "tab": "" }),
            json!({ "type": "close_tab", "tab": "--all x" }),
            json!({ "type": "close_tab", "tab": "a".repeat(MAX_TAB + 1) }),
            json!({ "type": "pointer", "x": -1, "y": 0 }),
            json!({ "type": "pointer", "x": 0, "y": 0, "button": "middle" }),
            json!({ "type": "type", "text": "" }),
            json!({ "type": "zoom" }),
            json!({ "type": "zoom", "percent": 0 }),
            json!({ "type": "zoom", "percent": 99 }),
            json!({ "type": "zoom", "percent": 250 }),
            json!({ "type": "zoom", "percent": 65_636 }),
            json!({ "type": "zoom", "percent": 100.5 }),
            json!({ "type": "zoom", "percent": "100" }),
        ] {
            assert!(Action::agent(action.clone()).is_err(), "{action}");
            assert!(Action::viewer(action.clone()).is_err(), "{action}");
        }
    }

    #[tokio::test]
    async fn private_submission_requires_the_unheld_observed_default_browser() {
        let hub = Hub::default();
        let inputs = [("login".to_owned(), "example".to_owned())];
        let binding = "a".repeat(32);
        let secrets = Secrets {
            origin: "https://example.com",
            binding: &binding,
            inputs: &inputs,
            submit: false,
        };
        assert_eq!(
            hub.dispatch_secrets(
                hub.reserve_submission(2).expect("exclusive"),
                1,
                Secrets {
                    binding: "",
                    ..secrets
                },
                oneshot::channel().0
            )
            .err(),
            Some(Fault::Invalid)
        );
        for origin in [
            "http://example.com",
            "https://example.com/",
            "https://user@example.com",
        ] {
            assert_eq!(
                hub.dispatch_secrets(
                    hub.reserve_submission(2).expect("exclusive"),
                    1,
                    Secrets { origin, ..secrets },
                    oneshot::channel().0
                )
                .err(),
                Some(Fault::Invalid)
            );
        }
        let submit = || async {
            hub.dispatch_secrets(hub.reserve_submission(2)?, 1, secrets, oneshot::channel().0)?
                .await
        };
        let _node = hub
            .take_browser(Target::Node(1), 2)
            .await
            .expect("node control");
        assert_eq!(submit().await, Err(Fault::Unavailable));
        let viewer = hub
            .take_browser(Target::Default, 2)
            .await
            .expect("default control");
        assert_eq!(submit().await, Err(Fault::Conflict));
        drop(viewer);
        assert_eq!(submit().await, Err(Fault::Conflict));
    }

    #[tokio::test(start_paused = true)]
    async fn a_browser_is_not_inactive_while_an_action_runs_in_it() {
        const NODE: Target = Target::Node(1);
        let hub = Hub::default();
        let running = hub.use_browser(NODE, 2);
        // Those of other bots and in other places have a clock of their own.
        for (target, bot) in [(NODE, 3), (Target::Node(2), 2), (Target::Default, 2)] {
            let start = Instant::now();
            hub.browser_inactive(target, bot).await;
            assert_eq!(start.elapsed(), INACTIVE_AFTER, "{target:?} {bot}");
        }
        let mut inactive = Box::pin(hub.browser_inactive(NODE, 2));
        assert!(
            time::timeout(3 * INACTIVE_AFTER, &mut inactive)
                .await
                .is_err()
        );
        drop(running);
        let end = Instant::now();
        inactive.await;
        assert_eq!(end.elapsed(), INACTIVE_AFTER);
    }

    #[tokio::test]
    async fn control_waits_for_sent_calls_and_excludes_the_agent() {
        const NODE: Target = Target::Node(1);
        let hub = Hub::default();
        let session = hub.session(NODE, 2);
        let click = Action::Click {
            target: "@e1".to_owned(),
        }
        .observes();
        let first = session.act(click).expect("agent acts");
        let second = session.act(click).expect("agent acts beside itself");

        let mut take = Box::pin(hub.take_browser(NODE, 2));
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(take.as_mut().poll(&mut context).is_pending());
        assert!(hub.browser_held(NODE, 2));
        assert_eq!(session.act(click).err(), Some(Fault::Conflict));
        drop(first);
        assert!(take.as_mut().poll(&mut context).is_pending());
        drop(second);
        let control = take.await.expect("control");
        assert_eq!(session.act(click).err(), Some(Fault::Conflict));
        assert_eq!(hub.take_browser(NODE, 2).await.err(), Some(Fault::Conflict));
        // Other bots, nodes, and the default browser are other sessions.
        for (target, bot) in [(NODE, 3), (Target::Node(2), 2), (Target::Default, 2)] {
            assert!(!hub.browser_held(target, bot), "{target:?} {bot}");
            assert!(hub.session(target, bot).act(click).is_ok());
        }

        // The page may have changed: the agent looks before it acts.
        drop(control);
        assert!(!hub.browser_held(NODE, 2));
        assert_eq!(session.act(click).err(), Some(Fault::Conflict));
        // What follows an action would pass the user's changes off as its.
        assert_eq!(
            session
                .act(Action::Observe { fresh: true }.observes())
                .err(),
            Some(Fault::Conflict)
        );
        let look = Action::Snapshot { offset: 0 }.observes();
        let acting = session.act(look).expect("agent looks");

        // A viewer that leaves while it waits holds nothing.
        let mut take = Box::pin(hub.take_browser(NODE, 2));
        assert!(take.as_mut().poll(&mut context).is_pending());
        drop(take);
        assert!(!hub.browser_held(NODE, 2));
        drop(acting);
        assert!(session.act(look).is_ok());
    }
}
