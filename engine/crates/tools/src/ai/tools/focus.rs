//! What one AI turn last saw and where it works: the guard of its inputs,
//! the reminders that lead it back to its window or tab, and the last image
//! it got, which it need not get twice and may show in its chat or send to a
//! channel.
//!
//! A [`Focus`] lives in memory for one turn and ends with it. It keeps node,
//! process, window, and tab numbers, times, that one image and the latest
//! secure form's origin, field metadata and one-shot binding, never a page
//! title, action URL or typed text; of a page's address only a hash that
//! tells another one. None of this observation state is logged or stored.
//! Before dispatch, the turn durably checkpoints identities of actions
//! that might change something, not their inputs or outputs. An untimed
//! question inherits the same snapshot atomically for its continuation.
//! Beside that it holds the MCP tools the turn already searched
//! ([`Catalogs`]) and, in a turn nobody watches, the count of commands that
//! keep failing the same way ([`Streak`]).
//!
//! The image is known by the cursor of the call that captured it, which the
//! turn is told with it ([`Focus::screenshot`]). The next image it gets
//! takes its place. An identical one that is left out does not: the first
//! cursor stays the valid one, and the turn is told it again.
//!
//! On a node's screen:
//!
//! - An input bound to a window needs a look at that window
//!   (`get_window_state`) that is the last window looked at, at most
//!   [`FRESH`] ago or since its last input that worked. `click` and
//!   `scroll` also need its image, at most [`FRESH`] old, as the latest
//!   whole image of that screen and with no input since: the window may
//!   have changed under those pixels.
//! - A desktop input needs a `screenshot` at most [`FRESH`] ago. Any input
//!   uses it up, and so does looking at a window: whatever is in front may
//!   have changed. Only the turn's very first action on a node's screen may
//!   be a desktop input without one.
//! - An input or a look that failed takes the window's look back, so the
//!   turn looks again instead of trying the same input elsewhere.
//!
//! In a bot's browser every chat works in a tab of its own, so nothing here
//! says anything of the tabs of other chats. The turn's use of a browser, which
//! its views show at that tab, ends with the turn ([`Focus::work`]).
//! An action with a ref needs a new snapshot once the
//! turn moved to another page or tab, met `conflict`, or had an action fail.
//! What the engine reads by itself after an action ([`Focus::observed`])
//! counts as one, but never offers targets for a secure form: only a
//! snapshot the turn asked for does. A click at a pixel needs a screenshot
//! that nothing else in that browser followed, another turn or the user
//! included, but such clicks and waits of the turn after which nothing on the
//! page had changed: anything else may have scrolled it.
//!
//! A refused action reaches no node and asks for no approval. The guard
//! only ever refuses; it allows nothing the approvals and grants do not.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use url::Url;

use super::mcp::Catalogs;
use super::streak::Streak;
use crate::Fault;
use crate::nodes::ToolOutput;
use crate::nodes::browser::{Target, Working};
use crate::nodes::observe::{Action, Observation, Window};
use crate::vault::{self, Role};

/// How long a look at a window or the desktop holds for inputs.
const FRESH: Duration = Duration::from_secs(120);
/// Starts every refusal, as a tool's own failure starts.
const REFUSED: &str = "error: conflict. Nothing was sent.";
/// Stands for an image the turn already has.
const UNCHANGED: &str =
    "The image is identical to the last one you received, so it is not repeated.";
/// The kind of a `snapshot` that starts within the text. It shows refs, but
/// a page can write whatever its first line says, a secure form's header too.
pub(super) const SNAPSHOT_REST: &str = "snapshot rest";

/// What one AI turn last saw and where it works, for all its tool calls.
#[derive(Default)]
pub struct Focus {
    pub state: Mutex<State>,
    pub catalogs: Catalogs,
    pub streak: Streak,
    pub(super) effects: tokio::sync::Mutex<super::asking::Effects>,
    /// The browsers the turn uses, until it ends.
    working: Mutex<HashMap<Target, Working>>,
    /// At most one external question for review, even on denial or a lost reply.
    pub friend_question: OnceLock<()>,
}

#[derive(Default)]
pub struct State {
    /// By node, once an action of the turn went to its screen.
    screens: HashMap<i64, Screen>,
    /// The bot's browsers, the default one and those on nodes.
    browsers: HashMap<Target, Browser>,
    /// A lock or key rotation retires even an unconsumed snapshot.
    form: Option<(i64, FormReview)>,
    /// The last image the turn received.
    image: Option<Image>,
}

/// This header is generated only by the default browser service. The page
/// body always comes *after* a literal `url: ` line. Never search it for a
/// binding or accept one from a node, the model or a paired device.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FormReview {
    binding: String,
    /// That of the document with the inputs, which may be a frame of the
    /// page that the `url: ` line names.
    origin: String,
    targets: Vec<FormTarget>,
    #[serde(default)]
    direct: Vec<DirectTarget>,
    /// Whether the service can also submit what it filled.
    #[serde(default)]
    submit: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct FormTarget {
    form: usize,
    target: String,
    r#type: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DirectTarget {
    target: String,
    pub r#type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What the service takes the input for, left out when that is unclear.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
}

/// Only the selected direct inputs, in request order, go to a paired
/// device. The private binding stays with the waiting call.
pub(super) struct FormBinding {
    pub binding: String,
    pub compatible: bool,
    pub password_safe: bool,
    pub direct: Vec<DirectTarget>,
}

impl DirectTarget {
    pub fn target(&self) -> &str {
        &self.target
    }

    fn valid(&self) -> bool {
        self.target.strip_prefix("@fill:").is_some_and(|n| {
            !n.starts_with('0')
                && n.bytes().all(|b| b.is_ascii_digit())
                && n.parse::<u8>().is_ok_and(|n| (1..=32).contains(&n))
        }) && matches!(
            self.r#type.as_str(),
            "text" | "email" | "search" | "password" | "tel" | "number" | "url" | "textarea"
        ) && self.name.as_ref().is_none_or(|name| {
            (1..=128).contains(&name.len())
                && !name
                    .chars()
                    .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\\'))
        })
    }
}

impl FormReview {
    fn extract(text: &mut String) -> Result<Option<Self>, Fault> {
        let Some(header) = text.strip_prefix("Croffle-private-form/1 ") else {
            return Ok(None);
        };
        let (json, page) = header.split_once('\n').ok_or(Fault::Unavailable)?;
        let review: Self = serde_json::from_str(json).map_err(|_| Fault::Unavailable)?;
        // A target must have exactly one meaning on the private wire.
        if review.targets.len() > 32 || review.direct.len() > 32 {
            return Err(Fault::Unavailable);
        }
        for (index, input) in review.targets.iter().enumerate() {
            if input.target.starts_with("@fill:")
                || review.targets[..index]
                    .iter()
                    .any(|other| other.target == input.target)
            {
                return Err(Fault::Unavailable);
            }
        }
        for (index, input) in review.direct.iter().enumerate() {
            if !input.valid()
                || review.direct[..index].iter().any(|other| {
                    other.target == input.target
                        || (input.name.is_some() && other.name == input.name)
                })
            {
                return Err(Fault::Unavailable);
            }
        }
        let header_end = text.len() - page.len();
        let mut shown = Vec::with_capacity(json.len());
        if let Some(page) = site(page).filter(|page| *page != review.origin) {
            // Nobody on the page could tell that a frame in it is not as safe
            // as its address says, or that the page around a safe one is not.
            let secure = |origin: &str| origin.starts_with("https:");
            if secure(&page) != secure(&review.origin) {
                return Err(Fault::Unavailable);
            }
            vault::validate_origin(&review.origin).map_err(|_| Fault::Unavailable)?;
            shown.extend_from_slice(b"Secure fill origin: ");
            shown.extend_from_slice(review.origin.as_bytes());
            shown.push(b'\n');
        }
        if !review.targets.is_empty() {
            shown.extend_from_slice(b"Secure form targets: ");
            serde_json::to_writer(&mut shown, &review.targets).map_err(|_| Fault::Unavailable)?;
            shown.push(b'\n');
        }
        if !review.direct.is_empty() {
            shown.extend_from_slice(b"Secure fill targets: ");
            serde_json::to_writer(&mut shown, &review.direct).map_err(|_| Fault::Unavailable)?;
            shown.push(b'\n');
        }
        let shown = std::str::from_utf8(&shown).map_err(|_| Fault::Unavailable)?;
        text.replace_range(..header_end, shown);
        Ok(Some(review))
    }

