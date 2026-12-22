//! The bots' own browsers on nodes: which actions exist, who may act, and
//! the calls of the node's `browser` tool.
//!
//! A browser session belongs to one bot on one node; the engine alone picks
//! the bot in `{"bot_id":n,"action":{…}}`. The agent ([`Hub::browser`]) and
//! the live viewer ([`crate::browser`]) use the same session, each with its
//! own set of [`Action`]s.
//!
//! Only one side acts at a time. The agent's calls share the session; a
//! viewer's [`Control`] excludes them. Taking control refuses new agent
//! calls at once, waits until those already sent have settled, and fails
//! while another viewer has it. A sent call holds its side until the node
//! answered or its link ended, for at most [`SETTLE_TIMEOUT`], even when
//! nobody waits for it any more, so an abandoned action never overlaps the
//! other side's. Watching takes no side.
//!
//! After a viewer had control the page may be another one. The agent must
//! look at it ([`Action::observes`]) before it may act on it again.
//!
//! The gate lives in the engine process that holds the node's link, like
//! the rest of the [`Hub`].

use std::future::ready;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock, oneshot};
use tokio::time;
use url::Url;

use super::{Answer, Hub, TASK_TIMEOUT, ToolOutput, captured};
use crate::Fault;
use crate::auth::{Auth, Kind};
use crate::node_wire::BROWSER;

/// Time a sent call may hold its side of a session.
pub const SETTLE_TIMEOUT: Duration = Duration::from_secs(40);
/// Time a viewer waits for the agent's sent calls before it gets control.
pub const TAKE_TIMEOUT: Duration = Duration::from_secs(45);
/// Frames viewers may await per node; more are `Limited`, so watching
/// always leaves task slots for the bots.
pub const MAX_FRAMES: usize = 2;

/// Longest URL, in bytes; the node takes no longer one.
const MAX_URL: usize = 4096;
/// Longest key name, in bytes.
const MAX_KEY: usize = 64;
/// Most digits of an element reference.
const MAX_REF_DIGITS: usize = 9;

/// One browser action, as the node's `browser` tool takes it. Not `Debug`:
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

/// Who acts in one bot's browser on one node.
#[derive(Default)]
pub(super) struct Session {
    /// A viewer has control or waits for it.
    held: AtomicBool,
    /// Read by the agent's calls, written by the viewer in control.
    acting: Arc<RwLock<()>>,
    /// A viewer had control since the agent last saw the page.
    changed: AtomicBool,
}

impl Session {
    /// The agent's side for one call of `action`; `Conflict` while a viewer
    /// has control or waits for it, and for an action on a page the agent
    /// has not seen since.
    fn act(&self, action: &Action) -> Result<OwnedRwLockReadGuard<()>, Fault> {
        if self.held.load(Ordering::Acquire) {
            return Err(Fault::Conflict);
        }
        let acting = Arc::clone(&self.acting)
            .try_read_owned()
            .map_err(|_| Fault::Conflict)?;
        if !action.observes() && self.changed.load(Ordering::Acquire) {
            return Err(Fault::Conflict);
        }
        Ok(acting)
    }
}

/// A viewer's exclusive control of one bot's browser on one node; dropping
/// it, and every call sent with it, lets the agent act again.
pub(crate) struct Control {
    node: i64,
    bot: i64,
    // Declared before `_held`, so that it is free once the session shows as
    // not held.
    _acting: OwnedRwLockWriteGuard<()>,
    _held: Held,
}

/// Marks its session as held.
struct Held(Arc<Session>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.held.store(false, Ordering::Release);
    }
}

/// A frame a viewer awaits from `node`.
struct Watching {
    hub: Hub,
    node: i64,
}

