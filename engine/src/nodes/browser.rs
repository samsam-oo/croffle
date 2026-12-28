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
//! session, each with its own set of [`Action`]s.
//!
//! Only one side acts at a time. The agent's calls share an unprotected session; a
//! viewer's [`Control`] excludes them. Taking control refuses new agent
//! calls at once, waits until those already sent have settled, and fails
//! while another viewer has it. A sent call holds its side until the browser
//! answered or the connection to it ended, for at most [`SETTLE_TIMEOUT`],
//! even when nobody waits for it any more, so an abandoned action never
//! overlaps the other side's. Watching takes no side.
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
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock, oneshot};
use tokio::time;
use url::Url;

use super::{Hub, Shared, TASK_TIMEOUT, ToolOutput, captured};
use crate::Fault;
use crate::auth::{Auth, Kind};
use crate::node_wire::BROWSER;
use crate::vault;

pub(super) use service::Service;

/// Socket of the `croffle-browser` service in the engine's container; the
/// running engine builds its hub with it ([`Hub::with_browser_socket`]).
pub const SOCKET: &str = "/cache/croffle-browser/control.sock";

/// Time a sent call may hold its side of a session.
pub const SETTLE_TIMEOUT: Duration = Duration::from_secs(40);
/// Time a viewer waits for the agent's sent calls before it gets control.
pub const TAKE_TIMEOUT: Duration = Duration::from_secs(45);
/// Frames viewers may await per target; more are `Limited`, so watching
/// always leaves task slots for the bots.
pub const MAX_FRAMES: usize = 2;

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
/// Most digits of an element reference.
const MAX_REF_DIGITS: usize = 9;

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
    Snapshot {},
    Click {
        #[serde(rename = "ref")]
        target: String,
    },
    Fill {
        #[serde(rename = "ref")]
        target: String,
        text: String,
    },
    Press {
        key: String,
    },
    Scroll {
        /// Vertical pixels, negative for up.
        delta: i32,
    },
    Read {},
    Screenshot {},
    Tabs {},
    Tab {
        index: u32,
    },
    NewTab {
        url: String,
    },
    CloseTab {},
    Back {},
    Forward {},
    Reload {},
    /// The viewport image with the URL and tabs, for viewers.
    Frame {},
    /// A click at a viewport pixel, for viewers.
    Pointer {
        x: u32,
        y: u32,
    },
    /// Text inserted at the focus, for viewers.
    Type {
        text: String,
    },
}

impl Action {
    /// An action the agent may take; `Invalid` for anything else.
    fn agent(action: Value) -> Result<Self, Fault> {
        let action = Self::parse(action)?;
        match action {
            Self::Frame {} | Self::Pointer { .. } | Self::Type { .. } => Err(Fault::Invalid),
            Self::Open { url } => Ok(Self::Resume { url }),
            _ => Ok(action),
        }
    }

    /// An action a viewer may take; `Invalid` for anything else.
    pub(crate) fn viewer(action: Value) -> Result<Self, Fault> {
        let action = Self::parse(action)?;
        match action {
            Self::Snapshot {}
            | Self::Click { .. }
            | Self::Fill { .. }
            | Self::Read {}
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
            Self::Click { target } | Self::Fill { target, .. } => is_ref(target),
            Self::Press { key } => {
                (1..=MAX_KEY).contains(&key.len()) && !key.chars().any(char::is_control)
            }
            Self::Type { text } => !text.is_empty(),
            _ => true,
        };
        if valid {
            Ok(action)
        } else {
            Err(Fault::Invalid)
        }
    }

    /// Whether a successful result carries an image.
    fn imaged(&self) -> bool {
        matches!(self, Self::Screenshot {} | Self::Frame {})
    }