    fn bind<'a>(
        mut self,
        targets: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<FormBinding, Fault> {
        let mut form = None;
        let mut direct = Vec::new();
        let mut compatible = true;
        let mut password_safe = true;
        for (target, kind) in targets {
            let input_type =
                if let Some(index) = self.direct.iter().position(|entry| entry.target == target) {
                    if form.is_some() {
                        return Err(Fault::Conflict);
                    }
                    direct.push(self.direct.swap_remove(index));
                    direct.last().expect("selected input").r#type.as_str()
                } else {
                    let input = self
                        .targets
                        .iter()
                        .find(|entry| entry.target == target)
                        .ok_or(Fault::Conflict)?;
                    if !direct.is_empty() || *form.get_or_insert(input.form) != input.form {
                        return Err(Fault::Conflict);
                    }
                    input.r#type.as_str()
                };
            password_safe &= kind != "password" || input_type == "password";
            compatible &= matches!(
                (kind, input_type),
                ("text" | "email", "text" | "email")
                    | ("password", "password")
                    | ("otp", "text" | "tel" | "number")
            );
        }
        if form.is_none() && direct.is_empty() {
            return Err(Fault::Conflict);
        }
        Ok(FormBinding {
            binding: self.binding,
            compatible,
            password_safe,
            direct,
        })
    }
}

#[derive(Default)]
struct Screen {
    /// The last window looked at, and when it was last known to be there.
    window: Option<(Window, Instant)>,
    /// The last `screenshot`, until an input or a look at a window.
    desktop: Option<Instant>,
    /// The window the latest whole image shows, and when it was taken;
    /// `None` when that image shows the desktop or an input came since.
    image: Option<(Window, Instant)>,
    /// Where the turn works, a hint that outlives the looks: the window of
    /// its last input that worked, or before any the last one looked at.
    working: Option<Window>,
    /// Whether an input worked in `working`.
    acted: bool,
}

#[derive(Default)]
struct Browser {
    /// Element refs the turn has may belong to another page.
    moved: bool,
    /// A protected profile may be used by another turn of the same bot.
    refs: Option<(i64, u64)>,
    /// The session's revision right after the turn last saw the whole page.
    /// Any other one means that the page may have changed since, or that the
    /// browser last showed it to another turn.
    seen: Option<u64>,
    /// The last screenshot, while its pixels still show the page.
    picture: Option<Picture>,
    /// An action met `conflict` since the turn last looked.
    lost: bool,
    /// Where the turn works.
    tab: Option<Tab>,
    /// The page the last answer that named one was from.
    place: Option<Place>,
}

/// A screenshot of a browser's page: the version of a protected profile and
/// the session's revision it was taken at.
#[derive(PartialEq, Eq)]
struct Picture {
    version: Option<(i64, u64)>,
    revision: u64,
}

/// What an action takes from an earlier look at the page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Relies {
    Nothing,
    /// An element ref.
    Refs,
    /// A pixel of a screenshot.
    Picture,
}

/// A page the turn knows it is on: its tab and a hash of its address without
/// the fragment, each where the answer named it.
#[derive(Clone, Copy)]
pub struct Place {
    tab: Option<u32>,
    page: Option<u64>,
}

impl Place {
    fn new(tab: Option<Tab>, url: &str) -> Self {
        // An older browser service names only the site after a secure fill,
        // where any whole address has at least the path `/`.
        let whole = url
            .split_once("://")
            .is_some_and(|(_, rest)| rest.contains('/'));
        Self {
            tab: tab.map(|tab| tab.id),
            page: whole.then(|| {
                let mut hasher = DefaultHasher::new();
                url.split('#').next().hash(&mut hasher);
                hasher.finish()
            }),
        }
    }

    /// Whether an action's answer `text` names this page. The tab and the
    /// address count from the first answer on that names them.
    pub fn stays(&mut self, text: &str) -> bool {
        let Some((
            _,
            Some(Self {
                tab: Some(tab),
                page: Some(page),
            }),
        )) = landed(text)
        else {
            return false;
        };
        self.tab.replace(tab).is_none_or(|known| known == tab)
            & self.page.replace(page).is_none_or(|known| known == page)
    }
}

/// A browser tab as its browser names it.
#[derive(Clone, Copy)]
struct Tab {
    id: u32,
    index: u32,
}

/// An image the turn received.
struct Image {
    source: Source,
    /// Of the first event of the call that captured it.
    cursor: i64,
    /// The image bytes in standard base64.
    data: String,
}

/// What an image shows: the node or browser, and what was captured there.
#[derive(PartialEq)]
enum Source {
    Screen(i64, Observation),
    /// With the tab's ID, if known.
    Browser(Target, Option<u32>),
}

impl Focus {
    /// That of a turn nobody watches, which ends after `stop` identical
    /// command failures in a row; `None` guards nothing, like the default.
    pub fn guarding(stop: Option<u32>) -> Self {
        Self {
            streak: Streak::new(stop),
            ..Self::default()
        }
    }

    /// How many identical command failures in a row end the turn, or 0 while
    /// it may go on.
    pub fn repeated(&self) -> u32 {
        self.streak.ended()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Why `action` must not run on the screen of `node` now; `None` when
    /// it may.
    pub fn refuse(&self, node: i64, action: &Action) -> Option<String> {
        self.state().refuse(node, action, Instant::now())
    }

    /// Notes the `outcome` of `action`, which ran on the screen of `node`
    /// as the call whose first event is `cursor`, adds a reminder to its
    /// text where one helps, and leaves out an image the turn already has.
    /// The text also names the image for [`Focus::screenshot`].
    pub fn settle(
        &self,
        node: i64,
        action: &Action,
        cursor: i64,
        outcome: &mut Result<ToolOutput, Fault>,
    ) {
        self.state()
            .settle(node, action, cursor, outcome, Instant::now());
    }

    /// Whether the turn has used the browser `target`.
    pub(super) fn works(&self, target: Target) -> bool {
        self.working().contains_key(&target)
    }

    /// Notes that it does, and with what it tells others so.
    pub(super) fn work(&self, target: Target, working: Working) {
        self.working().insert(target, working);
    }

    fn working(&self) -> MutexGuard<'_, HashMap<Target, Working>> {
        self.working.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// [`Focus::refuse`] for an action in the browser `target` that relies
    /// on `relies`, with the profile's `version` and the session's
    /// `revision` as they are now.
    pub(super) fn refuse_browser(
        &self,
        target: Target,
        relies: Relies,
        version: Option<(i64, u64)>,
        revision: u64,
    ) -> Option<String> {
        self.state()
            .refuse_browser(target, relies, version, revision)
    }

    /// Notes a screenshot that the turn got of the browser at `version` and
    /// `revision`.
    pub fn pictured(&self, target: Target, version: Option<(i64, u64)>, revision: u64) {
        let mut state = self.state();
        state.browsers.entry(target).or_default().picture = Some(Picture { version, revision });
    }

    /// The page of the browser `target` as the turn last saw it, if it did.
    pub fn place(&self, target: Target) -> Option<Place> {
        self.state().browsers.get(&target)?.place
    }

    /// Whether the turn saw the page as it was at the session's `revision`
    /// and did not move to another one.
    pub fn fresh(&self, target: Target, revision: u64) -> bool {
        self.state()
            .browsers
            .get(&target)
            .is_some_and(|browser| !browser.moved && browser.seen == Some(revision))
    }

    /// Notes a snapshot that the turn asked for at the session's `revision`
    /// and got; one that is only the `rest` of the text keeps what was seen.
    pub fn looked(&self, target: Target, revision: u64, rest: bool) {
        let mut state = self.state();
        let browser = state.browsers.entry(target).or_default();
        if !rest || browser.seen == Some(revision) {
            browser.seen = Some(revision.wrapping_add(1));
        }
    }

    /// Notes that the engine showed the turn the page after an action, by a
    /// call sent at `revision` and `version` that answered `state` first.
    /// `pictured` when the screenshot from before still shows the page.
    pub fn observed(
        &self,
        target: Target,
        version: Option<(i64, u64)>,
        revision: u64,
        state: &str,
        pictured: bool,
    ) {
        let mut focus = self.state();
        if target == Target::Default {
            focus.form = None;
        }
        let browser = focus.browsers.entry(target).or_default();
        // As for a snapshot, this call was the revision's next dispatch.
        let version = version.map(following);
        browser.moved = false;
        browser.refs = version;
        let revision = revision.wrapping_add(1);
        browser.seen = Some(revision);
        browser.picture = pictured.then_some(Picture { version, revision });
        if let Some((tab, place)) = landed(state) {
            browser.tab = tab.or(browser.tab);
            browser.place = place;
        }
    }

    /// Notes that a dialog kept a look at `revision` from a page the turn had
    /// seen as it was before: the next look need not show all of it again.
    /// This one showed no refs, so it does not count for them.
    pub fn interrupted(&self, target: Target, revision: u64) {
        let mut state = self.state();
        state.browsers.entry(target).or_default().seen = Some(revision.wrapping_add(1));
    }

    /// Notes that the engine could not show the turn the page after an
    /// action. A `conflict` means that the user or another turn has it now.
    pub fn unobserved(&self, target: Target, fault: Fault) {
        if fault == Fault::Conflict {
            let mut state = self.state();
            let browser = state.browsers.entry(target).or_default();
            browser.lost = true;
            browser.leave();
        }
    }

    /// What `read` makes of the origin, the direct inputs, and whether the
    /// service can submit them, in the snapshot the next secure request is
    /// bound to. It stays there for that request.
    pub(super) fn direct_inputs<T>(
        &self,
        epoch: i64,
        read: impl FnOnce(&str, &[DirectTarget], bool) -> T,
    ) -> Option<T> {
        let state = self.state();
        let (captured, review) = state.form.as_ref()?;
        (*captured == epoch).then(|| read(&review.origin, &review.direct, review.submit))
    }

    /// Pin the request (including an unattended one) to the snapshot
    /// *before* asking for approval, not to whatever is active afterwards.
    /// Only the default browser's selected targets determine the mode,
    /// destination types and eligibility for automatic use.
    pub(super) fn take_form<'a>(
        &self,
        origin: &str,
        targets: impl IntoIterator<Item = (&'a str, &'a str)>,
        epoch: i64,
    ) -> Result<FormBinding, Fault> {
        let (_, review) = self
            .state()
            .form
            .take()
            .filter(|(captured, review)| *captured == epoch && review.origin == origin)
            .ok_or(Fault::Conflict)?;
        review.bind(targets)
    }