impl Drop for Watching {
    fn drop(&mut self) {
        let mut table = self.hub.table();
        if let Some(count) = table.watching.get_mut(&self.node) {
            *count -= 1;
            if *count == 0 {
                table.watching.remove(&self.node);
            }
        }
    }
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
    /// The node whose browsers a request for `node` uses: that node, or
    /// without one the only linked node with [`BROWSER`].
    ///
    /// Faults: `Invalid` for an unknown, revoked, or non-node ID,
    /// `Forbidden` when the grant or the link lacks [`BROWSER`],
    /// `Conflict` when several nodes qualify, and `Unavailable` when none
    /// does or the named one is offline.
    pub async fn browser_node(&self, pool: &PgPool, node: Option<i64>) -> Result<i64, Fault> {
        let Some(node) = node else {
            return self.choose(pool, BROWSER).await;
        };
        self.allowed(pool, node, BROWSER).await?;
        match self.table().links.get(&node) {
            None => Err(Fault::Unavailable),
            Some(link) if link.scopes & BROWSER == 0 => Err(Fault::Forbidden),
            Some(_) => Ok(node),
        }
    }

    /// Whether a viewer has control of the browser of `bot` on `node`, or
    /// waits for the agent's last call to end; [`Hub::browser`] is
    /// `Conflict` meanwhile.
    pub fn browser_held(&self, node: i64, bot: i64) -> bool {
        self.table()
            .browsers
            .get(&(node, bot))
            .is_some_and(|session| session.held.load(Ordering::Acquire))
    }

    /// Runs the agent's `action` in the browser of `bot` on `node` for the
    /// active `device`. The text, prefixed with `error: ` when the tool
    /// failed, and the image of a screenshot are for the agent only, and
    /// released only once the device, the grant, and the link that answered
    /// are confirmed again.
    ///
    /// `used` runs once the node's link carried the call, while its answer
    /// is awaited. It has ended when this answers and cannot change the
    /// answer. It never runs for a call that did not reach the node.
    ///
    /// Faults: `Invalid` for a malformed or viewer-only action or a bot ID
    /// that is not positive, `Unauthorized` for an inactive device,
    /// `Forbidden` when the grant or link lacks [`BROWSER`], `Conflict`,
    /// with nothing sent, while a viewer has control or when the page must
    /// be observed first, `Limited` at
    /// [`MAX_TASKS`](super::MAX_TASKS), and `Unavailable` when the node is
    /// offline, disconnects, answers malformed, or not within
    /// [`TASK_TIMEOUT`].
    pub async fn browser(
        &self,
        pool: &PgPool,
        device: i64,
        node: i64,
        bot: i64,
        action: Value,
        used: impl Future<Output = ()>,
    ) -> Result<ToolOutput, Fault> {
        let action = Action::agent(action)?;
        if bot <= 0 {
            return Err(Fault::Invalid);
        }
        let auth = Auth::new(pool.clone());
        auth.check(device, Kind::Device).await?;
        self.allowed(pool, node, BROWSER).await?;
        let session = self.session(node, bot);
        let acting = session.act(&action)?;
        // Still held here, so no viewer takes control before `changed` is
        // cleared.
        let (answer, _acting) = self.browse(node, bot, &action, acting, used).await?;
        let conn = answer.conn;
        let output = captured(answer.id, &answer.text, answer.data, action.imaged())?;
        auth.check(device, Kind::Device).await?;
        self.allowed(pool, node, BROWSER).await?;
        self.current(node, conn, BROWSER)?;
        if action.observes() && !output.failed {
            session.changed.store(false, Ordering::Release);
        }
        Ok(output.into())
    }