    /// Navigation must not replace a page the user just handed back unseen.
    fn observes(&self) -> bool {
        matches!(
            self,
            Self::Snapshot {} | Self::Screenshot {} | Self::Read {} | Self::Tabs {}
        )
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
fn is_ref(target: &str) -> bool {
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

/// Only the tool bound to a live private turn can supply this claim.
pub struct Private {
    pub(crate) tx: Transaction<'static, Postgres>,
    pub(crate) approved: bool,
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
    /// Ref numbers belong to a particular snapshot of one private turn.
    pub(crate) fn version(self) -> Option<(i64, u64)> {
        self.protected.then_some((self.epoch, self.revision))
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
    /// Invalidate outstanding decisions when another turn acts, changes
    /// snapshot refs, submits a form, or the user takes control.
    revision: AtomicU64,
}

impl Session {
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
    }
}

/// A frame a viewer awaits from `target`.
struct Watching {
    hub: Hub,
    target: Target,
}

impl Drop for Watching {
    fn drop(&mut self) {
        let mut table = self.hub.table();
        if let Some(count) = table.watching.get_mut(&self.target) {
            *count -= 1;
            if *count == 0 {
                table.watching.remove(&self.target);
            }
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

/// What a viewer sees of a browser session.
pub(crate) struct View {
    pub(crate) page: Page,
    /// The viewport as PNG or JPEG.
    pub(crate) image: Vec<u8>,
}

/// The active tab's URL and every tab.
#[derive(Deserialize, Serialize)]
pub(crate) struct Page {
    pub(crate) url: String,
    pub(crate) tabs: Vec<Tab>,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Tab {
    index: u32,
    title: String,
    active: bool,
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
            // Only the original workspace is constructed with this socket.
            member: false,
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
        let (epoch, protected, revision) = match target {
            Target::Default => {
                let (epoch, protected) = profile(pool, bot).await?;
                if !self.default_browser().await {
                    return Err(Fault::Unavailable);
                }
                (
                    epoch,
                    protected,
                    self.session(target, bot).revision.load(Ordering::Acquire),
                )
            }
            Target::Node(node) => {
                self.allowed_for(pool, node, BROWSER, bot).await?;
                match self.table().links.get(&node) {
                    None => return Err(Fault::Unavailable),
                    Some(link) if link.scopes & BROWSER == 0 => return Err(Fault::Forbidden),
                    Some(_) => (0, false, 0),
                }
            }
        };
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
        let action = Action::agent(action)?;
        let Access { target, bot, .. } = access;
        let auth = Auth::new(pool.clone());
        let session = self.session(target, bot);
        let (acting, claim) = if access.protected {
            let private = private.ok_or(Fault::Forbidden)?;
            if !action.observes() && !private.approved {
                return Err(Fault::Forbidden);
            }
            let acting = session.exclusive(action.observes())?;
            if access.revision != session.revision.load(Ordering::Acquire) {
                return Err(Fault::Conflict);
            }
            if !action.observes() || matches!(action, Action::Snapshot {}) {
                session.revision.fetch_add(1, Ordering::Release);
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
        // Still held here, so no viewer takes control before `changed` is
        // cleared.
        let (answer, _acting) = self
            .browse(target, bot, &action, acting, claim, used)
            .await?;
        let link = answer.link;
        let output = captured(answer.id, &answer.text, answer.data, action.imaged())?;
        auth.check(device, Kind::Device).await?;
        access.agent_granted(self, pool).await?;
        self.still_linked(link)?;
        if action.observes() && !output.failed {
            session.changed.store(false, Ordering::Release);
        }
        Ok(output.into())
    }

    fn reserve_submission(&self, bot: i64) -> Result<Submission, Fault> {
        let session = self.session(Target::Default, bot);
        let acting = session.exclusive(false)?;
        session.revision.fetch_add(1, Ordering::Release);
        Ok(Submission {
            bot,
            _acting: acting,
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
    /// returned future waits for the browser. It borrows no inputs or locks.
    pub(crate) fn dispatch_secrets(
        &self,
        permit: Submission,
        device: i64,
        origin: &str,
        binding: &str,
        inputs: &[(String, String)],
        written: oneshot::Sender<()>,
    ) -> Result<impl Future<Output = Result<(), Fault>> + use<>, Fault> {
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
        let request = service::submission(bot, origin, binding, inputs)?;
        let hub = self.clone();
        // Keep the side until the socket settles, even on cancellation.
        let settled = tokio::spawn(async move {
            let _permit = permit;
            let (text, data) = hub.shared.service.exchange(request, written, ()).await?;
            let answer = captured(service::ID, &text, data, false)?;
            if answer.failed || !answer.text.is_empty() {
                return Err(Fault::Unavailable);
            }
            Ok(())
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
        let (answer, _control) = self
            .browse(
                control.target,
                control.bot,
                action,
                Arc::clone(control),
                claim,
                ready(()),
            )
            .await?;
        if captured(answer.id, &answer.text, answer.data, false)?.failed {
            Err(Fault::Unavailable)
        } else {
            Ok(())
        }
    }

    /// The current view of the browser of `bot` on `target`. `Limited` while
    /// viewers await [`MAX_FRAMES`] of the target; other faults as for
    /// [`Hub::control_browser`].
    pub(crate) async fn watch_browser(
        &self,
        target: Target,
        bot: i64,
        claim: Option<Transaction<'static, Postgres>>,
    ) -> Result<View, Fault> {
        let watching = self.watching(target)?;
        let (answer, _watching) = self
            .browse(target, bot, &Action::Frame {}, watching, claim, ready(()))
            .await?;
        self.still_linked(answer.link)?;
        let output = captured(answer.id, &answer.text, answer.data, true)?;
        // Without one the tool failed.
        let (_, image) = output.image.ok_or(Fault::Unavailable)?;
        let page = serde_json::from_str(&output.text).map_err(|_| Fault::Unavailable)?;
        Ok(View { page, image })
    }

    /// `Ok` while the `link` that answered, if any, is still its node's link
    /// with [`BROWSER`].
    fn still_linked(&self, link: Option<(i64, u64)>) -> Result<(), Fault> {
        link.map_or(Ok(()), |(node, conn)| self.current(node, conn, BROWSER))
    }

    fn session(&self, target: Target, bot: i64) -> Arc<Session> {
        Arc::clone(self.table().browsers.entry((target, bot)).or_default())
    }

    fn watching(&self, target: Target) -> Result<Watching, Fault> {
        let mut table = self.table();
        let count = table.watching.entry(target).or_default();
        if *count >= MAX_FRAMES {
            return Err(Fault::Limited);
        }
        *count += 1;
        Ok(Watching {
            hub: self.clone(),
            target,
        })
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
        let hub = self.clone();
        let (queue, queued) = oneshot::channel();
        let settled = tokio::spawn(async move {
            // Nobody listens to `queue` once the caller gave up.
            let answer = match target {
                Target::Default => {
                    let (write, written) = oneshot::channel();
                    let _ = queue.send(written);
                    let (text, data) = hub.shared.service.call(&params, write, claim).await?;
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
            (json!({ "type": "click", "ref": "@e12" }), true, false),
            (
                json!({ "type": "fill", "ref": "@e1", "text": "" }),
                true,
                false,
            ),
            (json!({ "type": "press", "key": "Enter" }), true, true),
            (json!({ "type": "scroll", "delta": -300 }), true, true),
            (json!({ "type": "read" }), true, false),
            (json!({ "type": "screenshot" }), true, false),
            (json!({ "type": "tabs" }), true, false),
            (json!({ "type": "tab", "index": 0 }), true, true),
            (
                json!({ "type": "new_tab", "url": "http://localhost:3000" }),
                true,
                true,
            ),
            (json!({ "type": "close_tab" }), true, true),
            (json!({ "type": "back" }), true, true),
            (json!({ "type": "forward" }), true, true),
            (json!({ "type": "reload" }), true, true),
            (json!({ "type": "frame" }), false, true),
            (json!({ "type": "pointer", "x": 0, "y": 719 }), false, true),
            (json!({ "type": "type", "text": "안녕" }), false, true),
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
            json!({ "type": "tab", "index": -1 }),
            json!({ "type": "pointer", "x": -1, "y": 0 }),
            json!({ "type": "type", "text": "" }),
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
        assert_eq!(
            hub.dispatch_secrets(
                hub.reserve_submission(2).expect("exclusive"),
                1,
                "https://example.com",
                "",
                &inputs,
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
                    origin,
                    &binding,
                    &inputs,
                    oneshot::channel().0
                )
                .err(),
                Some(Fault::Invalid)
            );
        }
        let submit = || async {
            hub.dispatch_secrets(
                hub.reserve_submission(2)?,
                1,
                "https://example.com",
                &binding,
                &inputs,
                oneshot::channel().0,
            )?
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
        let acting = session
            .act(Action::Snapshot {}.observes())
            .expect("agent looks");

        // A viewer that leaves while it waits holds nothing.
        let mut take = Box::pin(hub.take_browser(NODE, 2));
        assert!(take.as_mut().poll(&mut context).is_pending());
        drop(take);
        assert!(!hub.browser_held(NODE, 2));
        drop(acting);
        assert!(session.act(Action::Snapshot {}.observes()).is_ok());
    }
}