    /// A secure submission can navigate, even if its result is uncertain.
    pub(super) fn submitted_form(&self) {
        self.state()
            .browsers
            .entry(Target::Default)
            .or_default()
            .leave();
    }

    /// Notes that what the turn has of the page is no longer good: it may be
    /// another page, or a program looked at it and the turn did not see that.
    pub fn left(&self, target: Target) {
        let mut state = self.state();
        if target == Target::Default {
            state.form = None;
        }
        state.browsers.entry(target).or_default().leave();
    }

    /// [`Focus::settle`] for the action `kind` in the browser `target`.
    pub(super) fn settle_browser(
        &self,
        target: Target,
        kind: &str,
        cursor: i64,
        epoch: i64,
        version: Option<(i64, u64)>,
        outcome: &mut Result<ToolOutput, Fault>,
    ) {
        let mut state = self.state();
        if target == Target::Default {
            let browser = state.browsers.entry(target).or_default();
            // A later part shows only its own refs: those of before stay as
            // good or as old as they were.
            let snapshot = kind == "snapshot" || (kind == SNAPSHOT_REST && browser.refs == version);
            if snapshot && succeeded(outcome) {
                // Dispatching a snapshot advances the profile revision by
                // one. Never sample it here: a later turn may already have
                // replaced the refs while this result was being logged.
                browser.refs = version.map(following);
            }
            if kind == "snapshot" && succeeded(outcome) {
                if let Ok(output) = outcome {
                    match FormReview::extract(&mut output.text) {
                        Ok(review) => state.form = review.map(|form| (epoch, form)),
                        Err(fault) => {
                            state.form = None;
                            *outcome = Err(fault);
                        }
                    }
                }
            } else if !succeeded(outcome) || !matches!(kind, "read" | "screenshot" | "tabs") {
                state.form = None;
            }
        }
        state.settle_browser(target, kind, cursor, outcome);
    }

    /// The bytes, as captured, of the last image the turn received, which
    /// the call at `cursor` captured. `Conflict` for any other cursor: that
    /// image was replaced, or this turn never got it.
    pub fn screenshot(&self, cursor: i64) -> Result<Vec<u8>, Fault> {
        let state = self.state();
        let image = state
            .image
            .as_ref()
            .filter(|image| image.cursor == cursor)
            .ok_or(Fault::Conflict)?;
        STANDARD.decode(&image.data).map_err(|_| Fault::Unavailable)
    }
}

impl State {
    fn refuse(&self, node: i64, action: &Action, now: Instant) -> Option<String> {
        let Action::Input { action, window } = action else {
            return None;
        };
        let screen = self.screens.get(&node);
        let Some(window) = *window else {
            let screen = screen?;
            if screen.desktop.is_some_and(|at| fresh(at, now)) {
                return None;
            }
            let mut why = format!(
                "{REFUSED} An input without pid and window_id goes to whatever is in front on \
                 the desktop, which may have changed."
            );
            if let Some(working) = screen.working {
                let _ = write!(
                    why,
                    " This turn worked in {}: look at it with get_window_state and bind the \
                     input to it. Only if you mean the desktop, take a new screenshot first.",
                    named(node, working)
                );
            } else {
                why.push_str(
                    " Bind the input to its window after get_window_state, or take a new \
                     screenshot before each desktop input.",
                );
            }
            return Some(why);
        };
        let shows = |seen: Option<(Window, Instant)>| {
            seen.is_some_and(|(shown, at)| shown == window && fresh(at, now))
        };
        if !shows(screen.and_then(|screen| screen.window)) {
            let mut why =
                format!("{REFUSED} Look at this window with get_window_state right before.");
            if let Some(working) = screen.and_then(|screen| screen.working)
                && working != window
            {
                let _ = write!(why, " This turn worked in {}.", named(node, working));
            }
            return Some(why);
        }
        let pointer = matches!(action["type"].as_str(), Some("click" | "scroll"));
        if pointer && !shows(screen.and_then(|screen| screen.image)) {
            return Some(format!(
                "{REFUSED} x and y are pixels of this window's own image since the last input: \
                 take get_window_state with its image first."
            ));
        }
        None
    }

    fn settle(
        &mut self,
        node: i64,
        action: &Action,
        cursor: i64,
        outcome: &mut Result<ToolOutput, Fault>,
        now: Instant,
    ) {
        let done = succeeded(outcome);
        // Also after a failure: what follows is no first action any more.
        let screen = self.screens.entry(node).or_default();
        let note = match action {
            Action::Observe(Observation::Screenshot) => {
                screen.desktop = done.then_some(now);
                if done {
                    screen.image = None;
                }
                screen.working.map(|working| {
                    format!(
                        "This turn worked in {}. To go on there, use get_window_state and inputs \
                         with that pid and window_id, whatever is in front on the desktop.",
                        named(node, working)
                    )
                })
            }
            Action::Observe(Observation::ListWindows { .. }) => screen.working.map(|working| {
                format!(
                    "This turn worked in {}. If it is still there, go on in it with \
                     get_window_state instead of opening another one.",
                    named(node, working)
                )
            }),
            Action::Observe(Observation::WindowState { window, screenshot }) if done => {
                screen.window = Some((*window, now));
                screen.desktop = None;
                if *screenshot {
                    screen.image = Some((*window, now));
                }
                if !screen.acted {
                    screen.working = Some(*window);
                }
                None
            }
            Action::Observe(Observation::Zoom { .. }) if done => None,
            Action::Observe(
                Observation::WindowState { window, .. } | Observation::Zoom { window, .. },
            ) => {
                screen.lose(*window);
                screen.working.map(|working| {
                    format!(
                        "This turn worked in {}. Use list_windows to find it again before you \
                         open anything new.",
                        named(node, working)
                    )
                })
            }
            Action::Input { window: None, .. } => {
                screen.desktop = None;
                None
            }
            Action::Input {
                window: Some(window),
                ..
            } => {
                screen.desktop = None;
                screen.image = None;
                if done {
                    screen.window = Some((*window, now));
                    screen.working = Some(*window);
                    screen.acted = true;
                    None
                } else {
                    screen.lose(*window);
                    Some(
                        "The input was not tried anywhere else. Look at the window again with \
                         get_window_state, or find it with list_windows, before the next input; \
                         do not open it anew or send the input to the desktop instead."
                            .to_owned(),
                    )
                }
            }
        };
        if let Ok(output) = outcome {
            if let Some(note) = note {
                remind(&mut output.text, &note);
            }
            if let Action::Observe(observation) = action {
                self.keep(output, cursor, || Source::Screen(node, observation.clone()));
            }
        }
    }