    /// Takes control of the browser of `bot` on `node` for a viewer, once
    /// the agent's sent calls have settled. `Conflict` while another viewer
    /// has it, or when they do not settle within [`TAKE_TIMEOUT`].
    pub(crate) async fn take_browser(&self, node: i64, bot: i64) -> Result<Control, Fault> {
        let session = self.session(node, bot);
        if session.held.swap(true, Ordering::AcqRel) {
            return Err(Fault::Conflict);
        }
        let held = Held(Arc::clone(&session));
        let acting = Arc::clone(&session.acting).write_owned();
        let acting = time::timeout(TAKE_TIMEOUT, acting)
            .await
            .map_err(|_| Fault::Conflict)?;
        session.changed.store(true, Ordering::Release);
        Ok(Control {
            node,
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
    ) -> Result<(), Fault> {
        let (answer, _control) = self
            .browse(
                control.node,
                control.bot,
                action,
                Arc::clone(control),
                ready(()),
            )
            .await?;
        if captured(answer.id, &answer.text, answer.data, false)?.failed {
            Err(Fault::Unavailable)
        } else {
            Ok(())
        }
    }

    /// The current view of the browser of `bot` on `node`. `Limited` while
    /// viewers await [`MAX_FRAMES`] of the node; other faults as for
    /// [`Hub::control_browser`].
    pub(crate) async fn watch_browser(&self, node: i64, bot: i64) -> Result<View, Fault> {
        let watching = self.watching(node)?;
        let (answer, _watching) = self
            .browse(node, bot, &Action::Frame {}, watching, ready(()))
            .await?;
        self.current(node, answer.conn, BROWSER)?;
        let output = captured(answer.id, &answer.text, answer.data, true)?;
        // Without one the tool failed.
        let (_, image) = output.image.ok_or(Fault::Unavailable)?;
        let page = serde_json::from_str(&output.text).map_err(|_| Fault::Unavailable)?;
        Ok(View { page, image })
    }

    fn session(&self, node: i64, bot: i64) -> Arc<Session> {
        Arc::clone(self.table().browsers.entry((node, bot)).or_default())
    }

    fn watching(&self, node: i64) -> Result<Watching, Fault> {
        let mut table = self.table();
        let count = table.watching.entry(node).or_default();
        if *count >= MAX_FRAMES {
            return Err(Fault::Limited);
        }
        *count += 1;
        Ok(Watching {
            hub: self.clone(),
            node,
        })
    }

    /// Sends `action` for `bot` to `node` and waits up to [`TASK_TIMEOUT`]
    /// for its answer, meanwhile running `used` once the node's link
    /// carried the call. `hold` comes back with the answer; when this gives
    /// up or is dropped before, `hold` is kept until the sent call settled.
    async fn browse<H: Send + 'static>(
        &self,
        node: i64,
        bot: i64,
        action: &Action,
        hold: H,
        used: impl Future<Output = ()>,
    ) -> Result<(Answer, H), Fault> {
        let params = json!({
            "name": "browser",
            "arguments": { "bot_id": bot, "action": action },
        });
        let hub = self.clone();
        let (queue, queued) = oneshot::channel();
        let settled = tokio::spawn(async move {
            let (sent, written) = hub.send(node, BROWSER, "tools/call", Some(params)).await?;
            // Nobody listens once the caller gave up.
            let _ = queue.send(written);
            let answer = sent.answer(SETTLE_TIMEOUT).await?;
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
                    // The node gets exactly what was asked.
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
    async fn control_waits_for_sent_calls_and_excludes_the_agent() {
        let hub = Hub::default();
        let session = hub.session(1, 2);
        let click = Action::Click {
            target: "@e1".to_owned(),
        };
        let first = session.act(&click).expect("agent acts");
        let second = session.act(&click).expect("agent acts beside itself");

        let mut take = Box::pin(hub.take_browser(1, 2));
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(take.as_mut().poll(&mut context).is_pending());
        assert!(hub.browser_held(1, 2));
        assert_eq!(session.act(&click).err(), Some(Fault::Conflict));
        drop(first);
        assert!(take.as_mut().poll(&mut context).is_pending());
        drop(second);
        let control = take.await.expect("control");
        assert_eq!(session.act(&click).err(), Some(Fault::Conflict));
        assert_eq!(hub.take_browser(1, 2).await.err(), Some(Fault::Conflict));
        // Other bots and nodes are other sessions.
        assert!(!hub.browser_held(1, 3) && !hub.browser_held(2, 2));
        assert!(hub.session(1, 3).act(&click).is_ok());

        // The page may have changed: the agent looks before it acts.
        drop(control);
        assert!(!hub.browser_held(1, 2));
        assert_eq!(session.act(&click).err(), Some(Fault::Conflict));
        let acting = session.act(&Action::Snapshot {}).expect("agent looks");

        // A viewer that leaves while it waits holds nothing.
        let mut take = Box::pin(hub.take_browser(1, 2));
        assert!(take.as_mut().poll(&mut context).is_pending());
        drop(take);
        assert!(!hub.browser_held(1, 2));
        drop(acting);
        assert!(session.act(&Action::Snapshot {}).is_ok());
    }
}