    fn refuse_browser(
        &self,
        target: Target,
        relies: Relies,
        version: Option<(i64, u64)>,
        revision: u64,
    ) -> Option<String> {
        let browser = self.browsers.get(&target);
        match relies {
            Relies::Nothing => None,
            Relies::Refs => {
                let stale = browser.is_some_and(|browser| browser.moved)
                    || (version.is_some() && browser.and_then(|browser| browser.refs) != version);
                stale.then(|| {
                    format!(
                        "{REFUSED} Your refs may be from before the page changed: take a \
                         snapshot without offset and use its refs."
                    )
                })
            }
            Relies::Picture => {
                let picture = browser.and_then(|browser| browser.picture.as_ref());
                (picture != Some(&Picture { version, revision })).then(|| {
                    format!(
                        "{REFUSED} x and y are pixels of a screenshot of the page as it is now: \
                         take a screenshot and click at what it shows, or use a ref."
                    )
                })
            }
        }
    }

    fn settle_browser(
        &mut self,
        target: Target,
        kind: &str,
        cursor: i64,
        outcome: &mut Result<ToolOutput, Fault>,
    ) {
        let done = succeeded(outcome);
        let browser = self.browsers.entry(target).or_default();
        if matches!(outcome, Err(Fault::Conflict)) {
            // Nothing was sent, but the user may have changed the page.
            browser.lost = true;
            browser.leave();
            return;
        }
        let looks = matches!(
            kind,
            "snapshot" | SNAPSHOT_REST | "read" | "screenshot" | "tabs"
        );
        let acts = matches!(
            kind,
            "click"
                | "hover"
                | "check"
                | "uncheck"
                | "select"
                | "fill"
                | "type"
                | "press"
                | "click_at"
                | "scroll"
                | "wait"
        );
        let mut note = None;
        if looks {
            if done && std::mem::take(&mut browser.lost) {
                note = browser.tab.map(|tab| {
                    format!(
                        "The user may have changed the page. The tab this turn worked in was \
                         previously at index {}; check tabs and match your task before you \
                         switch, instead of starting over.",
                        tab.index
                    )
                });
            }
            if done && kind == "snapshot" {
                browser.moved = false;
            }
            if kind == "screenshot" {
                browser.picture = None;
            }
            if done
                && kind == "snapshot"
                && let Ok(output) = outcome
            {
                browser.place = shown(&output.text).map(|url| Place::new(None, url));
            }
        } else {
            browser.picture = None;
            let (tab, place) = outcome
                .as_ref()
                .ok()
                .and_then(|output| landed(&output.text))
                .unwrap_or_default();
            if done {
                browser.place = place;
            }
            if acts {
                browser.tab = tab.or(browser.tab);
                // What a wait did not see happen has not changed the page.
                if !done && kind != "wait" {
                    browser.moved = true;
                    note = browser.tab.map(|tab| {
                        format!(
                            "Take a new snapshot before you act again. The tab this turn worked \
                             in was previously at index {}; check tabs and match your task before \
                             you switch or open the page again.",
                            tab.index
                        )
                    });
                }
            } else {
                // Moved to another page or tab, perhaps even when it failed.
                browser.moved = true;
                if done {
                    browser.lost = false;
                    browser.tab = tab;
                }
            }
        }
        let tab = browser.tab.map(|tab| tab.id);
        if let Ok(output) = outcome {
            if let Some(note) = note {
                remind(&mut output.text, &note);
            }
            self.keep(output, cursor, || Source::Browser(target, tab));
        }
    }

    /// Keeps the image of `output`, which only a successful capture has, as
    /// the last one under `cursor` and tells the turn how to send it. One
    /// that is, byte for byte, the last one already and shows the same
    /// `source` is taken out instead, and the last one keeps its cursor.
    fn keep(&mut self, output: &mut ToolOutput, cursor: i64, source: impl FnOnce() -> Source) {
        if !output.observation {
            return;
        }
        let Some(image) = output.images.first() else {
            return;
        };
        let source = source();
        let mime = image.mime;
        let note = if let Some(last) = &self.image
            && last.source == source
            && last.data == image.data
        {
            output.images.clear();
            format!("{UNCHANGED} {}", sending(last.cursor, mime))
        } else {
            self.image = Some(Image {
                source,
                cursor,
                data: image.data.clone(),
            });
            sending(cursor, mime)
        };
        remind(&mut output.text, &note);
    }
}

impl Browser {
    /// The page may be another one: nothing seen of it before counts.
    fn leave(&mut self) {
        self.moved = true;
        self.picture = None;
    }
}

impl Screen {
    /// Forgets the looks at `window`.
    fn lose(&mut self, window: Window) {
        self.window.take_if(|(seen, _)| *seen == window);
        self.image.take_if(|(seen, _)| *seen == window);
    }
}

fn fresh(at: Instant, now: Instant) -> bool {
    now.saturating_duration_since(at) <= FRESH
}

/// Whether the node carried the action out.
fn succeeded(outcome: &Result<ToolOutput, Fault>) -> bool {
    matches!(outcome, Ok(output) if !output.text.starts_with("error: "))
}

fn named(node: i64, window: Window) -> String {
    format!(
        "the window with pid {} and window_id {} on node {node}",
        window.pid, window.id
    )
}

/// Adds the engine's own `note` after the node's `text`.
pub fn remind(text: &mut String, note: &str) {
    text.push_str("\n\n[Croffle] ");
    text.push_str(note);
}

/// The version of a protected profile after one more dispatch.
fn following((epoch, revision): (i64, u64)) -> (i64, u64) {
    (epoch, revision.wrapping_add(1))
}

/// How the turn shows the image captured at `cursor` in its chat or sends it
/// to a channel.
fn sending(cursor: i64, mime: &str) -> String {
    let (format, end) = if mime == "image/jpeg" {
        ("JPEG", "jpg")
    } else {
        ("PNG", "png")
    };
    format!(
        "This image is screenshot {cursor} ({format}). Only if the user asks to see it or have \
         it sent, do so with one call, in this turn and before you take another image: in an \
         app chat /images {{\"images\":[{{\"screenshot\":{cursor}}}]}}; for Discord or Slack, \
         give /discord or /slack upload the file {{\"name\":\"screen.{end}\",\
         \"screenshot\":{cursor}}}."
    )
}

/// The tab and the page a browser action's answer names. Of the tab only its
/// numbers are read and of the page a hash is taken: the answer is page data.
fn landed(text: &str) -> Option<(Option<Tab>, Option<Place>)> {
    #[derive(Deserialize)]
    struct Landed {
        tab: Option<String>,
        index: Option<u32>,
        url: Option<String>,
    }
    let landed: Landed = serde_json::from_str(text).ok()?;
    let tab = landed.tab.zip(landed.index).and_then(|(id, index)| {
        let id = id.strip_prefix('t')?.parse().ok()?;
        Some(Tab { id, index })
    });
    let place = landed.url.map(|url| Place::new(tab, &url));
    Some((tab, place))
}

/// The page's address in a snapshot, on its first line after those with the
/// origin and targets of a secure form, which [`FormReview::extract`] wrote.
fn shown(snapshot: &str) -> Option<&str> {
    snapshot
        .lines()
        .find(|line| !line.starts_with("Secure f"))?
        .strip_prefix("url: ")
}

/// The origin of the page a snapshot shows, not of a frame in it.
pub fn site(snapshot: &str) -> Option<String> {
    let url = Url::parse(shown(snapshot)?).ok()?;
    Some(url.origin().ascii_serialization())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::nodes;
    use crate::nodes::observe::classify;

    const LOOK: &str = r#"{"type":"get_window_state","pid":4,"window_id":7}"#;
    const TREE: &str = r#"{"type":"get_window_state","pid":4,"window_id":7,"screenshot":false}"#;
    const OTHER: &str = r#"{"type":"get_window_state","pid":4,"window_id":8}"#;
    const SHOT: &str = r#"{"type":"screenshot"}"#;
    const LIST: &str = r#"{"type":"list_windows"}"#;
    const TYPE: &str = r#"{"type":"type","pid":4,"window_id":7,"text":"hi"}"#;
    const CLICK: &str = r#"{"type":"click","pid":4,"window_id":7,"x":1,"y":2}"#;
    const PLAIN: &str = r#"{"type":"hotkey","keys":["cmd","t"]}"#;

    /// A turn's state with a clock the test moves.
    struct Turn {
        state: State,
        now: Instant,
        /// Of the last call; each has its own.
        cursor: i64,
    }

    impl Turn {
        fn new() -> Self {
            Self {
                state: State::default(),
                now: Instant::now(),
                cursor: 0,
            }
        }

        fn refuses(&self, node: i64, action: &str) -> bool {
            let action = classify(action).expect("action");
            self.state.refuse(node, &action, self.now).is_some()
        }

        /// Notes that `action` ran on `node` and answered `text`, with the
        /// image `data` if any.
        fn ran(&mut self, node: i64, action: &str, text: &str, data: Option<&str>) -> ToolOutput {
            let action = classify(action).expect("action");
            let mut outcome = Ok(output(text, data));
            self.cursor += 1;
            self.state
                .settle(node, &action, self.cursor, &mut outcome, self.now);
            outcome.expect("output")
        }

        fn browsed(&mut self, kind: &str, text: &str) -> ToolOutput {
            let mut outcome = Ok(output(text, None));
            self.cursor += 1;
            self.state
                .settle_browser(Target::Default, kind, self.cursor, &mut outcome);
            outcome.expect("output")
        }

        fn refuses_browser(&self, relies: Relies) -> bool {
            self.state
                .refuse_browser(Target::Default, relies, None, 0)
                .is_some()
        }
    }

    fn output(text: &str, data: Option<&str>) -> ToolOutput {
        ToolOutput {
            text: text.to_owned(),
            images: data
                .map(|data| nodes::Image {
                    mime: "image/png",
                    data: data.to_owned(),
                })
                .into_iter()
                .collect(),
            observation: true,
        }
    }

    #[test]
    fn a_window_input_needs_a_fresh_look_at_that_window_on_that_node() {
        let mut turn = Turn::new();
        assert!(turn.refuses(1, TYPE), "never looked at");
        turn.ran(1, TREE, "tree", None);
        assert!(!turn.refuses(1, TYPE));
        assert!(turn.refuses(2, TYPE), "another node");
        assert!(turn.refuses(1, CLICK), "a tree alone has no pixels");

        // Its inputs that work keep the look alive, silence does not.
        turn.now += FRESH;
        assert!(!turn.refuses(1, TYPE));
        turn.ran(1, TYPE, "ok", None);
        turn.now += FRESH;
        assert!(!turn.refuses(1, TYPE));
        turn.now += Duration::from_secs(1);
        assert!(turn.refuses(1, TYPE));

        // Another window looked at since.
        turn.ran(1, LOOK, "tree", Some("a"));
        assert!(!turn.refuses(1, CLICK));
        turn.ran(1, OTHER, "tree", Some("b"));
        assert!(turn.refuses(1, TYPE) && turn.refuses(1, CLICK));
    }

    #[test]
    fn a_pointer_needs_the_latest_image_to_be_its_windows() {
        let mut turn = Turn::new();
        turn.ran(1, LOOK, "tree", Some("a"));
        turn.ran(1, SHOT, "{}", Some("b"));
        assert!(turn.refuses(1, CLICK), "the desktop's pixels came later");
        assert!(!turn.refuses(1, TYPE), "typing takes no pixels");
        turn.ran(1, TREE, "tree", None);
        assert!(turn.refuses(1, CLICK));

        // A new tree keeps the window known, but its image grows old.
        turn.ran(1, LOOK, "tree", Some("a"));
        turn.now += FRESH;
        turn.ran(1, TREE, "tree", None);
        assert!(!turn.refuses(1, CLICK));
        turn.now += Duration::from_secs(1);
        assert!(!turn.refuses(1, TYPE));
        assert!(turn.refuses(1, CLICK));

        // Any input may have changed what the image shows.
        for input in [CLICK, TYPE] {
            turn.ran(1, LOOK, "tree", Some("a"));
            assert!(!turn.refuses(1, CLICK));
            turn.ran(1, input, "ok", None);
            assert!(turn.refuses(1, CLICK), "{input}");
            assert!(!turn.refuses(1, TYPE), "{input}");
        }
    }

    #[test]
    fn a_desktop_input_needs_its_own_screenshot_after_the_first_action() {
        let mut turn = Turn::new();
        assert!(!turn.refuses(1, PLAIN), "the turn's first action");
        turn.ran(1, PLAIN, "ok", None);
        assert!(turn.refuses(1, PLAIN), "not a second time");
        turn.ran(2, SHOT, "error: no display", None);
        assert!(turn.refuses(2, PLAIN), "a failed look is none");

        turn.ran(1, SHOT, "{}", Some("a"));
        assert!(!turn.refuses(1, PLAIN));
        turn.ran(1, PLAIN, "ok", None);
        assert!(turn.refuses(1, PLAIN), "one look, one input");
        assert!(!turn.refuses(3, PLAIN), "screens are apart");

        turn.ran(1, SHOT, "{}", Some("a"));
        turn.now += FRESH + Duration::from_secs(1);
        assert!(turn.refuses(1, PLAIN), "too long ago");
    }

    #[test]
    fn a_lost_window_never_turns_into_a_desktop_input() {
        let mut turn = Turn::new();
        turn.ran(1, SHOT, "{}", Some("a"));
        turn.ran(1, LOOK, "tree", Some("b"));
        assert!(turn.refuses(1, PLAIN), "the turn works in a window now");

        let answer = turn.ran(1, TYPE, "error: action failed", None);
        assert!(
            answer
                .text
                .starts_with("error: action failed\n\n[Croffle] ")
        );
        assert!(turn.refuses(1, TYPE) && turn.refuses(1, CLICK) && turn.refuses(1, PLAIN));

        // A fault, such as a node that went offline, does the same.
        turn.ran(1, LOOK, "tree", Some("c"));
        let input = classify(TYPE).expect("action");
        let mut outcome = Err(Fault::Unavailable);
        turn.state.settle(1, &input, 9, &mut outcome, turn.now);
        assert!(turn.refuses(1, TYPE) && turn.refuses(1, PLAIN));

        // Meaning the desktop takes a screenshot of it.
        turn.ran(1, SHOT, "{}", Some("d"));
        assert!(!turn.refuses(1, PLAIN));
    }

    #[test]
    fn the_working_window_is_named_again_with_later_looks_elsewhere() {
        let mut turn = Turn::new();
        assert_eq!(turn.ran(1, LIST, "[]", None).text, "[]");
        assert_eq!(turn.ran(1, SHOT, "{}", None).text, "{}");
        turn.ran(1, LOOK, "tree", Some("a"));
        turn.ran(1, TYPE, "ok", None);
        // Only looked at: the turn still works in the first one.
        turn.ran(1, OTHER, "tree", Some("b"));
        turn.ran(1, TYPE, "error: action failed", None);
        for look in [LIST, SHOT] {
            let text = turn.ran(1, look, "[]", None).text;
            assert!(text.contains("pid 4 and window_id 7 on node 1"), "{text}");
            assert!(turn.refuses(1, TYPE), "{look} is no look at the window");
        }
    }

    #[test]
    fn only_the_same_image_of_the_same_thing_in_a_row_is_left_out() {
        let mut turn = Turn::new();
        assert!(!turn.ran(1, LOOK, "one", Some("a")).images.is_empty());
        let again = turn.ran(1, LOOK, "two", Some("a"));
        assert!(again.images.is_empty() && again.observation);
        assert!(
            again
                .text
                .starts_with(&format!("two\n\n[Croffle] {UNCHANGED}"))
        );
        assert!(!turn.refuses(1, CLICK), "the turn has these pixels");

        // Other pixels, another window, another node, another crop.
        assert!(!turn.ran(1, LOOK, "", Some("b")).images.is_empty());
        assert!(!turn.ran(1, OTHER, "", Some("b")).images.is_empty());
        assert!(!turn.ran(2, OTHER, "", Some("b")).images.is_empty());
        let zoom = |x2: u32| {
            format!(r#"{{"type":"zoom","pid":4,"window_id":8,"x1":0,"y1":0,"x2":{x2},"y2":9}}"#)
        };
        assert!(!turn.ran(2, &zoom(9), "", Some("b")).images.is_empty());
        assert!(!turn.ran(2, &zoom(8), "", Some("b")).images.is_empty());
        // Seen before, but another image came since.
        assert!(!turn.ran(1, LOOK, "", Some("b")).images.is_empty());

        // Answers without an image do not come between.
        turn.ran(1, TYPE, "ok", None);
        turn.ran(1, TREE, "tree", None);
        assert!(turn.ran(1, LOOK, "", Some("b")).images.is_empty());
    }

    #[test]
    fn a_browser_screenshot_is_left_out_only_for_its_own_tab() {
        let mut turn = Turn::new();
        let shot = |turn: &mut Turn, target| {
            let mut outcome = Ok(output("{}", Some("a")));
            turn.cursor += 1;
            turn.state
                .settle_browser(target, "screenshot", turn.cursor, &mut outcome);
            !outcome.expect("output").images.is_empty()
        };
        assert!(shot(&mut turn, Target::Default));
        assert!(!shot(&mut turn, Target::Default));
        let landed = json!({ "ok": true, "tab": "t2", "index": 1 }).to_string();
        turn.browsed("tab", &landed);
        assert!(shot(&mut turn, Target::Default));
        assert!(!shot(&mut turn, Target::Default));
        // The same picture from a node's browser is another browser's.
        assert!(shot(&mut turn, Target::Node(1)));
        assert!(!shot(&mut turn, Target::Node(1)));
    }

    /// The node's answer to `action` with the image `bytes`, as call `cursor`.
    fn captured(
        focus: &Focus,
        action: &str,
        cursor: i64,
        mime: &'static str,
        bytes: &[u8],
    ) -> ToolOutput {
        let action = classify(action).expect("action");
        let mut outcome = Ok(output("{}", Some(&STANDARD.encode(bytes))));
        if let Ok(output) = &mut outcome {
            for image in &mut output.images {
                image.mime = mime;
            }
        }
        focus.settle(1, &action, cursor, &mut outcome);
        outcome.expect("output")
    }

    /// The upload file an answer names, as the JSON the turn would send.
    fn offered(output: &ToolOutput) -> serde_json::Value {
        let (_, note) = output.text.rsplit_once("the file ").expect("an offer");
        let end = note.find('}').expect("an object");
        serde_json::from_str(&note[..=end]).expect("JSON")
    }

    /// The `/images` request an answer names, as the JSON the turn would send.
    fn shows(output: &ToolOutput) -> serde_json::Value {
        let (_, note) = output.text.rsplit_once("/images ").expect("an offer");
        let (request, _) = note.split_once(';').expect("its end");
        serde_json::from_str(request).expect("JSON")
    }

    #[test]
    fn only_the_last_image_of_its_own_turn_can_be_sent_as_captured() {
        const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\xff";
        const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 0x00, 0xff, 0xd9];
        let focus = Focus::default();
        assert_eq!(focus.screenshot(0), Err(Fault::Conflict));

        let desktop = captured(&focus, SHOT, 40, "image/png", PNG);
        assert!(desktop.text.starts_with("{}\n\n[Croffle] "));
        assert_eq!(
            offered(&desktop),
            json!({ "name": "screen.png", "screenshot": 40 })
        );
        assert_eq!(focus.screenshot(40).as_deref(), Ok(PNG));
        assert_eq!(focus.screenshot(40).as_deref(), Ok(PNG), "again");
        assert_eq!(focus.screenshot(41), Err(Fault::Conflict));
        assert_eq!(Focus::default().screenshot(40), Err(Fault::Conflict));

        // Answers without an image, failed ones included, replace nothing.
        let look = classify(LOOK).expect("action");
        for mut outcome in [
            Ok(output("error: gone", None)),
            Err(Fault::Unavailable),
            Ok(output("tree", None)),
        ] {
            focus.settle(1, &look, 50, &mut outcome);
            assert_eq!(focus.screenshot(50), Err(Fault::Conflict));
            assert_eq!(focus.screenshot(40).as_deref(), Ok(PNG));
        }

        // Another capture does, one of a browser too.
        let window = captured(&focus, LOOK, 60, "image/jpeg", JPEG);
        assert_eq!(
            offered(&window),
            json!({ "name": "screen.jpg", "screenshot": 60 })
        );
        assert_eq!(focus.screenshot(40), Err(Fault::Conflict));
        assert_eq!(focus.screenshot(60).as_deref(), Ok(JPEG));
        let mut outcome = Ok(output("{}", Some(&STANDARD.encode(PNG))));
        focus.settle_browser(Target::Default, "screenshot", 70, 0, None, &mut outcome);
        assert_eq!(
            offered(&outcome.expect("output")),
            json!({ "name": "screen.png", "screenshot": 70 })
        );
        assert_eq!(focus.screenshot(60), Err(Fault::Conflict));
        assert_eq!(focus.screenshot(70).as_deref(), Ok(PNG));
    }

    #[test]
    fn private_answer_photos_never_replace_or_reuse_a_capture() {
        let focus = Focus::default();
        captured(&focus, SHOT, 40, "image/png", b"capture");
        let mut photos = output("answer", Some(&STANDARD.encode(b"capture")));
        photos.observation = false;
        let original = photos.clone();
        // Even identical bytes must not be dropped as an unchanged screenshot.
        focus
            .state()
            .keep(&mut photos, 50, || panic!("not a capture source"));
        assert_eq!(photos, original);
        assert_eq!(focus.screenshot(50), Err(Fault::Conflict));
        assert_eq!(focus.screenshot(40).as_deref(), Ok(&b"capture"[..]));
    }

    #[test]
    fn an_image_left_out_as_identical_keeps_the_first_cursor() {
        let focus = Focus::default();
        captured(&focus, SHOT, 40, "image/png", b"same");
        let again = captured(&focus, SHOT, 50, "image/png", b"same");
        assert!(again.images.is_empty() && again.text.contains(UNCHANGED));
        assert_eq!(offered(&again)["screenshot"], 40);
        assert_eq!(shows(&again), json!({ "images": [{ "screenshot": 40 }] }));
        assert_eq!(focus.screenshot(40).as_deref(), Ok(&b"same"[..]));
        assert_eq!(focus.screenshot(50), Err(Fault::Conflict));

        // The same picture of something else is a new one.
        let window = captured(&focus, LOOK, 60, "image/png", b"same");
        assert!(!window.images.is_empty());
        assert_eq!(offered(&window)["screenshot"], 60);
        assert_eq!(focus.screenshot(40), Err(Fault::Conflict));
    }

    #[test]
    fn a_snapshot_holds_for_its_own_browser_alone() {
        let mut turn = Turn::new();
        turn.browsed("open", "done");
        let refuses = |turn: &Turn, target| {
            let refused = turn.state.refuse_browser(target, Relies::Refs, None, 0);
            refused.is_some()
        };
        let mut outcome = Ok(output("@e1", None));
        turn.state
            .settle_browser(Target::Node(1), "snapshot", 9, &mut outcome);
        assert!(refuses(&turn, Target::Default));
        assert!(!refuses(&turn, Target::Node(1)));
        turn.browsed("snapshot", "@e1");
        assert!(!refuses(&turn, Target::Default));
    }

    #[test]
    fn a_request_uses_one_turns_single_default_snapshot_and_one_form() {
        let focus = Focus::default();
        let site = "https://example.com";
        let binding = "a".repeat(32);
        let header = format!(
            "Croffle-private-form/1 {}",
            json!({
                "origin":site, "binding":binding, "targets":[
                    {"form":0, "target":"account", "type":"text"},
                    {"form":1, "target":"pw", "type":"password"}
                ]
            })
        );
        let snapshot = |target, text: &str| {
            let mut result = Ok(output(text, None));
            focus.settle_browser(target, "snapshot", 1, 3, None, &mut result);
            result.expect("snapshot").text
        };
        let take = || focus.take_form(site, [("pw", "password")], 3);
        let text = format!("{header}\nurl: {site}");
        snapshot(Target::Node(1), &text);
        assert!(matches!(take(), Err(Fault::Conflict)));
        snapshot(Target::Default, &format!("url: {site}\n{header}"));
        assert!(matches!(take(), Err(Fault::Conflict)));
        // A page decides what a later part of its text starts with, and what
        // the engine reads by itself is no snapshot the turn asked for.
        let mut rest = Ok(output(&text, None));
        focus.settle_browser(Target::Default, SNAPSHOT_REST, 1, 3, None, &mut rest);
        assert_eq!(rest.expect("the rest").text, text);
        assert!(matches!(take(), Err(Fault::Conflict)));
        snapshot(Target::Default, &text);
        focus.observed(Target::Default, None, 0, &text, false);
        assert!(matches!(take(), Err(Fault::Conflict)));
        let shown = snapshot(Target::Default, &text);
        assert!(shown.starts_with("Secure form targets: ") && !shown.contains(&binding));
        assert!(matches!(
            focus.take_form(site, [("account", "text"), ("pw", "password")], 3),
            Err(Fault::Conflict)
        ));
        snapshot(Target::Default, &text);
        assert!(matches!(
            focus.take_form("https://other.example", [("pw", "password")], 3),
            Err(Fault::Conflict)
        ));
        snapshot(Target::Default, &text);
        assert!(matches!(
            focus.take_form(site, [("pw", "password")], 4),
            Err(Fault::Conflict)
        ));
        snapshot(Target::Default, &text);
        focus.settle_browser(
            Target::Default,
            "fill",
            2,
            3,
            None,
            &mut Ok(output("done", None)),
        );
        assert!(matches!(take(), Err(Fault::Conflict)));
        snapshot(Target::Default, &text);
        let bound = take().expect("bound password");
        assert_eq!(bound.binding, binding);
        assert!(bound.compatible && bound.direct.is_empty());
        assert!(matches!(take(), Err(Fault::Conflict)));
    }

    #[test]
    fn secure_fill_uses_only_reviewed_targets_in_request_order() {
        let site = "https://example.com";
        let header = json!({
            "origin":site, "binding":"private", "targets":[
                {"form":0,"target":"user","type":"text"}
            ], "direct":[
                {"target":"@fill:1","type":"email","name":"user"},
                {"target":"@fill:2","type":"textarea"},
                {"target":"@fill:3","type":"password"}
            ]
        });
        let review = || {
            let mut text = format!("Croffle-private-form/1 {header}\nurl: {site}");
            let review = FormReview::extract(&mut text)
                .expect("snapshot")
                .expect("review");
            assert!(text.starts_with("Secure form targets: "));
            assert!(text.contains("\nSecure fill targets: "));
            assert!(!text.contains("private"));
            review
        };
        for targets in [
            [("user", "text"), ("@fill:3", "password")],
            [("@fill:1", "email"), ("user", "text")],
            [("@fill:3", "password"), ("@fill:3", "password")],
            [("@fill:1", "email"), ("@fill:4", "password")],
        ] {
            assert!(matches!(review().bind(targets), Err(Fault::Conflict)));
        }
        let bound = review()
            .bind([("@fill:3", "password"), ("@fill:1", "text")])
            .expect("two inputs");
        assert!(bound.compatible && bound.password_safe);
        assert_eq!(bound.direct[0].r#type, "password");
        assert_eq!(bound.direct[1].name.as_deref(), Some("user"));
        let bound = review().bind([("@fill:2", "password")]).expect("manual");
        assert!(!bound.compatible && !bound.password_safe);
        assert_eq!(bound.direct[0].r#type, "textarea");
        assert!(bound.direct[0].name.is_none());
    }

    #[test]
    fn a_sign_in_reads_the_roles_of_the_snapshot_the_next_request_uses() {
        let focus = Focus::default();
        let site = "https://example.com";
        for submit in [None, Some(true)] {
            let mut header = json!({"origin":site, "binding":"private", "targets":[], "direct":[
                {"target":"@fill:1", "type":"password", "role":"password"},
                {"target":"@fill:2", "type":"text"}
            ]});
            if let Some(submit) = submit {
                header["submit"] = submit.into();
            }
            let text = format!("Croffle-private-form/1 {header}\nurl: {site}");
            let mut result = Ok(output(&text, None));
            focus.settle_browser(Target::Default, "snapshot", 1, 3, None, &mut result);
            let shown = result.expect("snapshot").text;
            assert!(shown.contains(r#""role":"password""#) && !shown.contains("submit"));
            let read = |origin: &str, direct: &[DirectTarget], submits| {
                assert_eq!(origin, site);
                let roles: Vec<_> = direct.iter().map(|input| input.role).collect();
                assert_eq!(roles, [Some(Role::Password), None]);
                submits
            };
            assert_eq!(focus.direct_inputs(4, read), None);
            assert_eq!(focus.direct_inputs(3, read), Some(submit.is_some()));
            let form = || focus.take_form(site, [("@fill:1", "password")], 3);
            assert!(form().is_ok() && form().is_err());
            assert_eq!(focus.direct_inputs(3, read), None);
        }
    }

    #[test]
    fn fields_in_a_frame_are_bound_to_its_origin_and_the_snapshot_names_it() {
        let focus = Focus::default();
        let (page, frame) = ("https://www.example.com", "https://signin.example.net");
        let snapshot = |origin: &str| {
            let header = json!({"origin":origin, "binding":"private", "targets":[], "direct":[
                {"target":"@fill:1", "type":"password", "role":"password"}
            ], "submit":true});
            let text = format!("Croffle-private-form/1 {header}\nurl: {page}/account\n\n@e1");
            let mut result = Ok(output(&text, None));
            focus.settle_browser(Target::Default, "snapshot", 1, 3, None, &mut result);
            result.map(|output| output.text)
        };
        let form = |origin| focus.take_form(origin, [("@fill:1", "password")], 3);

        let shown = snapshot(frame).expect("snapshot");
        assert!(shown.starts_with(&format!(
            "Secure fill origin: {frame}\nSecure fill targets: "
        )));
        assert_eq!(site(&shown).as_deref(), Some(page));
        assert!(matches!(form(page), Err(Fault::Conflict)));
        snapshot(frame).expect("snapshot");
        assert!(form(frame).is_ok());

        let shown = snapshot(page).expect("snapshot");
        assert!(shown.starts_with("Secure fill targets: "), "{shown}");
        assert!(form(page).is_ok());
        for odd in ["https://a.example\nurl: x", "http://a.example", ""] {
            assert_eq!(snapshot(odd), Err(Fault::Unavailable), "{odd}");
            assert!(form(odd).is_err());
        }
    }

    #[test]
    fn a_frame_and_the_page_around_it_have_the_same_scheme() {
        for (page, frame, bound) in [
            ("http://www.example.com", "http://signin.example.net", true),
            (
                "https://www.example.com",
                "http://signin.example.net",
                false,
            ),
            (
                "http://www.example.com",
                "https://signin.example.net",
                false,
            ),
            ("https://www.example.com", "http://www.example.com", false),
        ] {
            let focus = Focus::default();
            let header = json!({"origin":frame, "binding":"private", "targets":[], "direct":[
                {"target":"@fill:1", "type":"password", "role":"password"}
            ]});
            let text = format!("Croffle-private-form/1 {header}\nurl: {page}/account\n\n@e1");
            let mut result = Ok(output(&text, None));
            focus.settle_browser(Target::Default, "snapshot", 1, 3, None, &mut result);
            assert_eq!(result.is_ok(), bound, "{frame} in {page}");
            let form = focus.take_form(frame, [("@fill:1", "password")], 3);
            assert_eq!(form.is_ok(), bound, "{frame} in {page}");
        }
    }

    #[test]
    fn invalid_or_ambiguous_browser_metadata_cannot_authorize_a_fill() {
        let direct = json!({"target":"@fill:1","type":"text","name":"user"});
        let post = json!({"target":"user","type":"text","form":0});
        for (targets, direct) in [
            (json!([post, post]), json!([])),
            (
                json!([{"target":"@fill:1","type":"text","form":0}]),
                json!([]),
            ),
            (json!([]), json!([direct, direct])),
            (
                json!([]),
                json!([direct,{"target":"@fill:2","type":"text","name":"user"}]),
            ),
            (json!([]), json!([{"target":"user","type":"text"}])),
            (json!([]), json!([{"target":"@fill:01","type":"text"}])),
            (json!([]), json!([{"target":"@fill:33","type":"text"}])),
            (json!([]), json!([{"target":"@fill:1","type":"hidden"}])),
            (
                json!([]),
                json!([{"target":"@fill:1","type":"text","role":"admin"}]),
            ),
            (
                json!([]),
                json!([{"target":"@fill:1","type":"text","value":"private"}]),
            ),
        ] {
            let header = json!({
                "origin":"https://example.com", "binding":"private",
                "targets":targets, "direct":direct
            });
            let mut text = format!("Croffle-private-form/1 {header}\nurl: https://example.com");
            assert!(matches!(
                FormReview::extract(&mut text),
                Err(Fault::Unavailable)
            ));
        }
    }

    #[test]
    fn login_compatibility_uses_snapshot_types_not_target_names() {
        for (kind, input, compatible) in [
            ("password", "text", false),
            ("password", "email", false),
            ("text", "password", false),
            ("email", "search", false),
            ("text", "email", true),
            ("otp", "text", true),
            ("otp", "tel", true),
            ("otp", "number", true),
            ("otp", "url", false),
            ("otp", "email", false),
        ] {
            let review = FormReview {
                binding: "binding".into(),
                origin: "https://example.com".into(),
                targets: vec![FormTarget {
                    form: 0,
                    target: "password".into(),
                    r#type: input.into(),
                }],
                direct: vec![],
                submit: false,
            };
            let bound = review.bind([("password", kind)]).expect("bound");
            assert_eq!(bound.compatible, compatible, "{kind} to {input}");
        }
    }

    #[test]
    fn refs_of_an_earlier_page_need_a_new_snapshot() {
        let mut turn = Turn::new();
        assert!(!turn.refuses_browser(Relies::Refs), "nothing known yet");
        turn.browsed("open", "done");
        assert!(turn.refuses_browser(Relies::Refs));
        assert!(!turn.refuses_browser(Relies::Nothing));
        turn.browsed("snapshot", "error: no page");
        assert!(turn.refuses_browser(Relies::Refs));
        turn.browsed("snapshot", "@e1");
        assert!(!turn.refuses_browser(Relies::Refs));
        turn.browsed("wait", "error: timed out");
        assert!(!turn.refuses_browser(Relies::Refs), "nothing was done");
        for kind in ["click", "select", "type", "click_at"] {
            turn.browsed(kind, "error: action failed");
            assert!(turn.refuses_browser(Relies::Refs), "{kind}");
            turn.browsed("snapshot", "@e1");
        }
    }

    #[test]
    fn a_click_at_a_pixel_needs_a_picture_of_the_page_as_it_is() {
        const HERE: Target = Target::Default;
        let version = Some((3, 7));
        let focus = Focus::default();
        let refuses = |target, version, revision| {
            let refused = focus.refuse_browser(target, Relies::Picture, version, revision);
            refused.is_some()
        };
        let ran = |kind: &str, text: &str| {
            let mut outcome = Ok(output(text, None));
            focus.settle_browser(HERE, kind, 1, 3, None, &mut outcome);
        };
        let shot = |version| focus.pictured(HERE, version, 7);
        assert!(refuses(HERE, None, 7), "never seen");
        ran("snapshot", "@e1");
        assert!(refuses(HERE, None, 7), "refs are no pixels");
        shot(None);
        assert!(!refuses(HERE, None, 7));
        assert!(refuses(Target::Node(1), None, 7), "another browser");
        ran("read", "text");
        assert!(!refuses(HERE, None, 7), "reading moves nothing");
        for kind in ["scroll", "press", "click", "open", "tab", "click_at"] {
            shot(None);
            ran(kind, "{}");
            assert!(refuses(HERE, None, 7), "{kind}");
            ran("snapshot", "@e1");
            assert!(refuses(HERE, None, 7), "{kind}, and no picture since");
        }
        // The user, or another turn, acted since, in any profile. In a
        // protected one so did a lock.
        shot(None);
        assert!(refuses(HERE, None, 8));
        shot(version);
        assert!(!refuses(HERE, version, 7));
        assert!(refuses(HERE, Some((3, 8)), 8) && refuses(HERE, Some((4, 7)), 7));
        // Only an observation that found nothing changed keeps it.
        focus.observed(HERE, version, 7, "{}", true);
        assert!(refuses(HERE, version, 7) && !refuses(HERE, Some((3, 8)), 8));
        focus.observed(HERE, version, 7, "{}", false);
        assert!(refuses(HERE, Some((3, 8)), 8));
        shot(version);
        focus.unobserved(HERE, Fault::Conflict);
        assert!(refuses(HERE, version, 7));
        shot(None);
        ran("screenshot", "error: no page");
        assert!(refuses(HERE, None, 7));
    }

    /// A later part of a snapshot has refs of its own, and says nothing of
    /// those the turn got before.
    #[test]
    fn a_later_part_of_a_snapshot_revives_no_earlier_refs() {
        const HERE: Target = Target::Default;
        let focus = Focus::default();
        let refuses = |revision| {
            let version = Some((3, revision));
            let refused = focus.refuse_browser(HERE, Relies::Refs, version, revision);
            refused.is_some()
        };
        let ran = |kind: &str, revision| {
            let mut outcome = Ok(output("url: https://example.com/", None));
            let version = Some((3, revision));
            focus.settle_browser(HERE, kind, 1, 3, version, &mut outcome);
        };
        ran("snapshot", 1);
        ran(SNAPSHOT_REST, 2);
        assert!(!refuses(3), "nobody else came in between");
        // Another turn acts, which makes it 4.
        ran(SNAPSHOT_REST, 4);
        assert!(refuses(5));
        ran("snapshot", 5);
        assert!(!refuses(6));
        // The user had control.
        focus.unobserved(HERE, Fault::Conflict);
        ran(SNAPSHOT_REST, 6);
        assert!(refuses(7));
        let mut turn = Turn::new();
        turn.browsed("open", "done");
        turn.browsed(SNAPSHOT_REST, "@e900");
        assert!(turn.refuses_browser(Relies::Refs), "in any profile");
    }

    /// Only the changes are asked for when no other call came in between.
    #[test]
    fn what_the_engine_read_after_an_action_counts_as_a_snapshot() {
        const HERE: Target = Target::Default;
        let focus = Focus::default();
        let refuses = |revision| {
            let refused = focus.refuse_browser(HERE, Relies::Refs, Some((3, revision)), revision);
            refused.is_some()
        };
        let mut opened = Ok(output("{}", None));
        focus.settle_browser(HERE, "open", 1, 3, Some((3, 4)), &mut opened);
        assert!(refuses(5) && !focus.fresh(HERE, 5));
        focus.observed(HERE, Some((3, 5)), 5, "{}", false);
        assert!(!refuses(6) && focus.fresh(HERE, 6));
        assert!(refuses(7) && !focus.fresh(HERE, 7), "another turn acted");
        focus.unobserved(HERE, Fault::Unavailable);
        assert!(!refuses(6), "an older browser cannot answer at all");
        focus.unobserved(HERE, Fault::Conflict);
        assert!(refuses(6) && !focus.fresh(HERE, 6));

        // The rest of a snapshot shows the page only beside its start.
        focus.looked(HERE, 9, true);
        assert!(!focus.fresh(HERE, 10));
        let mut start = Ok(output("url: https://example.com/", None));
        focus.settle_browser(HERE, "snapshot", 1, 3, Some((3, 9)), &mut start);
        focus.looked(HERE, 9, false);
        focus.looked(HERE, 10, true);
        assert!(focus.fresh(HERE, 11));
        // Nor does a dialog in front of the page take away what was seen.
        focus.interrupted(HERE, 12);
        assert!(focus.fresh(HERE, 13) && refuses(13));
    }

    #[test]
    fn a_page_stays_the_same_until_its_tab_or_address_changes() {
        let mut turn = Turn::new();
        let state = |tab: &str, url: &str| {
            json!({ "ok": true, "tab": tab, "index": 0, "url": url }).to_string()
        };
        let place = |turn: &Turn| turn.state.browsers[&Target::Default].place;
        turn.browsed("screenshot", "{}");
        assert!(place(&turn).is_none());
        let targets = "Secure form targets: []\nurl: https://example.com/a?b#c\n\n@e1";
        turn.browsed("snapshot", targets);
        let mut known = place(&turn).expect("the snapshot names its page");
        assert!(known.stays(&state("t1", "https://example.com/a?b#d")));
        assert!(!known.stays(&state("t2", "https://example.com/a?b")), "tab");
        // An older browser service tells only the site after a secure fill.
        turn.browsed("snapshot", "url: https://example.com\n\nSecure fill");
        let mut site = place(&turn).expect("the snapshot names the site");
        assert!(site.stays(&state("t1", "https://example.com/login")));
        assert!(site.stays(&state("t1", "https://example.com/login")));
        assert!(!site.stays(&state("t1", "https://example.com/code")));
        turn.browsed("click", &state("t2", "https://example.com/a?b"));
        for (text, stays) in [
            (state("t2", "https://example.com/a?b"), true),
            (state("t2", "https://example.com/a?c"), false),
            ("done".to_owned(), false),
            (json!({ "ok": true }).to_string(), false),
        ] {
            let mut known = place(&turn).expect("the click names it too");
            assert_eq!(known.stays(&text), stays, "{text}");
        }
    }

    #[test]
    fn after_the_user_had_control_the_turn_is_led_back_to_its_tab() {
        let mut turn = Turn::new();
        turn.browsed("snapshot", "@e1");
        // Numbers alone are taken from an answer that holds page data.
        let landed = json!({
            "ok": true, "url": "https://example.com/", "title": "secret", "tab": "t9", "index": 3,
        });
        turn.browsed("click", &landed.to_string());
        let mut outcome = Err(Fault::Conflict);
        turn.state
            .settle_browser(Target::Default, "click", 9, &mut outcome);
        assert_eq!(outcome, Err(Fault::Conflict));
        assert!(turn.refuses_browser(Relies::Refs));

        let tabs = turn.browsed("tabs", "tabs").text;
        assert!(tabs.starts_with("tabs\n\n[Croffle] ") && tabs.contains("index 3"));
        assert!(!tabs.contains("secret"), "{tabs}");
        assert_eq!(turn.browsed("tabs", "tabs").text, "tabs", "said once");
    }
}
