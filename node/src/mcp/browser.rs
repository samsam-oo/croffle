//! The bots' browsers: the `browser` tool, run by the Apache-2.0 licensed
//! agent-browser command line (0.45.0).
//!
//! Every bot has its own Chrome with its own persistent profile,
//! `<profiles>/<bot id>/profile`, so its sign-ins survive restarts and never
//! reach another bot. agent-browser keeps one background process per bot that
//! owns that Chrome and closes it after [`IDLE_MS`] without a command.
//!
//! Each ordinary action is parsed onto a fixed list of agent-browser commands: no
//! script, file, command-line flag, or profile can be chosen from outside.
//! The commands, including any typed text, go to `agent-browser batch` over
//! stdin and never appear in a process list. The child starts with a cleared
//! environment, its stderr is discarded, and every failure is one of the
//! fixed strings below, since agent-browser's messages quote page content.
//!
//! URLs must be `http` or `https` without credentials. Loopback, link-local,
//! and unspecified addresses are refused, also when a page redirects there
//! (see [`CHROME_ARGS`]): they lead only to the browser's own control ports
//! and to cloud metadata services. Other private addresses are not blocked;
//! limiting those is up to the network the node runs in.
//!
//! `resume` is how a bot opens a page it may already have open: a tab whose
//! URL is the requested one is shown as it is, form entries and scroll
//! position included, and only without such a tab does it load the page as
//! `open` does. `open` and `new_tab` always load, which a person using the
//! address field expects.
//!
//! `snapshot` and `read` answer the [`page`] at an `offset` of the whole text.
//! `observe` tells what an action did: only the changes when the caller has
//! seen the page before, and else its first page. It gives the page a moment
//! to react; `wait` is for anything slower. See the module [`observe`].
//!
//! A `confirm` or `prompt` dialog pauses its page. As on a desktop, pressing
//! `Enter` accepts it and `Escape` dismisses it; `alert` closes by itself.
//!
//! Only the default browser supports private forms. [`forms`] uses a fixed
//! function in an isolated world on Chrome's existing local connection, not
//! `agent-browser eval`, which shares the page's JavaScript environment and
//! broadcasts the command. Values never enter a CLI command. Private POST
//! keeps them out of the DOM; direct fill deliberately exposes them to the
//! page and live viewer. [`guard`] limits subsequent AI observations. A
//! direct fill can also submit its form. Meanwhile the browser's own form
//! handling may only POST to the same site.

mod forms;
mod guard;
mod identity;
mod observe;
mod page;
mod wait;

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::MutexGuard;
use tokio::time::timeout;
use url::{Host, Url};

use self::wait::Wait;
use super::computer;

/// Operator setting: absolute path of the agent-browser executable.
const PROGRAM_ENV: &str = "CROFFLE_AGENT_BROWSER";
/// Operator setting: absolute path of the directory holding the profiles.
/// It must belong to this node alone.
const PROFILES_ENV: &str = "CROFFLE_BROWSER_PROFILES";
/// The only settings passed on: the Chrome executable, the browser image's
/// desktop user-agent preset, locale, time zone, and temporary directory.
const FORWARDED: [&str; 6] = [
    "AGENT_BROWSER_EXECUTABLE_PATH",
    "CROFFLE_BROWSER_PLATFORM",
    "LANG",
    "LC_ALL",
    "TZ",
    "TMPDIR",
];
const PATH: &str = "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin";

/// For every Chrome. agent-browser separates arguments at a line break, and at
/// a comma only before another `--`.
///
/// Refuses loopback, link-local, and unspecified hosts inside Chrome, which
/// covers redirects and links that never pass through [`address`], and keeps
/// `navigator.webdriver` false, as in a browser that a person started. That
/// is Chromium's own switch; nothing is injected into pages.
const CHROME_ARGS: &str = "--host-resolver-rules=MAP localhost ~NOTFOUND,\
    MAP *.localhost ~NOTFOUND,MAP 127.*.*.* ~NOTFOUND,MAP 169.254.*.* ~NOTFOUND,\
    MAP 0.0.0.0 ~NOTFOUND,MAP ::1 ~NOTFOUND,MAP :: ~NOTFOUND,MAP fe80:* ~NOTFOUND,\
    MAP ::ffff:7f* ~NOTFOUND,MAP ::ffff:a9fe:* ~NOTFOUND\n\
    --disable-blink-features=AutomationControlled";

/// Milliseconds without a command after which a bot's Chrome closes.
const IDLE_MS: &str = "600000";
/// Time for one action, waiting for the bot's previous one included. The
/// engine gives up on a task after 30 seconds.
const LIMIT: Duration = Duration::from_secs(25);
/// Time for closing every browser when the node stops.
const CLOSE_LIMIT: Duration = Duration::from_secs(20);

/// Longest accepted URL, in bytes.
const MAX_URL: usize = 4_096;
/// Longest accepted text, in bytes.
const MAX_TEXT: usize = 16 * 1024;
/// Most characters of `keys` and of an awaited text.
const MAX_PHRASE: usize = 500;
/// Largest scroll distance and pointer coordinate, in pixels.
const MAX_PIXELS: u64 = 16_383;
/// Largest answer read from agent-browser, in bytes.
const MAX_ANSWER: u64 = 16 * 1024 * 1024;

/// Most tabs in a `frame`, and the longest title and URLs, in bytes. Together
/// they keep the `frame` text below 12 KiB even when every byte needs
/// escaping.
const MAX_TABS: usize = 24;
const MAX_TITLE: usize = 160;
const MAX_ACTIVE_URL: usize = 1_500;
const MAX_TAB_URL: usize = 300;

/// Where the pointer rests before anything has moved it: about the middle of
/// agent-browser's 1280x720 window, so a scroll reaches the main content.
const CENTER: (&str, &str) = ("640", "300");

const KEYS: [&str; 14] = [
    "Enter",
    "Tab",
    "Escape",
    "Backspace",
    "Delete",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Space",
];
const MODIFIERS: [&str; 4] = ["Control", "Alt", "Shift", "Meta"];

const BAD_URL: &str = "url must be an http or https address of at most 4096 bytes without \
                       credentials";
const BLOCKED_URL: &str = "loopback and link-local addresses cannot be opened";
const BAD_REF: &str = "ref must be an element reference such as @e1 from the latest snapshot";
const BAD_TEXT: &str = "text must be at most 16 KiB without control characters";
const BAD_KEY: &str = "key must be one printable ASCII character or Enter, Tab, Escape, \
                       Backspace, Delete, ArrowUp, ArrowDown, ArrowLeft, ArrowRight, Home, End, \
                       PageUp, PageDown, or Space, optionally after Control+, Alt+, Shift+, or \
                       Meta+";
const BAD_NUMBER: &str = "x, y, delta, index, and offset must be integers within range";
const BAD_VALUE: &str = "value must be an option's value or label of at most 16 KiB without \
                         control characters";
const BAD_KEYS: &str = "text must be 1 to 500 characters without control characters";
const BAD_WAIT: &str = "wait needs exactly one of text (1 to 500 characters), ref (optionally \
                        with gone), ms (1 to 15000), or load (load or networkidle); all but ms \
                        take timeout_ms (1 to 15000)";
const BAD_FRESH: &str = "fresh must be true or false";

const UNCONFIGURED: &str = "the browser is not configured";
const UNAVAILABLE: &str = "the browser could not start";
const SLOW: &str = "the browser did not finish in time; the page may still be loading, so look \
                    at it again";
const NO_ELEMENT: &str = "that element is not on the page any more; take a new snapshot";
const COVERED: &str = "another element covers that one; deal with it first, then take a new \
                       snapshot";
const DIALOG: &str = "a dialog is open on the page; press Enter to accept it or Escape to dismiss \
                      it";
const SEVERAL: &str = "several elements look like that one now; take a new snapshot";
const LOST: &str = "that element was removed or replaced; take a new snapshot";
const CHANGING: &str = "the page was just changing; look at it again";
const DISABLED: &str = "that element is disabled; something else may have to be filled in or \
                        chosen first";
const NOT_CHECKABLE: &str = "that element is not a checkbox, radio button, or switch; click it \
                             instead";
const NOT_SELECT: &str = "that element is not a list to select from; click it and take a new \
                          snapshot instead";
const NOT_EDITABLE: &str = "that element takes no text";
const NO_OPTION: &str = "the list has no option with that value or label; take a snapshot to see \
                         its options";
const AMBIGUOUS: &str = "several options have that value or label; use the exact value of one, or \
                         click it";
const NOT_APPEARED: &str = "what was waited for did not appear in time; look at the page to see \
                            where it is now";
const STILL_THERE: &str = "the element did not go away in time; look at the page to see where it \
                           is now";
const STILL_LOADING: &str = "the page did not finish loading in time; it may be usable already, \
                             so look at it";
const NO_PAGE: &str = "the page could not be loaded";
const NO_NAME: &str = "the site's name could not be found; check the address";
const REFUSED: &str = "the site could not be reached or refused the connection";
const DROPPED: &str = "the site closed the connection without an answer";
const NO_ANSWER: &str = "the site did not answer in time";
const BAD_CERTIFICATE: &str = "the site's certificate is not valid, so it was not opened";
const NOT_ALLOWED: &str = "the browser's rules do not allow that address";
const NOT_A_PAGE: &str = "the address did not lead to a new page, for example because it is a \
                          download; the previous page is still open";
const NO_TAB: &str = "there is no tab with that index";
const LAST_TAB: &str = "the last tab cannot be closed";
const TOO_LARGE: &str = "the page is too large";
const FAILED: &str = "the browser could not do that";
const PRIVATE: &str = "page hidden after secure fill; take a snapshot for controls";

/// Only the latest default-browser snapshot can authorize one private
/// operation. No form entries are retained between calls. The page seen last
/// is never one that received a direct fill, and never leaves the memory.
#[derive(Default)]
struct State {
    pointed: bool,
    review: Option<forms::Review>,
    guard: guard::Guard,
    identity: identity::Sidecar,
    seen: Option<observe::Seen>,
    /// The target of the tab and the picture in the latest frame, for viewers
    /// while a dialog keeps Chrome from taking another.
    frame: Option<(String, Vec<u8>)>,
}

impl State {
    fn protect(&mut self, review: &forms::Review) {
        self.guard.protect(review);
        self.seen = None;
    }
}

/// The browser of one bot.
#[derive(Default)]
struct Turn {
    /// Held by everything but a live frame until it is done, so that actions
    /// run one after another. Always taken before `state`.
    order: tokio::sync::Mutex<()>,
    /// Held while commands run. An action that only lets time pass gives it
    /// back meanwhile, so that the live view keeps moving.
    state: tokio::sync::Mutex<State>,
}

static TURNS: Mutex<BTreeMap<i64, Arc<Turn>>> = Mutex::new(BTreeMap::new());

/// Whether the operator configured agent-browser and a profile directory.
pub(super) fn configured() -> bool {
    Browser::from_env().is_some()
}

/// Runs one action in the browser of bot `bot_id`, starting it if needed.
/// Returns the text and, for `frame` and `screenshot`, a JPEG.
pub(super) async fn run(
    bot_id: i64,
    action: &Value,
    default_browser: bool,
) -> Result<(String, Vec<u8>), &'static str> {
    let action = Action::parse(action, default_browser)?;
    let browser = Browser::from_env().ok_or(UNCONFIGURED)?;
    browser.run(bot_id, &action, LIMIT).await
}

/// Service only. No action and no frame runs meanwhile. Returns an empty text
/// or, when asked to submit after a direct fill, `submitted` or `filled`.
pub(super) async fn submit_secrets(
    arguments: &Map<String, Value>,
) -> Result<&'static str, &'static str> {
    let request = forms::submission(arguments)?;
    let browser = Browser::from_env().ok_or(UNCONFIGURED)?;
    timeout(LIMIT, async {
        let turn = turn(request.bot);
        let _order = turn.order.lock().await;
        let mut state = turn.state.lock().await;
        let review = forms::Review::claim(&mut state.review, request.binding)?;
        // Mark before dispatch: a timeout, a lost reply or a partial fill
        // doesn't mean the page never received any values.
        if review.direct(request.inputs) {
            state.protect(&review);
        }
        browser.submit(request, review).await
    })
    .await
    .map_err(|_| SLOW)?
}

fn turn(bot: i64) -> Arc<Turn> {
    TURNS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(bot)
        .or_default()
        .clone()
}

/// Closes every browser this node started, so Chrome saves its cookies.
pub(super) async fn close_all() {
    if let Some(browser) = Browser::from_env()
        && browser.run_dir.is_dir()
    {
        let status = browser
            .command()
            .args(["close", "--all", "--json"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status();
        // Best effort: the node is stopping and has nobody to tell.
        let _closed = timeout(CLOSE_LIMIT, status).await;
    }
}

/// One validated action.
#[derive(Debug, PartialEq)]
enum Action<'a> {
    /// Only a paired viewer can request a live frame, not the AI.
    Frame,
    Screenshot,
    Snapshot {
        forms: bool,
        offset: usize,
    },
    Read {
        offset: usize,
    },
    /// What the page shows now; only the changes if `fresh`.
    Observe {
        fresh: bool,
    },
    Tabs,
    Tab(usize),
    CloseTab,
    Open(Url),
    /// Shows a tab already at the URL, or else opens it.
    Resume(Url),
    NewTab(Url),
    Back,
    Forward,
    Reload,
    Click(&'a str),
    Fill(&'a str, &'a str),
    Type(&'a str),
    /// A key press for each ASCII character, unlike `Type`.
    Keys(&'a str),
    Press(String),
    Pointer(u64, u64),
    Scroll(i64),
    Hover(&'a str),
    Check(&'a str),
    Uncheck(&'a str),
    Select(&'a str, &'a str),
    Wait(Wait<'a>),
}

impl<'a> Action<'a> {
    fn parse(action: &'a Value, default_browser: bool) -> Result<Self, &'static str> {
        let (kind, fields) = computer::kind(action)?;
        let allowed: &[&str] = match kind {
            "open" | "resume" | "new_tab" => &["url"],
            "snapshot" | "read" => &["offset"],
            "observe" => &["fresh"],
            "click" | "hover" | "check" | "uncheck" => &["ref"],
            "fill" => &["ref", "text"],
            "select" => &["ref", "value"],
            "type" | "keys" => &["text"],
            "wait" => &["text", "ref", "gone", "ms", "load", "timeout_ms"],
            "press" => &["key"],
            "pointer" => &["x", "y"],
            "scroll" => &["delta"],
            "tab" => &["index"],
            _ => &[],
        };
        if fields
            .keys()
            .any(|key| key != "type" && !allowed.contains(&key.as_str()))
        {
            return Err("unknown field in action");
        }
        Ok(match kind {
            "frame" => Self::Frame,
            "screenshot" => Self::Screenshot,
            "snapshot" => Self::Snapshot {
                forms: default_browser,
                offset: offset(fields)?,
            },
            "read" => Self::Read {
                offset: offset(fields)?,
            },
            "observe" => Self::Observe {
                fresh: flag(fields, "fresh").ok_or(BAD_FRESH)?,
            },
            "tabs" => Self::Tabs,
            "tab" => Self::Tab(
                fields
                    .get("index")
                    .and_then(Value::as_u64)
                    .and_then(|index| usize::try_from(index).ok())
                    .ok_or(BAD_NUMBER)?,
            ),
            "close_tab" => Self::CloseTab,
            "open" => Self::Open(address(fields)?),
            "resume" => Self::Resume(address(fields)?),
            "new_tab" => Self::NewTab(address(fields)?),
            "back" => Self::Back,
            "forward" => Self::Forward,
            "reload" => Self::Reload,
            "click" => Self::Click(element(fields)?),
            "fill" => Self::Fill(element(fields)?, text(fields)?),
            "type" => match text(fields)? {
                "" => return Err("text must not be empty"),
                text => Self::Type(text),
            },
            "keys" => Self::Keys(phrase(fields).ok_or(BAD_KEYS)?),
            "hover" => Self::Hover(element(fields)?),
            "check" => Self::Check(element(fields)?),
            "uncheck" => Self::Uncheck(element(fields)?),
            "select" => Self::Select(
                element(fields)?,
                printable(fields, "value").ok_or(BAD_VALUE)?,
            ),
            "wait" => Self::Wait(Wait::parse(fields)?),
            "press" => Self::Press(key(fields)?),
            "pointer" => Self::Pointer(coordinate(fields, "x")?, coordinate(fields, "y")?),
            "scroll" => Self::Scroll(
                fields
                    .get("delta")
                    .and_then(Value::as_i64)
                    .filter(|delta| delta.unsigned_abs() <= MAX_PIXELS)
                    .ok_or(BAD_NUMBER)?,
            ),
            _ => return Err("unknown action type"),
        })
    }
}

fn address(fields: &Map<String, Value>) -> Result<Url, &'static str> {
    web_url(fields.get("url").and_then(Value::as_str).ok_or(BAD_URL)?)
}

fn web_url(url: &str) -> Result<Url, &'static str> {
    let url = Some(url)
        .filter(|url| url.len() <= MAX_URL)
        .and_then(|url| Url::parse(url).ok())
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .filter(|url| url.username().is_empty() && url.password().is_none())
        .ok_or(BAD_URL)?;
    let v4 = |ip: std::net::Ipv4Addr| ip.is_loopback() || ip.is_link_local() || ip.is_unspecified();
    let blocked = match url.host().ok_or(BAD_URL)? {
        Host::Domain(name) => {
            let name = name.trim_end_matches('.');
            name == "localhost" || name.ends_with(".localhost")
        }
        Host::Ipv4(ip) => v4(ip),
        Host::Ipv6(ip) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unicast_link_local()
                || ip.to_ipv4_mapped().is_some_and(v4)
        }
    };
    if blocked {
        return Err(BLOCKED_URL);
    }
    Ok(url)
}

fn element(fields: &Map<String, Value>) -> Result<&str, &'static str> {
    fields
        .get("ref")
        .and_then(Value::as_str)
        .filter(|reference| {
            reference.strip_prefix("@e").is_some_and(|number| {
                (1..=9).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit())
            })
        })
        .ok_or(BAD_REF)
}

fn text(fields: &Map<String, Value>) -> Result<&str, &'static str> {
    printable(fields, "text").ok_or(BAD_TEXT)
}

fn printable<'a>(fields: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    fields
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| text.len() <= MAX_TEXT)
        .filter(|text| {
            !text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        })
}

/// A `text` of 1 to [`MAX_PHRASE`] characters on one line.
fn phrase(fields: &Map<String, Value>) -> Option<&str> {
    fields
        .get("text")
        .and_then(Value::as_str)
        .filter(|text| (1..=MAX_PHRASE).contains(&text.chars().count()))
        .filter(|text| !text.contains(char::is_control))
}

/// An optional boolean, false without it.
fn flag(fields: &Map<String, Value>, name: &str) -> Option<bool> {
    fields.get(name).map_or(Some(false), Value::as_bool)
}

/// The optional start of a page, 0 without it.
fn offset(fields: &Map<String, Value>) -> Result<usize, &'static str> {
    match fields.get("offset") {
        None => Ok(0),
        Some(offset) => offset
            .as_u64()
            .and_then(|offset| usize::try_from(offset).ok())
            .ok_or(BAD_NUMBER),
    }
}

/// The key in agent-browser's spelling, such as `Control+a`.
fn key(fields: &Map<String, Value>) -> Result<String, &'static str> {
    let mut rest = fields.get("key").and_then(Value::as_str).ok_or(BAD_KEY)?;
    let mut key = String::new();
    while let Some((prefix, after)) = rest.split_once('+')
        && let Some(modifier) = named(&MODIFIERS, prefix)
    {
        key.push_str(modifier);
        key.push('+');
        rest = after;
    }
    match named(&KEYS, rest) {
        Some(name) => key.push_str(name),
        None if rest.len() == 1 && rest.as_bytes()[0].is_ascii_graphic() => key.push_str(rest),
        None => return Err(BAD_KEY),
    }
    Ok(key)
}

fn named(names: &[&'static str], name: &str) -> Option<&'static str> {
    names
        .iter()
        .copied()
        .find(|known| known.eq_ignore_ascii_case(name))
}

fn coordinate(fields: &Map<String, Value>, name: &str) -> Result<u64, &'static str> {
    fields
        .get(name)
        .and_then(Value::as_u64)
        .filter(|value| *value <= MAX_PIXELS)
        .ok_or(BAD_NUMBER)
}

/// One answer in the array `agent-browser batch --json` prints.
#[derive(Deserialize)]
struct Answer {
    success: bool,
    #[serde(default)]
    result: Value,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize)]
struct Tab {
    #[serde(rename = "tabId")]
    id: String,
    #[serde(default, rename = "targetId")]
    target: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    active: bool,
}

/// The configured agent-browser.
struct Browser {
    program: PathBuf,
    profiles: PathBuf,
    /// Sockets and the latest captures; private to this user.
    run_dir: PathBuf,
}

impl Browser {
    fn from_env() -> Option<Self> {
        // agent-browser's per-bot sockets and the profile lock are Unix only.
        if !cfg!(unix) {
            return None;
        }
        let path = |name| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        };
        let program = path(PROGRAM_ENV).filter(|program| program.is_file())?;
        let profiles = path(PROFILES_ENV)?;
        // Under the home directory, which containers discard with their
        // processes, and apart for every profile directory: bots of another
        // node of the same user must not share a session. The name is short
        // because socket paths are limited to about 100 bytes.
        let mut hasher = DefaultHasher::new();
        profiles.hash(&mut hasher);
        let run_dir = path("HOME")
            .unwrap_or_else(|| profiles.clone())
            .join(".croffle-browser")
            .join(format!("{:016x}", hasher.finish()));
        Some(Self {
            program,
            profiles,
            run_dir,
        })
    }

    async fn run(
        &self,
        bot: i64,
        action: &Action<'_>,
        limit: Duration,
    ) -> Result<(String, Vec<u8>), &'static str> {
        let turn = turn(bot);
        timeout(limit, async {
            let _order = match action {
                Action::Frame => None,
                _ => Some(turn.order.lock().await),
            };
            // The order excludes other callers, not page-driven tab changes
            // or history traversals, so both ends are checked. `snapshot`,
            // `observe`, and `wait` do so at every look; these two have no
            // limited form.
            let mut document = None;
            if matches!(action, Action::Read { .. } | Action::Screenshot) {
                let (state, _acting) = self.enter(bot, &turn).await;
                if state.guard.active() {
                    document = match self.active_loader(bot).await {
                        Ok(id) if !state.guard.protected(&id) => Some(id),
                        Err(DIALOG) => return Err(DIALOG),
                        _ => return Err(PRIVATE),
                    };
                }
            }
            let result = self.perform(bot, action, &turn).await;
            if let Some(document) = document {
                let (mut state, _acting) = self.enter(bot, &turn).await;
                if self.active_loader(bot).await != Ok(document) {
                    state.review = None;
                    return Err(PRIVATE);
                }
            }
            result
        })
        .await
        .map_err(|_| SLOW)?
    }

    /// Takes the bot's state, for running commands, and has the identity in
    /// place. Whatever was learned about the page before may be outdated.
    async fn enter<'a>(
        &self,
        bot: i64,
        turn: &'a Turn,
    ) -> (MutexGuard<'a, State>, identity::Acting) {
        let mut state = turn.state.lock().await;
        let acting = state.identity.ensure(self, bot).await;
        (state, acting)
    }

    async fn perform(
        &self,
        bot: i64,
        action: &Action<'_>,
        turn: &Turn,
    ) -> Result<(String, Vec<u8>), &'static str> {
        let (mut state, acting) = self.enter(bot, turn).await;
        if !matches!(
            action,
            Action::Frame
                | Action::Screenshot
                | Action::Snapshot { offset: 1.., .. }
                | Action::Read { .. }
                | Action::Tabs
        ) {
            state.review = None;
        }
        let commands = match action {
            Action::Wait(wait) => {
                drop((state, acting));
                let answer = self.wait(bot, *wait, turn).await?;
                return Ok((answer.to_string(), Vec::new()));
            }
            Action::Observe { fresh } => {
                drop((state, acting));
                return Ok((self.observe(bot, *fresh, turn).await?, Vec::new()));
            }
            Action::Frame => return self.frame(bot, &mut state.frame).await,
            Action::Screenshot => {
                let (image, tabs, status) = self.capture(bot).await?;
                let text = overview(tabs, status.as_ref(), Some(&state.guard));
                return Ok((text, image));
            }
            Action::Snapshot { forms, offset } => {
                let page = self.snapshot(bot, *forms, *offset, &mut state).await?;
                return Ok((page, Vec::new()));
            }
            Action::Read { offset } => {
                // `read` alone does not start the browser; `tab list` does.
                let commands = [json!(["tab", "list"]), json!(["read"])];
                let answers = self.batch(bot, &commands, 2).await?;
                let text = page_text(&answers[1], "finalUrl", "content", state.guard.active());
                return Ok((page::page("", &text, *offset), Vec::new()));
            }
            Action::Tabs => {
                let mut tabs = self.tabs(bot).await?;
                state.guard.redact(&mut tabs);
                return Ok((lines(&tabs), Vec::new()));
            }
            Action::Tab(index) => {
                let tabs = self.tabs(bot).await?;
                let tab = tabs.get(*index).ok_or(NO_TAB)?;
                vec![json!(["tab", tab.id])]
            }
            Action::Resume(url) => {
                let answer = self.resume(bot, url, &state.guard).await?;
                return Ok((answer.to_string(), Vec::new()));
            }
            Action::CloseTab => vec![json!(["tab", "close"])],
            Action::Open(url) => vec![json!(["open", url.as_str()])],
            Action::NewTab(url) => {
                let answer = self.new_tab(bot, url, &state.guard).await?;
                return Ok((answer.to_string(), Vec::new()));
            }
            Action::Back => vec![json!(["back"])],
            Action::Forward => vec![json!(["forward"])],
            Action::Reload => vec![json!(["reload"])],
            Action::Click(element) => vec![json!(["click", element])],
            Action::Fill(element, text) => vec![json!(["fill", element, "--", text])],
            Action::Type(text) => vec![json!(["keyboard", "inserttext", "--", text])],
            Action::Keys(text) => key_presses(text),
            Action::Press(key) => vec![json!(["press", "--", key])],
            Action::Hover(element) => vec![json!(["hover", element])],
            Action::Check(element) => vec![json!(["check", element])],
            Action::Uncheck(element) => vec![json!(["uncheck", element])],
            Action::Select(element, value) => vec![json!(["select", element, "--", value])],
            Action::Pointer(x, y) => vec![
                json!(["mouse", "move", x.to_string(), y.to_string()]),
                json!(["mouse", "down"]),
                json!(["mouse", "up"]),
            ],
            // The wheel turns under the pointer, so it also scrolls panes
            // inside the page.
            Action::Scroll(delta) => {
                let wheel = json!(["mouse", "wheel", delta.to_string()]);
                if state.pointed {
                    vec![wheel]
                } else {
                    vec![json!(["mouse", "move", CENTER.0, CENTER.1]), wheel]
                }
            }
        };
        let (_, answer) = match (self.act(bot, commands, &state.guard).await, action) {
            (Err(DIALOG), Action::Press(key)) if key == "Enter" => {
                self.act(bot, vec![json!(["dialog", "accept"])], &state.guard)
                    .await?
            }
            (Err(DIALOG), Action::Press(key)) if key == "Escape" => {
                self.act(bot, vec![json!(["dialog", "dismiss"])], &state.guard)
                    .await?
            }
            (done, _) => done?,
        };
        if matches!(
            action,
            Action::Click(_) | Action::Hover(_) | Action::Pointer(..) | Action::Scroll(_)
        ) {
            state.pointed = true;
        }
        Ok((answer.to_string(), Vec::new()))
    }

    /// Shows a tab that is at `url` without loading it again, the active one
    /// first, or else opens `url` in the active tab. `resumed` in the answer
    /// tells which.
    async fn resume(
        &self,
        bot: i64,
        url: &Url,
        guard: &guard::Guard,
    ) -> Result<Value, &'static str> {
        let shows = |shown: &str| Url::parse(shown).is_ok_and(|shown| shown == *url);
        let tabs = self.tabs(bot).await?;
        let (active, others): (Vec<&Tab>, Vec<&Tab>) = tabs.iter().partition(|tab| tab.active);
        let mut left = false;
        for tab in active.iter().chain(&others).filter(|tab| shows(&tab.url)) {
            match self.act(bot, vec![json!(["tab", tab.id])], guard).await {
                Ok((switched, mut state)) => {
                    // The list also names the URL of a page that failed to
                    // load; the switch answers with what the tab really shows.
                    if switched[0]["url"].as_str().is_some_and(shows) {
                        state["resumed"] = true.into();
                        return Ok(state);
                    }
                    left |= !tab.active;
                }
                // The tab closed or crashed; the active one is unchanged.
                Err(FAILED) => {}
                Err(message) => return Err(message),
            }
        }
        let mut commands = Vec::with_capacity(2);
        if left && let Some(tab) = active.first() {
            // Never replaces the page of a tab that only seemed to match.
            commands.push(json!(["tab", tab.id]));
        }
        commands.push(json!(["open", url.as_str()]));
        let (_, mut state) = self.act(bot, commands, guard).await?;
        state["resumed"] = false.into();
        Ok(state)
    }

    /// Opens `url` in a new tab. When it leads to no page, the blank tab goes
    /// again and the one before is active, as [`NOT_A_PAGE`] says.
    async fn new_tab(
        &self,
        bot: i64,
        url: &Url,
        guard: &guard::Guard,
    ) -> Result<Value, &'static str> {
        let before = self.tabs(bot).await?;
        // `tab new <url>` does not wait for the page or report that it
        // failed to load; `open` does both.
        let commands = vec![json!(["tab", "new"]), json!(["open", url.as_str()])];
        match self.act(bot, commands, guard).await {
            Ok((_, answer)) => Ok(answer),
            Err(NOT_A_PAGE) => {
                let now = self.tabs(bot).await?;
                let blank = now
                    .iter()
                    .find(|tab| tab.active && before.iter().all(|old| old.id != tab.id));
                let last = before.iter().find(|tab| tab.active);
                let (Some(blank), Some(last)) = (blank, last) else {
                    return Err(NO_PAGE);
                };
                // Closing alone would activate the last tab of the list.
                let back = [json!(["tab", "close", blank.id]), json!(["tab", last.id])];
                self.batch(bot, &back, 2).await.map_err(|_| NO_PAGE)?;
                Err(NOT_A_PAGE)
            }
            Err(message) => Err(message),
        }
    }

    /// Runs one command that only reads the page.
    async fn look(&self, bot: i64, command: Value) -> Result<[Value; 1], &'static str> {
        self.batch(bot, &[command], 1)
            .await?
            .try_into()
            .map_err(|_| FAILED)
    }

    async fn tabs(&self, bot: i64) -> Result<Vec<Tab>, &'static str> {
        let [mut list] = self.look(bot, json!(["tab", "list"])).await?;
        Ok(tabs(&mut list))
    }

    /// Runs `commands`. Returns their results and where the browser is now:
    /// the active tab's URL and title, its `index` for the `tab` action, and
    /// as `tab` its ID, which no other tab gets while this Chrome runs.
    async fn act(
        &self,
        bot: i64,
        mut commands: Vec<Value>,
        guard: &guard::Guard,
    ) -> Result<(Vec<Value>, Value), &'static str> {
        let required = commands.len();
        commands.push(json!(["tab", "list"]));
        commands.push(json!(["dialog", "status"]));
        let mut results = self.batch(bot, &commands, required).await?;
        let mut answers = results.split_off(required);
        let mut tabs = answers.first_mut().map(tabs).unwrap_or_default();
        // The list keeps the title a page had early on. What opened or
        // switched to it answers with the current one.
        if let Some(done) = results.last_mut()
            && let Some(tab) = tabs.iter_mut().find(|tab| tab.active)
            && (done["targetId"] == tab.target.as_str() || done["tabId"] == tab.id.as_str())
            && let Some(Value::String(title)) = done.get_mut("title").map(Value::take)
        {
            tab.title = title;
        }
        let state = whereabouts(&mut tabs, answers.get(1), guard);
        Ok((results, state))
    }

    /// The visible page for the viewer, or while a dialog is open the picture
    /// from before with the dialog announced.
    async fn frame(
        &self,
        bot: i64,
        latest: &mut Option<(String, Vec<u8>)>,
    ) -> Result<(String, Vec<u8>), &'static str> {
        let shown = |tabs: &[Tab]| {
            let active = tabs.iter().find(|tab| tab.active);
            active.map(|tab| tab.target.clone()).unwrap_or_default()
        };
        match self.capture(bot).await {
            Ok((image, tabs, status)) => {
                *latest = Some((shown(&tabs), image.clone()));
                Ok((overview(tabs, status.as_ref(), None), image))
            }
            Err(DIALOG) => {
                let commands = [json!(["tab", "list"]), json!(["dialog", "status"])];
                let mut answers = self.batch(bot, &commands, 2).await?;
                let tabs = tabs(&mut answers[0]);
                let (target, image) = latest.as_ref().ok_or(DIALOG)?;
                if *target != shown(&tabs) {
                    return Err(DIALOG);
                }
                Ok((overview(tabs, answers.get(1), None), image.clone()))
            }
            Err(message) => Err(message),
        }
    }

    /// The visible page as a JPEG in viewport pixels, with the tabs and the
    /// answer to `dialog status`.
    async fn capture(&self, bot: i64) -> Result<(Vec<u8>, Vec<Tab>, Option<Value>), &'static str> {
        let path = self.run_dir.join(format!("{}.jpg", session(bot)));
        let file = path.to_str().ok_or(UNAVAILABLE)?;
        let commands = [
            // Fails at once while a dialog is open. The capture would hang.
            json!(["wait", "0"]),
            json!(["screenshot", file]),
            json!(["tab", "list"]),
            json!(["dialog", "status"]),
        ];
        let mut answers = self.batch(bot, &commands, 3).await?;
        let image = tokio::fs::read(&path).await.map_err(|_| FAILED)?;
        // Only spares a picture of the page from staying around; the next
        // capture replaces it anyway.
        let _removed = tokio::fs::remove_file(&path).await;
        let status = answers.get_mut(3).map(Value::take);
        Ok((image, tabs(&mut answers[2]), status))
    }

    /// Runs `commands` in order until one fails. The first `required` must
    /// succeed; the results of those that did are returned.
    async fn batch(
        &self,
        bot: i64,
        commands: &[Value],
        required: usize,
    ) -> Result<Vec<Value>, &'static str> {
        let home = self.profiles.join(bot.to_string());
        let profile = home.join("profile");
        for dir in [&home, &self.run_dir] {
            private_dir(dir).map_err(|_| UNAVAILABLE)?;
        }
        #[cfg(target_os = "linux")]
        release(&profile);

        let mut child = self
            .command()
            .args(["batch", "--bail", "--json", "--omit-command"])
            .env("AGENT_BROWSER_SESSION", session(bot))
            .env("AGENT_BROWSER_PROFILE", &profile)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| UNAVAILABLE)?;
        let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(UNAVAILABLE);
        };
        let input = serde_json::to_vec(commands).map_err(|_| FAILED)?;
        stdin.write_all(&input).await.map_err(|_| UNAVAILABLE)?;
        drop(stdin);
        let mut output = Vec::new();
        stdout
            .take(MAX_ANSWER + 1)
            .read_to_end(&mut output)
            .await
            .map_err(|_| FAILED)?;
        if output.len() as u64 > MAX_ANSWER {
            return Err(TOO_LARGE);
        }
        child.wait().await.map_err(|_| FAILED)?;

        // Without a running browser process the answer is not an array.
        let answers: Vec<Answer> = serde_json::from_slice(&output).map_err(|_| UNAVAILABLE)?;
        let mut results = Vec::with_capacity(answers.len());
        for answer in answers {
            if !answer.success {
                if results.len() < required {
                    return Err(explain(answer.error.as_deref().unwrap_or_default()));
                }
                break;
            }
            results.push(answer.result);
        }
        if results.len() < required {
            return Err(FAILED);
        }
        Ok(results)
    }

    /// agent-browser with only the settings chosen here. The background
    /// process and Chrome inherit them. It must be the same for every
    /// command of a bot, or agent-browser restarts the browser.
    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command
            .env_clear()
            .env("PATH", PATH)
            // Holds no agent-browser configuration of another use, as the
            // user's own home directory might.
            .env("HOME", &self.profiles)
            .env("AGENT_BROWSER_SOCKET_DIR", &self.run_dir)
            .env("AGENT_BROWSER_IDLE_TIMEOUT_MS", IDLE_MS)
            .env("AGENT_BROWSER_ARGS", CHROME_ARGS)
            .env("AGENT_BROWSER_SCREENSHOT_FORMAT", "jpeg")
            .env("AGENT_BROWSER_SCREENSHOT_QUALITY", "70")
            .env("AGENT_BROWSER_NO_WEBMCP", "1")
            .env("AGENT_BROWSER_NO_VERSION_CHECK", "1")
            .envs(
                FORWARDED
                    .iter()
                    .filter_map(|name| Some((name, std::env::var_os(name)?))),
            )
            // Has no agent-browser.json, which would also be read.
            .current_dir(&self.run_dir)
            .stderr(Stdio::null())
            .kill_on_drop(true);
        command
    }
}

/// agent-browser's session name of a bot.
fn session(bot: i64) -> String {
    format!("bot-{bot}")
}

fn private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

/// Removes the lock a Chrome left in `profile` when it was killed, for
/// example with its container. Chrome would otherwise refuse the profile or
/// mistake an unrelated process for its owner.
#[cfg(target_os = "linux")]
fn release(profile: &Path) {
    use std::os::unix::ffi::OsStrExt;

    // The lock is a link to `<host name>-<process id>`.
    let Ok(owner) = std::fs::read_link(profile.join("SingletonLock")) else {
        return;
    };
    let process = owner
        .to_str()
        .and_then(|owner| owner.rsplit_once('-'))
        .and_then(|(_, process)| process.parse::<u32>().ok());
    let wanted = profile.as_os_str().as_bytes();
    let alive = process
        .and_then(|process| std::fs::read(format!("/proc/{process}/cmdline")).ok())
        .is_some_and(|line| line.windows(wanted.len()).any(|part| part == wanted));
    if !alive {
        for name in ["SingletonLock", "SingletonSocket", "SingletonCookie"] {
            // Whatever cannot be removed makes Chrome fail to start, which
            // the command reports.
            let _removed = std::fs::remove_file(profile.join(name));
        }
    }
}

/// The commands that type `text` as key presses. agent-browser's own
/// `keyboard type` only inserts the text, against its documentation. No key
/// yields a character outside ASCII, so those are inserted, as by an input
/// method.
fn key_presses(text: &str) -> Vec<Value> {
    let mut commands = Vec::new();
    for part in text.split_inclusive(|c: char| c.is_ascii()) {
        let key = part.find(|c: char| c.is_ascii()).unwrap_or(part.len());
        let (inserted, key) = part.split_at(key);
        if !inserted.is_empty() {
            commands.push(json!(["keyboard", "inserttext", "--", inserted]));
        }
        match key {
            "" => {}
            " " => commands.push(json!(["press", "--", "Space"])),
            key => commands.push(json!(["press", "--", key])),
        }
    }
    commands
}

/// The fixed message for agent-browser's `error`, which may quote the page.
fn explain(error: &str) -> &'static str {
    let has = |part: &str| error.contains(part);
    if has("dialog is blocking the page") {
        DIALOG
    } else if error.starts_with("Auto-launch failed") || has("Daemon") {
        UNAVAILABLE
    } else if let Some(reason) = error.strip_prefix("Navigation failed") {
        unreachable_page(reason)
    } else if error.starts_with("Wait timed out") {
        NOT_APPEARED
    } else if error.starts_with("Timed out") {
        SLOW
    } else if error.starts_with("option_not_found") {
        NO_OPTION
    } else if error.starts_with("ambiguous") {
        AMBIGUOUS
    } else if error.starts_with("not_checkable") {
        NOT_CHECKABLE
    } else if error.starts_with("not_editable: select target") {
        NOT_SELECT
    } else if error.starts_with("not_editable") {
        NOT_EDITABLE
    } else if error.starts_with("disabled")
        || (error.starts_with("Element '@") && has("' is disabled"))
    {
        DISABLED
    } else if error.starts_with("Could not locate element") {
        LOST
    } else if has("document changed while")
        || has("navigated or closed")
        || has("Cannot find context")
        || has("context was destroyed")
    {
        CHANGING
    } else if error.starts_with("Stale ref") && has("cannot be recovered") {
        SEVERAL
    } else if has("is covered by") {
        COVERED
    } else if has("Unknown ref")
        || has("Element not found")
        || has("Stale ref")
        || has("no longer loaded")
    {
        NO_ELEMENT
    } else if has("Cannot close the last tab") {
        LAST_TAB
    } else {
        FAILED
    }
}

/// The fixed message for the `reason` a navigation failed: the name of a
/// Chrome network error after `: net::`.
fn unreachable_page(reason: &str) -> &'static str {
    let name = reason.strip_prefix(": net::ERR_").unwrap_or_default();
    let is = |prefixes: &[&str]| prefixes.iter().any(|prefix| name.starts_with(prefix));
    if is(&["NAME_", "DNS_"]) {
        NO_NAME
    } else if is(&["CERT_", "SSL_"]) {
        BAD_CERTIFICATE
    } else if is(&["BLOCKED_BY_", "UNSAFE_PORT", "DISALLOWED_URL"]) {
        NOT_ALLOWED
    } else if is(&["CONNECTION_TIMED_OUT", "TIMED_OUT"]) {
        NO_ANSWER
    } else if is(&[
        "CONNECTION_REFUSED",
        "CONNECTION_FAILED",
        "ADDRESS_",
        "INTERNET_",
    ]) {
        REFUSED
    } else if is(&["CONNECTION_", "EMPTY_RESPONSE"]) {
        DROPPED
    } else if is(&["ABORTED"]) {
        NOT_A_PAGE
    } else {
        NO_PAGE
    }
}

/// The text of a page below its URL.
fn page_text(page: &Value, url: &str, body: &str, redact: bool) -> String {
    let part = |name: &str| page[name].as_str().unwrap_or_default();
    let url = part(url);
    let url = if redact { guard::public_url(url) } else { url };
    format!("url: {}\n\n{}", cut(url, MAX_ACTIVE_URL), part(body))
}

/// The tabs in the answer to `tab list`.
fn tabs(list: &mut Value) -> Vec<Tab> {
    list.get_mut("tabs")
        .and_then(|tabs| serde_json::from_value(tabs.take()).ok())
        .unwrap_or_default()
}

/// Where the browser is, as every action answers it, from its tabs and the
/// answer to `dialog status`.
fn whereabouts(tabs: &mut [Tab], status: Option<&Value>, guard: &guard::Guard) -> Value {
    let mut state = json!({"ok": true});
    let private = guard.redact(tabs);
    if let Some((index, tab)) = tabs.iter().enumerate().find(|(_, tab)| tab.active) {
        state["url"] = cut(&tab.url, MAX_ACTIVE_URL).into();
        state["title"] = cut(&tab.title, MAX_TITLE).into();
        state["tab"] = tab.id.as_str().into();
        state["index"] = index.into();
    }
    if let Some(message) = status.and_then(dialog) {
        if !private {
            state["dialog"] = cut(message, MAX_TITLE).into();
        }
        state["note"] = DIALOG.into();
    }
    state
}

/// The URL and tabs beside a picture. It does not show a dialog, so the
/// active tab's title does. `guard` limits what the AI gets.
fn overview(mut tabs: Vec<Tab>, status: Option<&Value>, guard: Option<&guard::Guard>) -> String {
    let private = guard.is_some_and(|guard| guard.redact(&mut tabs));
    let url = tabs
        .iter()
        .find(|tab| tab.active)
        .map(|tab| cut(&tab.url, MAX_ACTIVE_URL))
        .unwrap_or_default();
    let list = listing(&tabs, status.and_then(dialog).filter(|_| !private));
    json!({"url": url, "tabs": list}).to_string()
}

/// The message of the open dialog in the answer to `dialog status`.
fn dialog(status: &Value) -> Option<&str> {
    (status["hasDialog"] == true).then(|| status["message"].as_str().unwrap_or_default())
}

/// The tabs for the AI, one per line.
fn lines(tabs: &[Tab]) -> String {
    let mut text = String::new();
    for (index, tab) in tabs.iter().enumerate() {
        let active = if tab.active { " (active)" } else { "" };
        let title = cut(&tab.title, MAX_TITLE);
        let url = cut(&tab.url, MAX_TAB_URL);
        text.push_str(&format!("{index}{active}: {title} | {url}\n"));
    }
    text
}

/// The tabs for the viewer: at most [`MAX_TABS`], always with the active one,
/// whose title announces an open `dialog`.
fn listing(tabs: &[Tab], dialog: Option<&str>) -> Vec<Value> {
    let active = tabs.iter().position(|tab| tab.active);
    let others = MAX_TABS - usize::from(active.is_some_and(|active| active >= MAX_TABS));
    tabs.iter()
        .enumerate()
        .filter(|(index, tab)| *index < others || tab.active)
        .map(|(index, tab)| {
            let title = match dialog.filter(|_| tab.active) {
                Some(message) => cut(
                    &format!("[Enter accepts, Escape dismisses: {message}]"),
                    MAX_TITLE,
                ),
                None => cut(&tab.title, MAX_TITLE),
            };
            json!({"index": index, "title": title, "active": tab.active})
        })
        .collect()
}

/// At most `limit` bytes of `text` on one line.
fn cut(text: &str, limit: usize) -> String {
    text[..text.floor_char_boundary(limit)].replace(char::is_control, " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(action: &Value) -> Result<Action<'_>, &'static str> {
        Action::parse(action, false)
    }

    #[test]
    fn urls_are_limited_to_public_web_addresses() {
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "chrome://settings",
            "example.com",
            "--help",
            "https://user@example.com/",
            "https://user:secret@example.com/",
            "https://:secret@example.com/",
        ] {
            for kind in ["open", "resume"] {
                let action = json!({"type": kind, "url": url});
                assert_eq!(parse(&action), Err(BAD_URL), "{kind} {url}");
            }
        }
        for url in [
            "http://localhost:9222/json",
            "http://LOCALHOST./",
            "http://app.localhost/",
            "http://127.0.0.1/",
            "http://127.1/",
            "http://2130706433/",
            "http://0x7f.0.0.1/",
            "http://0/",
            "http://169.254.169.254/latest/meta-data",
            "http://[::1]/",
            "http://[::]/",
            "http://[fe80::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:169.254.169.254]/",
        ] {
            for kind in ["new_tab", "resume"] {
                let action = json!({"type": kind, "url": url});
                assert_eq!(parse(&action), Err(BLOCKED_URL), "{kind} {url}");
            }
        }
        for url in [
            "https://example.com/a?b=c#d",
            "http://localhost.example.com/",
            "http://192.168.0.10:8080/",
        ] {
            assert!(parse(&json!({"type": "open", "url": url})).is_ok(), "{url}");
        }
        let long = format!("https://example.com/{}", "a".repeat(MAX_URL));
        assert_eq!(parse(&json!({"type": "open", "url": long})), Err(BAD_URL));
    }

    #[test]
    fn keys_are_known_names_or_single_characters() {
        for (key, expected) in [
            ("Enter", "Enter"),
            ("enter", "Enter"),
            ("a", "a"),
            ("-", "-"),
            ("+", "+"),
            ("Control+a", "Control+a"),
            ("Control++", "Control++"),
            ("control+Alt+shift+PageDown", "Control+Alt+Shift+PageDown"),
        ] {
            let action = json!({"type": "press", "key": key});
            assert_eq!(parse(&action), Ok(Action::Press(expected.to_owned())));
        }
        for key in [
            "", "--help", "Control+", "Control", "a+b", "ab", "é", "\n", " ",
        ] {
            let action = json!({"type": "press", "key": key});
            assert_eq!(parse(&action), Err(BAD_KEY), "{key:?}");
        }
    }

    #[test]
    fn rejects_other_malformed_actions() {
        for action in [
            json!({"type": "eval", "script": "1"}),
            json!({"type": "submit_secrets"}),
            json!({"type": "submit_secrets", "origin": "https://example.com", "inputs": [["id", "x"]]}),
            json!({"type": "open", "url": "https://example.com/", "profile": "/tmp"}),
            json!({"type": "snapshot", "selector": "body"}),
            json!({"type": "click", "ref": "#submit"}),
            json!({"type": "click", "ref": "@e"}),
            json!({"type": "click", "ref": "@e1 --new-tab"}),
            json!({"type": "click", "ref": "--help"}),
            json!({"type": "fill", "ref": "@e1"}),
            json!({"type": "fill", "ref": "@e1", "text": "a\u{0}b"}),
            json!({"type": "type", "text": ""}),
            json!({"type": "type", "text": "\u{1b}[2J"}),
            json!({"type": "type", "text": "a".repeat(MAX_TEXT + 1)}),
            json!({"type": "pointer", "x": 1}),
            json!({"type": "pointer", "x": -1, "y": 1}),
            json!({"type": "pointer", "x": 1.5, "y": 1}),
            json!({"type": "pointer", "x": 1, "y": 16_384}),
            json!({"type": "scroll", "delta": "10"}),
            json!({"type": "scroll", "delta": i64::MIN}),
            json!({"type": "tab", "index": -1}),
            json!({"type": "snapshot", "offset": -1}),
            json!({"type": "read", "offset": "0"}),
            json!({"type": "tabs", "offset": 0}),
            json!({"type": "observe", "fresh": "yes"}),
            json!({"type": "observe", "offset": 1}),
            json!({"type": "hover"}),
            json!({"type": "check", "ref": "e1"}),
            json!({"type": "uncheck", "ref": "@e1", "text": "x"}),
            json!({"type": "select", "ref": "@e1"}),
            json!({"type": "select", "ref": "@e1", "value": 1}),
            json!({"type": "select", "ref": "@e1", "value": "a\u{0}"}),
            json!({"type": "keys", "text": ""}),
            json!({"type": "keys", "text": "a\n"}),
            json!({"type": "keys", "text": "é".repeat(MAX_PHRASE + 1)}),
        ] {
            assert!(parse(&action).is_err(), "accepted {action}");
        }
    }

    #[test]
    fn keys_are_pressed_one_by_one_and_other_characters_inserted() {
        assert_eq!(
            key_presses("-+ 가나b다"),
            [
                json!(["press", "--", "-"]),
                json!(["press", "--", "+"]),
                json!(["press", "--", "Space"]),
                json!(["keyboard", "inserttext", "--", "가나"]),
                json!(["press", "--", "b"]),
                json!(["keyboard", "inserttext", "--", "다"]),
            ]
        );
    }

    #[test]
    fn listings_stay_bounded_and_keep_the_active_tab() {
        let tabs: Vec<Tab> = (0..100)
            .map(|index| Tab {
                id: format!("t{index}"),
                target: String::new(),
                title: "\"".repeat(1_000),
                url: String::new(),
                active: index == 70,
            })
            .collect();
        let list = listing(&tabs, Some(&"\\".repeat(1_000)));
        assert_eq!(list.len(), MAX_TABS);
        assert_eq!(list[MAX_TABS - 1]["index"], 70);
        let url = "\\".repeat(MAX_ACTIVE_URL);
        assert!(json!({"url": url, "tabs": list}).to_string().len() <= 12 * 1024);
        assert_eq!(cut("a\nbé", 4), "a b");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_a_dead_chromes_lock_is_removed() {
        use std::io::Read;
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().expect("temporary directory");
        let lock = dir.path().join("SingletonLock");
        let own = std::process::id();

        // This process is alive but does not use the profile.
        symlink(format!("old-host-{own}"), &lock).expect("lock");
        release(dir.path());
        assert!(lock.symlink_metadata().is_err());

        let mut user = std::process::Command::new("/bin/sh")
            .args(["-c", "echo; read -r _"])
            .arg(format!("--user-data-dir={}", dir.path().display()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("process");
        // `spawn` may return before /proc shows the new command line.
        user.stdout
            .take()
            .expect("output")
            .read_exact(&mut [0])
            .expect("started");
        symlink(format!("host-{}", user.id()), &lock).expect("lock");
        release(dir.path());
        let kept = lock.symlink_metadata().is_ok();
        user.kill().expect("kill");
        user.wait().expect("wait");
        assert!(kept);

        // The same lock is stale once its process is gone.
        release(dir.path());
        assert!(lock.symlink_metadata().is_err());
    }

    #[cfg(unix)]
    mod commands {
        use std::os::unix::fs::PermissionsExt;

        use tempfile::TempDir;

        use super::*;

        const TABS: &str = r#"{"index":8,"success":true,"result":{"tabs":[
            {"tabId":"t4","title":"One","url":"https://one.example/","active":false},
            {"tabId":"t9","title":"Two","url":"https://two.example/","active":true}]},"error":null}"#;
        const NO_DIALOG: &str =
            r#"{"index":9,"success":true,"result":{"hasDialog":false},"error":null}"#;

        /// A stand-in for agent-browser. Its n-th run records its input as
        /// `input<n>`, runs `body`, and prints `answer<n>`.
        struct Fake {
            dir: TempDir,
            browser: Browser,
        }

        impl Fake {
            fn new(body: &str, answers: &[String]) -> Self {
                let dir = tempfile::tempdir().expect("temporary directory");
                let program = dir.path().join("agent-browser");
                let script = format!(
                    "#!/bin/sh\n[ $# -gt 0 ] || exit 0\nprintf 'x' >> \"$HOME/starts\"\n\
                     n=$(wc -c < \"$HOME/starts\" | tr -d ' ')\n\
                     printf '%s\\n' \"$*\" > \"$HOME/args\"\nenv > \"$HOME/env\"\n\
                     cat > \"$HOME/input$n\"\n{body}\ncat \"$HOME/answer$n\"\n"
                );
                std::fs::write(&program, script).expect("script");
                std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700))
                    .expect("permissions");
                // A process another test started just now may have inherited
                // the file while it was written, and nobody can run it until
                // that one has become its own program.
                while std::process::Command::new(&program)
                    .status()
                    .is_err_and(|error| error.kind() == std::io::ErrorKind::ExecutableFileBusy)
                {
                    std::thread::sleep(Duration::from_millis(1));
                }
                for (n, answer) in answers.iter().enumerate() {
                    std::fs::write(dir.path().join(format!("answer{}", n + 1)), answer)
                        .expect("answer");
                }
                let browser = Browser {
                    program,
                    profiles: dir.path().to_owned(),
                    run_dir: dir.path().join("run"),
                };
                Self { dir, browser }
            }

            async fn run(
                &self,
                bot: i64,
                action: Value,
            ) -> Result<(String, Vec<u8>), &'static str> {
                let action = Action::parse(&action, false)?;
                self.browser.run(bot, &action, LIMIT).await
            }

            fn read(&self, name: &str) -> String {
                std::fs::read_to_string(self.dir.path().join(name)).unwrap_or_default()
            }

            fn input(&self, n: usize) -> Value {
                serde_json::from_str(&self.read(&format!("input{n}"))).unwrap_or_default()
            }
        }

        fn ok(result: &str) -> String {
            format!(r#"{{"index":0,"success":true,"result":{result},"error":null}}"#)
        }

        fn failed(error: &str) -> String {
            json!([{"index": 0, "success": false, "error": error}]).to_string()
        }

        #[tokio::test]
        async fn text_goes_over_stdin_and_never_into_arguments_or_answers() {
            let answer = format!("[{},{TABS},{NO_DIALOG}]", ok(r#"{"filled":"@e3"}"#));
            let fake = Fake::new("", &[answer]);
            let action = json!({"type": "fill", "ref": "@e3", "text": "--password hunter2"});
            let (text, image) = fake.run(101, action).await.expect("filled");
            assert_eq!(
                fake.input(1)[0],
                json!(["fill", "@e3", "--", "--password hunter2"])
            );
            assert_eq!(
                fake.read("args").trim_end(),
                "batch --bail --json --omit-command"
            );
            let env = fake.read("env");
            assert!(!env.contains("hunter2") && !text.contains("hunter2"));
            assert!(env.contains("AGENT_BROWSER_SESSION=bot-101\n"));
            assert!(env.contains("/101/profile\n"));
            assert!(!env.contains("CARGO"), "inherited environment");
            assert_eq!(
                serde_json::from_str::<Value>(&text).unwrap_or_default(),
                json!({
                    "ok": true,
                    "title": "Two",
                    "url": "https://two.example/",
                    "tab": "t9",
                    "index": 1,
                })
            );
            assert!(image.is_empty());
        }

        #[tokio::test]
        async fn private_submission_never_gives_inputs_to_the_cli_even_on_failure() {
            let tabs = ok(
                r#"{"tabs":[{"type":"page","active":true,"url":"https://other.example/","targetId":"abcdef0123456789abcdef0123456789"}]}"#,
            );
            let endpoint = ok(r#"{"cdpUrl":"ws://127.0.0.1:9222/devtools/browser/test"}"#);
            let fake = Fake::new("", &[format!("[{tabs},{endpoint}]")]);
            let request = json!({
                "bot_id": 112, "origin": "https://example.com", "binding": "b".repeat(32),
                "inputs": [["account", "private-example"]]
            });
            let request = forms::submission(request.as_object().expect("object")).expect("valid");
            assert_eq!(
                fake.browser.submit(request, forms::Review::fixture()).await,
                Err(FAILED)
            );
            let asked = json!([["tab", "list"], ["get", "cdp-url"], ["dialog", "status"]]);
            assert_eq!(fake.input(1), asked);
            for path in ["args", "env"] {
                assert!(!fake.read(path).contains("private-example"));
            }
        }

        #[tokio::test]
        async fn missing_identity_hides_observations_not_the_viewer_or_next_step() {
            let page =
                ok(r#"{"snapshot":"private","refs":{"e2":{"role":"button","name":"Next"}}}"#);
            let list = ok(
                r#"{"tabs":[{"active":true,"tabId":"t2","title":"private","url":"https://example.com/?private"}]}"#,
            );
            let dialog = ok(r#"{"hasDialog":true,"message":"private"}"#);
            let acted = format!("[{},{list},{dialog}]", ok("{}"));
            let framed = format!("[{},{},{list},{dialog}]", ok("{}"), ok("{}"));
            let fake = Fake::new(
                "printf 'jpeg' > \"$AGENT_BROWSER_SESSION.jpg\"",
                &[
                    failed("missing CDP"),
                    failed("missing CDP"),
                    failed("missing CDP"),
                    format!("[{page}]"),
                    framed,
                    acted,
                ],
            );
            turn(113)
                .state
                .lock()
                .await
                .guard
                .protect(&forms::Review::fixture());
            for kind in ["read", "screenshot"] {
                assert_eq!(fake.run(113, json!({"type":kind})).await, Err(PRIVATE));
            }
            let (text, _) = fake
                .run(113, json!({"type":"snapshot"}))
                .await
                .expect("limited");
            assert!(!text.contains("private") && text.contains("Next") && text.contains("e2"));
            let (text, image) = fake
                .run(113, json!({"type":"frame"}))
                .await
                .expect("viewer");
            assert!(text.contains("private"));
            assert_eq!(image, b"jpeg");
            let (text, _) = fake
                .run(113, json!({"type":"press","key":"Enter"}))
                .await
                .expect("pressed");
            assert!(!text.contains("private") && text.contains(DIALOG));
        }

        /// A stand-in for Chrome's debugger, which names the next of
        /// `loaders` each time it is asked for the active document. Also
        /// returns the answers to `tab list` and `get cdp-url` for it.
        async fn chrome(loaders: &[&str]) -> (tokio::task::JoinHandle<()>, String, String) {
            use futures_util::{SinkExt, StreamExt};
            use tokio::net::TcpListener;
            use tokio_tungstenite::{accept_async, tungstenite::Message};

            let listener = TcpListener::bind("127.0.0.1:0").await.expect("listen");
            let address = listener.local_addr().expect("local address");
            let target = forms::Review::fixture().target().to_owned();
            let tabs = json!({"tabs": [{
                "tabId": "t1", "targetId": target, "active": true, "type": "page",
                "url": "https://example.com/"
            }]});
            let endpoint = json!({"cdpUrl": format!("ws://{address}/devtools/browser/test")});
            let loaders: Vec<String> = loaders.iter().map(ToString::to_string).collect();
            let serve = tokio::spawn(async move {
                for loader in loaders {
                    let (stream, _) = listener.accept().await.expect("connection");
                    let mut socket = accept_async(stream).await.expect("handshake");
                    let request = socket.next().await.expect("command").expect("frame tree");
                    let request: Value =
                        serde_json::from_slice(&request.into_data()).expect("json");
                    let result = json!({"id": request["id"], "result": {"frameTree": {"frame": {
                        "id": target, "loaderId": loader, "url": "https://example.com/",
                        "securityOrigin": "https://example.com"
                    }}}});
                    socket
                        .send(Message::Text(result.to_string().into()))
                        .await
                        .expect("reply");
                }
            });
            (serve, ok(&tabs.to_string()), ok(&endpoint.to_string()))
        }

        async fn served(serve: tokio::task::JoinHandle<()>) {
            timeout(Duration::from_secs(2), serve)
                .await
                .expect("all identities checked")
                .expect("served");
        }

        #[tokio::test]
        async fn navigation_restores_observation_but_a_history_return_even_mid_read_blocks_it() {
            let review = forms::Review::fixture();
            turn(114).state.lock().await.guard.protect(&review);
            let old = review.loader();
            let (serve, tabs, endpoint) = chrome(&["new", "new", "new", old, old]).await;
            let identity = format!("[{tabs},{endpoint}]");
            let read = |text| {
                let data = json!({"finalUrl": "https://example.com/?private", "content": text});
                format!("[{TABS},{}]", ok(&data.to_string()))
            };
            let fake = Fake::new(
                "",
                &[
                    identity.clone(),
                    read("Welcome"),
                    identity.clone(),
                    identity.clone(),
                    read("private"),
                    identity.clone(),
                    identity,
                ],
            );
            let action = json!({"type":"read"});
            let (text, _) = fake.run(114, action.clone()).await.expect("new page");
            assert_eq!(text, "url: https://example.com/\n\nWelcome");
            assert_eq!(fake.run(114, action.clone()).await, Err(PRIVATE));
            assert_eq!(fake.run(114, action).await, Err(PRIVATE));
            served(serve).await;
        }

        /// The answers of one look at the page of [`chrome`].
        fn view(tabs: &str, endpoint: &str, controls: &str, text: &str) -> String {
            let url = "https://example.com/";
            let refs = json!({"e1": {"role": "button", "name": "Next"}});
            let page = json!({"origin": url, "snapshot": controls, "refs": refs});
            let text = json!({"origin": url, "text": text});
            format!(
                "[{},{tabs},{NO_DIALOG},{endpoint},{},{}]",
                ok(&page.to_string()),
                ok(&text.to_string()),
                ok(r#"{"title":"Shop"}"#)
            )
        }

        /// The first line of an observation and its body.
        fn observed(text: &str) -> (Value, &str) {
            let (report, body) = text.split_once("\n\n").expect("report");
            (serde_json::from_str(report).expect("json"), body)
        }

        /// A page where `observe` answers `last` after a snapshot of `first`
        /// and looks at `looks`, or `""` for one that failed on the way.
        async fn reaction(bot: i64, first: &str, looks: &[&str]) -> (String, usize) {
            let (serve, tabs, endpoint) = chrome(&["a"; 9]).await;
            let button = "- button \"Buy\" [ref=e1]";
            let look = |text: &&str| match *text {
                "" => failed("The document changed while the snapshot was being captured"),
                text => view(&tabs, &endpoint, button, text),
            };
            let answers: Vec<String> = [first].iter().chain(looks).map(look).collect();
            let fake = Fake::new("", &answers);
            let page = fake.run(bot, json!({"type": "snapshot"})).await;
            assert_eq!(
                page.expect("page").0,
                format!("url: https://example.com/\n\n{button}")
            );
            // The text a user sees, not the hidden one that `read` gives.
            assert_eq!(fake.input(1)[4], json!(["get", "text", "body"]));
            let (text, _) = fake
                .run(bot, json!({"type": "observe", "fresh": true}))
                .await
                .expect("observed");
            serve.abort();
            (text, fake.read("starts").len() - 1)
        }

        #[tokio::test]
        async fn observe_answers_once_the_page_came_to_rest() {
            let (text, looks) = reaction(120, "Cart", &["Cart\nSaved", "Cart\nSaved"]).await;
            let (report, body) = observed(&text);
            assert_eq!(
                report,
                json!({"ok": true, "url": "https://example.com/", "title": "Shop", "tab": "t1",
                    "index": 0, "observed": "changes"})
            );
            assert_eq!(body, "Text that appeared:\nSaved");
            assert_eq!(looks, 2);

            // Neither a step on the way nor a notice is the result.
            for looks in [
                ["Cart", "", "Cart\nStep", "Cart\nPaid", "Cart\nPaid"],
                ["Cart\n1", "Cart\n2", "Cart\n3", "Cart\nPaid", "Cart\nPaid"],
                [
                    "Cart\nLoading...",
                    "Cart\nLoading...",
                    "Cart\nPaid",
                    "Cart\nPaid",
                    "Cart\nPaid",
                ],
            ] {
                let (text, _) = reaction(120, "Cart", &looks).await;
                assert_eq!(observed(&text).1, "Text that appeared:\nPaid", "{looks:?}");
            }
        }

        #[tokio::test]
        async fn observe_gives_up_on_a_page_that_never_rests_or_reacts() {
            let start = std::time::Instant::now();
            let looks = ["1", "2", "3", "4", "5", "6"];
            let (text, count) = reaction(121, "0", &looks).await;
            assert!(start.elapsed() < Duration::from_secs(3));
            assert_eq!(observed(&text).0["observed"], "changes");
            assert!((3..=5).contains(&count));

            let (text, count) = reaction(121, "0", &["0"; 6]).await;
            let (report, body) = observed(&text);
            assert_eq!(report["observed"], "same");
            assert_eq!(body, "Nothing on the page changed.");
            assert!(count >= 3);
        }

        #[tokio::test]
        async fn the_same_content_in_a_new_document_is_a_new_page() {
            let (serve, tabs, endpoint) = chrome(&["a", "b", "b"]).await;
            let page = view(&tabs, &endpoint, "- button \"Next\" [ref=e1]", "Hello");
            let fake = Fake::new("", &vec![page; 3]);
            assert!(fake.run(134, json!({"type": "snapshot"})).await.is_ok());
            let (text, _) = fake
                .run(134, json!({"type": "observe", "fresh": true}))
                .await
                .expect("page");
            let (report, body) = observed(&text);
            assert_eq!(report["observed"], "page");
            assert!(body.starts_with("url: https://example.com/\n\n- button"));
            served(serve).await;
        }

        #[tokio::test]
        async fn a_frame_during_a_dialog_shows_the_picture_from_before() {
            let first = format!("[{},{},{TABS},{NO_DIALOG}]", ok("{}"), ok("{}"));
            let blocked = failed("A JavaScript confirm dialog is blocking the page: \"Pay?\".");
            let open = ok(r#"{"hasDialog":true,"message":"Pay?"}"#);
            let state = format!("[{TABS},{open}]");
            let body = "case $n in 1) printf jpeg > \"$AGENT_BROWSER_SESSION.jpg\";; esac";
            let answers = [first, blocked.clone(), state.clone(), blocked.clone()];
            let fake = Fake::new(body, &answers);
            let frame = json!({"type": "frame"});
            assert!(fake.run(135, frame.clone()).await.is_ok());
            // Before the capture, which would hang.
            assert_eq!(fake.input(1)[0], json!(["wait", "0"]));
            let (text, image) = fake.run(135, frame.clone()).await.expect("frame");
            assert_eq!(image, b"jpeg");
            assert!(text.contains("[Enter accepts, Escape dismisses: Pay?]"));
            // The AI never gets an old picture.
            let screenshot = fake.run(135, json!({"type": "screenshot"})).await;
            assert_eq!(screenshot, Err(DIALOG));

            // Nor does a viewer get one of another tab.
            let other = state.replace("Two", "Three").replace("t9", "t10");
            let other = other.replace(r#""tabId":"t10""#, r#""tabId":"t10","targetId":"x""#);
            let fake = Fake::new("", &[blocked, other]);
            assert_eq!(fake.run(135, frame).await, Err(DIALOG));
        }

        #[tokio::test]
        async fn the_title_is_the_current_one_of_the_page_just_opened() {
            let opened = |target: &str| {
                let page = json!({"targetId": target, "title": "Shop", "url": "x"});
                let tabs = json!({"tabs": [{"tabId": "t1", "targetId": "abc", "active": true,
                    "title": "example.com", "url": "https://example.com/"}]});
                format!(
                    "[{},{},{NO_DIALOG}]",
                    ok(&page.to_string()),
                    ok(&tabs.to_string())
                )
            };
            let action = json!({"type": "open", "url": "https://example.com/"});
            for (bot, target, title) in [
                (136, "abc", "Shop"),
                (136, "def", "example.com"),
                // No other one is known of a tab that received a fill.
                (137, "abc", ""),
            ] {
                if title.is_empty() {
                    let turn = turn(bot);
                    let mut state = turn.state.lock().await;
                    state.guard.protect(&forms::Review::fixture_on("abc"));
                }
                let fake = Fake::new("", &[opened(target)]);
                let (text, _) = fake.run(bot, action.clone()).await.expect("opened");
                let state: Value = serde_json::from_str(&text).expect("json");
                assert_eq!(state["title"], title);
            }
        }

        #[tokio::test]
        async fn observe_reports_an_open_dialog_and_never_blames_the_action() {
            let blocked = failed("A JavaScript confirm dialog is blocking the page: \"Pay?\".");
            let dialog = ok(r#"{"hasDialog":true,"message":"Pay?"}"#);
            let secret = failed("secret");
            let fake = Fake::new("", &[blocked, format!("[{TABS},{dialog}]"), secret]);
            let observe = json!({"type": "observe", "fresh": true});
            let (text, _) = fake.run(122, observe.clone()).await.expect("dialog");
            let (report, body) = observed(&text);
            assert_eq!(report["dialog"], "Pay?");
            assert_eq!(report["note"], DIALOG);
            assert_eq!(body, "The page cannot be read while the dialog is open.");
            let missed = fake.run(122, observe).await.expect_err("failed");
            assert!(missed.starts_with("the page could not be read"));
        }

        #[tokio::test]
        async fn a_failed_read_leaves_the_snapshot_whole() {
            let page = ok(r#"{"origin":"https://two.example/","snapshot":"- a","refs":{}}"#);
            let error = r#"{"success":false,"error":"secret"}"#;
            let fake = Fake::new(
                "",
                &[format!("[{page},{TABS},{NO_DIALOG},{},{error}]", ok("{}"))],
            );
            let (text, _) = fake
                .run(123, json!({"type": "snapshot"}))
                .await
                .expect("snapshot");
            assert_eq!(text, "url: https://two.example/\n\n- a");
        }

        #[tokio::test]
        async fn a_long_page_is_read_in_parts_without_losing_a_line() {
            let content: String = (0..3_000).map(|n| format!("\"line\" {n} 가\n")).collect();
            let data = json!({"finalUrl": "https://two.example/", "content": content});
            let answer = format!("[{TABS},{}]", ok(&data.to_string()));
            let fake = Fake::new("", &vec![answer; 9]);
            let mut whole = String::new();
            let mut offset = Some(0);
            while let Some(at) = offset {
                let (text, _) = fake
                    .run(124, json!({"type": "read", "offset": at}))
                    .await
                    .expect("page");
                let (page, next) = text
                    .strip_suffix(']')
                    .and_then(|text| text.rsplit_once("[more: use offset "))
                    .map_or((text.as_str(), None), |(page, next)| {
                        (page, next.parse::<usize>().ok())
                    });
                whole.push_str(page);
                offset = next;
            }
            assert_eq!(whole, format!("url: https://two.example/\n\n{content}"));
        }

        #[tokio::test]
        async fn a_filled_document_never_yields_changes_or_a_baseline() {
            let review = forms::Review::fixture();
            let old = review.loader();
            // Baseline, then the filled document, then one it returns to
            // between the two checks.
            let loaders = ["a", "a", old, old, "new", "new", old];
            let (serve, tabs, endpoint) = chrome(&loaders).await;
            let identity = format!("[{tabs},{endpoint}]");
            let private = view(&tabs, &endpoint, "- textbox [ref=e2]: private", "private");
            let fake = Fake::new(
                "",
                &[
                    private.clone(),
                    private.clone(),
                    identity.clone(),
                    private.clone(),
                    identity.clone(),
                    private.clone(),
                    identity.clone(),
                    private,
                    identity,
                ],
            );
            let observe = json!({"type": "observe", "fresh": true});
            assert!(fake.run(125, observe.clone()).await.is_ok());
            {
                let turn = turn(125);
                let mut state = turn.state.lock().await;
                assert!(state.seen.is_some());
                state.protect(&review);
                assert!(state.seen.is_none());
                state.seen = Some(observe::Seen::fixture());
            }
            let (text, _) = fake.run(125, observe.clone()).await.expect("limited");
            let (report, body) = observed(&text);
            assert_eq!(report["observed"], "page");
            assert!(!text.contains("private") && body.contains("button \"Next\" [ref=e1]"));
            assert!(turn(125).state.lock().await.seen.is_none());
            // Nor is its text even asked for.
            assert_eq!(fake.input(4).as_array().map(Vec::len), Some(4));

            turn(125).state.lock().await.seen = Some(observe::Seen::fixture());
            assert_eq!(fake.run(125, observe).await, Err(PRIVATE));
            assert!(turn(125).state.lock().await.seen.is_none());
            served(serve).await;
        }

        #[tokio::test]
        async fn waiting_for_a_text_does_not_probe_a_filled_document() {
            let review = forms::Review::fixture();
            let old = review.loader();
            turn(128).state.lock().await.protect(&review);
            let (serve, tabs, endpoint) = chrome(&[old, "a", "b", "a", old]).await;
            let identity = format!("[{tabs},{endpoint}]");
            let done = format!("[{},{TABS},{NO_DIALOG}]", ok("{}"));
            let fake = Fake::new(
                "",
                &[
                    identity.clone(),
                    identity.clone(),
                    done,
                    identity.clone(),
                    identity.clone(),
                    failed("Wait timed out after 300ms"),
                    identity,
                ],
            );
            let wait = json!({"type": "wait", "text": "private"});
            assert_eq!(fake.run(128, wait.clone()).await, Err(PRIVATE));
            // It may end on another page, but not tell that a text is absent
            // from the filled one.
            assert!(fake.run(128, wait.clone()).await.is_ok());
            assert_eq!(fake.run(128, wait).await, Err(PRIVATE));
            served(serve).await;
        }

        #[tokio::test]
        async fn new_inputs_reach_the_page_as_literal_arguments() {
            let done = format!("[{},{TABS},{NO_DIALOG}]", ok("{}"));
            for (action, command) in [
                (
                    json!({"type": "select", "ref": "@e1", "value": "--by"}),
                    json!(["select", "@e1", "--", "--by"]),
                ),
                (
                    json!({"type": "wait", "text": "--done", "timeout_ms": 70}),
                    json!(["wait", "--text", "--done", "--timeout", "0"]),
                ),
                (
                    json!({"type": "wait", "load": "networkidle", "timeout_ms": 70}),
                    json!(["wait", "--load", "networkidle", "--timeout", "70"]),
                ),
                (
                    json!({"type": "hover", "ref": "@e1"}),
                    json!(["hover", "@e1"]),
                ),
            ] {
                let fake = Fake::new("", std::slice::from_ref(&done));
                assert!(fake.run(126, action).await.is_ok());
                assert_eq!(fake.input(1)[0], command);
            }
            assert!(turn(126).state.lock().await.pointed);
        }

        #[tokio::test]
        async fn waiting_for_an_element_looks_until_it_came_or_went() {
            let looked = |visible| {
                let visible = ok(&json!({"visible": visible}).to_string());
                format!("[{visible},{TABS},{NO_DIALOG}]")
            };
            let lost = failed("Could not locate element with role=button name=secret");
            let done = format!("[{TABS},{NO_DIALOG}]");
            let wait =
                |gone, ms| json!({"type": "wait", "ref": "@e1", "gone": gone, "timeout_ms": ms});

            let fake = Fake::new("", &[lost.clone(), looked(false), looked(true)]);
            assert!(fake.run(127, wait(false, 5_000)).await.is_ok());
            assert_eq!(fake.input(1)[0], json!(["is", "visible", "@e1"]));
            for gone in [lost, looked(false), failed("Unknown ref: e1")] {
                let fake = Fake::new("", &[looked(true), gone, done.clone()]);
                assert!(fake.run(127, wait(true, 5_000)).await.is_ok());
            }
            let fake = Fake::new(
                "",
                &[looked(true), looked(false), failed("Unknown ref: e1")],
            );
            assert_eq!(fake.run(127, wait(true, 1)).await, Err(STILL_THERE));
            assert_eq!(fake.run(127, wait(false, 1)).await, Err(NOT_APPEARED));
            assert_eq!(fake.run(127, wait(false, 5_000)).await, Err(NO_ELEMENT));

            // Several that look alike are there, not gone.
            let several = failed(
                "Stale ref for role=button name=secret cannot be recovered: several elements \
                 now match. Run snapshot again and use a fresh ref.",
            );
            let fake = Fake::new("", &[several, done]);
            assert_eq!(fake.run(127, wait(true, 5_000)).await, Err(SEVERAL));
        }

        /// Answers a live frame, and every other batch with `other`.
        fn viewed(other: &str) -> Fake {
            let fake = Fake::new(
                "if grep -q screenshot \"$HOME/input$n\"; then\n\
                 printf jpeg > \"$AGENT_BROWSER_SESSION.jpg\"; cat \"$HOME/frame\"\n\
                 else cat \"$HOME/other\"; fi; exit",
                &[],
            );
            for (name, answer) in [
                (
                    "frame",
                    format!("[{},{},{TABS},{NO_DIALOG}]", ok("{}"), ok("{}")),
                ),
                ("other", other.to_owned()),
            ] {
                std::fs::write(fake.dir.path().join(name), answer).expect("answer");
            }
            fake
        }

        #[tokio::test]
        async fn the_live_view_goes_on_while_an_action_only_waits() {
            let missing = failed("Wait timed out after 0ms");
            let loading = failed("Timed out after 100ms waiting for load state 'load'");
            let hidden = format!("[{}]", ok(r#"{"visible":false}"#));
            let page = ok(r#"{"origin":"https://two.example/","snapshot":"","refs":{}}"#);
            for (other, action) in [
                (
                    missing,
                    json!({"type": "wait", "text": "x", "timeout_ms": 1_400}),
                ),
                (
                    loading,
                    json!({"type": "wait", "load": "load", "timeout_ms": 1_400}),
                ),
                (
                    hidden,
                    json!({"type": "wait", "ref": "@e1", "timeout_ms": 1_400}),
                ),
                (paused("{}"), json!({"type": "wait", "ms": 1_400})),
                (format!("[{page},{TABS}]"), json!({"type": "observe"})),
            ] {
                let fake = viewed(&other);
                let waited = fake.run(130, action.clone());
                let viewer = async {
                    let mut frames = 0;
                    let end = std::time::Instant::now() + Duration::from_millis(1_000);
                    while std::time::Instant::now() < end {
                        let start = std::time::Instant::now();
                        let frame = fake.run(130, json!({"type": "frame"})).await;
                        assert_eq!(frame.expect("frame").1, b"jpeg");
                        assert!(start.elapsed() < Duration::from_millis(500), "{action}");
                        frames += 1;
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    frames
                };
                let start = std::time::Instant::now();
                let (_, frames) = tokio::join!(
                    async {
                        let _outcome = waited.await;
                        assert!(start.elapsed() > Duration::from_secs(1), "{action}");
                    },
                    viewer
                );
                assert!(frames >= 3, "{action}: {frames}");
            }
        }

        /// What a pause that ended on the page [`TABS`] names gets for `url`.
        fn paused(url: &str) -> String {
            let (empty, url) = (ok("{}"), ok(url));
            format!("[{TABS},{empty},{url},{TABS},{NO_DIALOG}]")
        }

        #[tokio::test]
        async fn a_pause_names_the_page_only_once_a_navigation_has_arrived() {
            let pause = json!({"type": "wait", "ms": 1});
            let run = async |fake: &Fake, bot| {
                let (text, _) = fake.run(bot, pause.clone()).await.expect("paused");
                serde_json::from_str::<Value>(&text).expect("json")
            };
            let url = r#"{"url":"https://two.example/?private#private"}"#;
            let after = |error: &str| {
                let error = json!({"success": false, "error": error});
                format!("[{TABS},{},{error}]", ok("{}"))
            };

            // The tab list alone would still name the page before.
            let navigated = after("Inspected target navigated or closed");
            let fake = Fake::new("", &[navigated.clone(), paused(url)]);
            let state = run(&fake, 138).await;
            assert_eq!(state["url"], "https://two.example/");
            assert_eq!(
                fake.input(2),
                json!([
                    ["tab", "list"],
                    ["wait", "0"],
                    ["get", "url"],
                    ["tab", "list"],
                    ["dialog", "status"]
                ])
            );
            // What the page itself says goes nowhere, also after a fill.
            turn(139)
                .state
                .lock()
                .await
                .protect(&forms::Review::fixture());
            let state = run(&Fake::new("", &[paused(url)]), 139).await;
            assert!(!state.to_string().contains("private"));

            // The pause is over even if the page does not say where it is,
            // but no page is named then.
            let start = std::time::Instant::now();
            let fake = Fake::new("", &vec![navigated; 20]);
            assert_eq!(run(&fake, 138).await, json!({"ok": true}));
            let fake = Fake::new("exec sleep 60", &[]);
            assert_eq!(run(&fake, 138).await, json!({"ok": true}));
            assert!(start.elapsed() < Duration::from_secs(8));

            let blocked = after("A JavaScript confirm dialog is blocking the page: \"Pay?\".");
            let open = ok(r#"{"hasDialog":true,"message":"Pay?"}"#);
            let fake = Fake::new("", &[blocked, format!("[{TABS},{open}]")]);
            let state = run(&fake, 138).await;
            assert_eq!(state["dialog"], "Pay?");
            assert_eq!(state["url"], "https://two.example/");

            let fake = Fake::new("", &[]);
            assert_eq!(fake.run(138, pause).await, Err(UNAVAILABLE));
        }

        #[tokio::test]
        async fn another_action_still_waits_for_the_one_before() {
            let done = paused("{}");
            let clicked = format!("[{},{TABS},{NO_DIALOG}]", ok("{}"));
            let fake = Fake::new("", &[done, clicked]);
            let (waited, clicked) = tokio::join!(
                fake.run(131, json!({"type": "wait", "ms": 300})),
                fake.run(131, json!({"type": "click", "ref": "@e1"})),
            );
            assert!(waited.is_ok() && clicked.is_ok());
            assert_eq!(fake.input(1)[0], json!(["tab", "list"]));
            assert_eq!(fake.input(2)[0], json!(["click", "@e1"]));
        }

        #[tokio::test]
        async fn a_filled_document_that_shows_up_between_two_looks_stays_private() {
            let review = forms::Review::fixture();
            let old = review.loader();
            turn(132).state.lock().await.protect(&review);
            // A wait: one look without the text, then the filled document.
            let (serve, tabs, endpoint) = chrome(&["a", "a", old]).await;
            let identity = format!("[{tabs},{endpoint}]");
            let fake = Fake::new(
                "",
                &[
                    identity.clone(),
                    failed("Wait timed out after 0ms"),
                    identity.clone(),
                    identity,
                ],
            );
            let wait = json!({"type": "wait", "text": "private"});
            assert_eq!(fake.run(132, wait).await, Err(PRIVATE));
            assert_eq!(fake.read("starts"), "xxxx");
            served(serve).await;

            // `observe`: a look that finds nothing new, then the same.
            let loaders = ["a", "a", "a", "a", "a", "a", old, old];
            let (serve, tabs, endpoint) = chrome(&loaders).await;
            let identity = format!("[{tabs},{endpoint}]");
            let page = view(&tabs, &endpoint, "- button \"Next\" [ref=e1]", "Hello");
            let filled = view(&tabs, &endpoint, "- textbox [ref=e2]: private", "private");
            let look = [identity.clone(), page, identity.clone()];
            let limited = [identity, filled];
            let fake = Fake::new("", &[&look[..], &look, &limited, &limited].concat());
            let first = fake.run(132, json!({"type": "snapshot"})).await;
            assert!(first.expect("page").0.contains("Next"));
            assert!(turn(132).state.lock().await.seen.is_some());
            let (text, _) = fake
                .run(132, json!({"type": "observe", "fresh": true}))
                .await
                .expect("limited");
            assert_eq!(observed(&text).0["observed"], "page");
            assert!(text.contains("Secure fill") && !text.contains("private"));
            assert!(turn(132).state.lock().await.seen.is_none());
            served(serve).await;
        }

        #[tokio::test]
        async fn a_dialog_after_a_direct_fill_is_reported_at_once() {
            // Chrome takes connections, but names no document meanwhile.
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await;
            let address = listener.as_ref().expect("listen").local_addr();
            let address = address.expect("local address");
            let review = forms::Review::fixture();
            let tabs = ok(&json!({"tabs": [{
                "tabId": "t1", "targetId": review.target(), "active": true, "type": "page",
                "title": "private", "url": "https://example.com/"
            }]})
            .to_string());
            let url = format!("ws://{address}/devtools/browser/test");
            let endpoint = ok(&json!({"cdpUrl": url}).to_string());
            let open = ok(r#"{"hasDialog":true,"message":"private"}"#);
            let blocked = failed("A JavaScript confirm dialog is blocking the page: \"private\".");
            let state = format!("[{tabs},{open}]");
            turn(133).state.lock().await.protect(&review);
            // Whether the dialog is known by then or opens a moment later.
            for (identity, limit, refused) in [
                (format!("[{tabs},{endpoint},{open}]"), 1_500, DIALOG),
                (format!("[{tabs},{endpoint}]"), 4_000, PRIVATE),
            ] {
                // The first answer is only asked for when it is not known yet.
                let known = refused == DIALOG;
                let answers = [identity.clone(), blocked.clone(), state.clone()];
                let answers = if known {
                    vec![identity.clone(), state.clone()]
                } else {
                    answers.to_vec()
                };
                let fake = Fake::new("", &answers);
                let start = std::time::Instant::now();
                let (text, _) = fake
                    .run(133, json!({"type": "observe", "fresh": true}))
                    .await
                    .expect("dialog");
                assert!(start.elapsed() < Duration::from_millis(limit));
                assert_eq!(observed(&text).0["note"], DIALOG);
                assert!(!text.contains("private"));

                for action in [
                    json!({"type": "wait", "text": "private", "timeout_ms": 1}),
                    json!({"type": "read"}),
                ] {
                    let fake = Fake::new("", std::slice::from_ref(&identity));
                    assert_eq!(fake.run(133, action).await, Err(refused));
                }
            }
        }

        #[tokio::test]
        async fn a_capture_returns_the_image_and_tabs_and_leaves_no_file() {
            let answer = format!("[{},{},{TABS},{NO_DIALOG}]", ok("{}"), ok("{}"));
            let fake = Fake::new("printf 'jpeg' > \"$AGENT_BROWSER_SESSION.jpg\"", &[answer]);
            let (text, image) = fake
                .run(102, json!({"type": "frame"}))
                .await
                .expect("captured");
            assert_eq!(image, b"jpeg");
            assert_eq!(
                serde_json::from_str::<Value>(&text).unwrap_or_default(),
                json!({"url": "https://two.example/", "tabs": [
                    {"index": 0, "title": "One", "active": false},
                    {"index": 1, "title": "Two", "active": true},
                ]})
            );
            assert!(!fake.dir.path().join("run/bot-102.jpg").exists());
        }

        #[tokio::test]
        async fn a_tab_index_selects_the_tab_listed_there() {
            // Listing the tabs is one command, so it gets one answer.
            let list = format!("[{TABS}]");
            let switched = format!("[{},{TABS},{NO_DIALOG}]", ok("{}"));
            let fake = Fake::new("", &[list.clone(), switched, list]);
            let switched = fake.run(103, json!({"type": "tab", "index": 0})).await;
            assert!(switched.is_ok());
            assert_eq!(fake.input(2)[0], json!(["tab", "t4"]));
            let missing = fake.run(103, json!({"type": "tab", "index": 2})).await;
            assert_eq!(missing, Err(NO_TAB));
        }

        /// The state in the answer to `resume` of `url`.
        async fn resumed(fake: &Fake, bot: i64, url: &str) -> Value {
            let action = json!({"type": "resume", "url": url});
            let (text, _) = fake.run(bot, action).await.expect("resumed");
            serde_json::from_str(&text).unwrap_or_default()
        }

        #[tokio::test]
        async fn resume_shows_an_open_tab_without_loading_it() {
            let after = ok(r#"{"tabs":[
                {"tabId":"t4","title":"One","url":"https://one.example/","active":true},
                {"tabId":"t9","title":"Two","url":"https://two.example/","active":false}]}"#);
            let switched = ok(r#"{"tabId":"t4","url":"https://one.example/"}"#);
            let fake = Fake::new(
                "",
                &[
                    format!("[{TABS}]"),
                    format!("[{switched},{after},{NO_DIALOG}]"),
                ],
            );
            assert_eq!(
                resumed(&fake, 107, "https://ONE.example").await,
                json!({
                    "ok": true,
                    "title": "One",
                    "url": "https://one.example/",
                    "tab": "t4",
                    "index": 0,
                    "resumed": true,
                })
            );
            assert_eq!(
                fake.input(2),
                json!([["tab", "t4"], ["tab", "list"], ["dialog", "status"]])
            );
            assert_eq!(fake.read("starts"), "xx");
        }

        #[tokio::test]
        async fn resume_prefers_the_active_one_of_equal_tabs() {
            let list = ok(r#"{"tabs":[
                {"tabId":"t1","url":"https://one.example/","active":false},
                {"tabId":"t2","url":"https://one.example/","active":true}]}"#);
            let switched = ok(r#"{"tabId":"t2","url":"https://one.example/"}"#);
            let fake = Fake::new(
                "",
                &[
                    format!("[{list}]"),
                    format!("[{switched},{list},{NO_DIALOG}]"),
                ],
            );
            let state = resumed(&fake, 108, "https://one.example/").await;
            assert_eq!(state["resumed"], true);
            assert_eq!(state["tab"], "t2");
            assert_eq!(fake.input(2)[0], json!(["tab", "t2"]));
        }

        #[tokio::test]
        async fn resume_opens_a_url_that_no_tab_shows() {
            for url in [
                "https://one.example/cart",
                "https://one.example/?q=1",
                "https://one.example/#top",
                "http://one.example/",
            ] {
                let opened = format!("[{},{TABS},{NO_DIALOG}]", ok("{}"));
                let fake = Fake::new("", &[format!("[{TABS}]"), opened]);
                assert_eq!(resumed(&fake, 109, url).await["resumed"], false, "{url}");
                assert_eq!(
                    fake.input(2),
                    json!([["open", url], ["tab", "list"], ["dialog", "status"]])
                );
            }
        }

        #[tokio::test]
        async fn resume_leaves_a_tab_that_changed_and_opens_in_the_active_one() {
            let open = json!(["open", "https://one.example/"]);
            // The tab moved on, or its page had failed to load.
            for shown in [
                "https://one.example/checkout",
                "chrome-error://chromewebdata/",
            ] {
                let switched = ok(&json!({"tabId": "t4", "url": shown}).to_string());
                let fake = Fake::new(
                    "",
                    &[
                        format!("[{TABS}]"),
                        format!("[{switched},{TABS},{NO_DIALOG}]"),
                        format!("[{},{},{TABS},{NO_DIALOG}]", ok("{}"), ok("{}")),
                    ],
                );
                let state = resumed(&fake, 110, "https://one.example/").await;
                assert_eq!(state["resumed"], false, "{shown}");
                assert_eq!(fake.input(3)[0], json!(["tab", "t9"]));
                assert_eq!(fake.input(3)[1], open);
            }
            // The tab is gone, so the active one never changed.
            let fake = Fake::new(
                "",
                &[
                    format!("[{TABS}]"),
                    failed("Tab ID 4 not found"),
                    format!("[{},{TABS},{NO_DIALOG}]", ok("{}")),
                ],
            );
            let state = resumed(&fake, 110, "https://one.example/").await;
            assert_eq!(state["resumed"], false);
            assert_eq!(fake.input(3)[0], open);
        }

        #[tokio::test]
        async fn open_and_new_tab_load_a_url_that_a_tab_already_shows() {
            let url = "https://one.example/";
            let answer = format!("[{},{TABS},{NO_DIALOG}]", ok("{}"));
            let fake = Fake::new("", &[answer]);
            let opened = fake.run(111, json!({"type": "open", "url": url})).await;
            assert!(opened.is_ok_and(|(text, _)| !text.contains("resumed")));
            assert_eq!(fake.input(1)[0], json!(["open", url]));

            let answer = format!("[{},{},{TABS},{NO_DIALOG}]", ok("{}"), ok("{}"));
            let fake = Fake::new("", &[format!("[{TABS}]"), answer]);
            let opened = fake.run(111, json!({"type": "new_tab", "url": url})).await;
            assert!(opened.is_ok());
            assert_eq!(fake.input(2)[0], json!(["tab", "new"]));
            assert_eq!(fake.input(2)[1], json!(["open", url]));
        }

        #[tokio::test]
        async fn a_new_tab_without_a_page_is_closed_and_the_previous_one_active_again() {
            let blank = ok(r#"{"tabs":[
                {"tabId":"t4","url":"https://one.example/","active":false},
                {"tabId":"t9","url":"https://two.example/","active":false},
                {"tabId":"t12","url":"about:blank","active":true}]}"#);
            let aborted = r#"{"success":false,"error":"Navigation failed: net::ERR_ABORTED"}"#;
            let answers = [
                format!("[{TABS}]"),
                format!("[{},{aborted}]", ok("{}")),
                format!("[{blank}]"),
                format!("[{},{}]", ok("{}"), ok("{}")),
            ];
            let action = json!({"type": "new_tab", "url": "https://one.example/file.zip"});
            let fake = Fake::new("", &answers);
            assert_eq!(fake.run(129, action.clone()).await, Err(NOT_A_PAGE));
            // Not the last one of the list, but the one that was active.
            assert_eq!(
                fake.input(4),
                json!([["tab", "close", "t12"], ["tab", "t9"]])
            );

            // Nothing is claimed about a tab that could not be restored.
            let fake = Fake::new("", &answers[..3]);
            assert_eq!(fake.run(129, action.clone()).await, Err(NO_PAGE));
            let fake = Fake::new("", &[&answers[..2], &answers[..1]].concat());
            assert_eq!(fake.run(129, action).await, Err(NO_PAGE));
            assert_eq!(fake.read("starts"), "xxx");
        }

        #[tokio::test]
        async fn enter_and_escape_answer_a_dialog() {
            let blocked = failed(
                "A JavaScript confirm dialog is blocking the page: \"Pay?\". Resolve it with \
                 `dialog accept` or `dialog dismiss`, then retry `press`.",
            );
            let answered = format!("[{},{TABS},{NO_DIALOG}]", ok("{}"));
            for (key, response) in [("Enter", "accept"), ("Escape", "dismiss")] {
                let fake = Fake::new("", &[blocked.clone(), answered.clone()]);
                let pressed = fake.run(104, json!({"type": "press", "key": key})).await;
                assert!(pressed.is_ok());
                assert_eq!(fake.input(2)[0], json!(["dialog", response]));
            }
            let fake = Fake::new("", &[blocked]);
            let pressed = fake.run(104, json!({"type": "press", "key": "a"})).await;
            assert_eq!(pressed, Err(DIALOG));
        }

        #[tokio::test]
        async fn failures_are_fixed_messages() {
            for (answer, message) in [
                (failed("Unknown ref: e3 secret"), NO_ELEMENT),
                (failed("Navigation failed: net::ERR secret"), NO_PAGE),
                (
                    failed("Navigation failed: net::ERR_NAME_NOT_RESOLVED"),
                    NO_NAME,
                ),
                (
                    failed("Navigation failed: net::ERR_CONNECTION_REFUSED"),
                    REFUSED,
                ),
                (
                    failed("Navigation failed: net::ERR_CONNECTION_RESET"),
                    DROPPED,
                ),
                (
                    failed("Navigation failed: net::ERR_CONNECTION_TIMED_OUT"),
                    NO_ANSWER,
                ),
                (
                    failed("Navigation failed: net::ERR_CERT_DATE_INVALID"),
                    BAD_CERTIFICATE,
                ),
                (
                    failed("Navigation failed: net::ERR_BLOCKED_BY_ADMINISTRATOR"),
                    NOT_ALLOWED,
                ),
                (failed("Navigation failed: net::ERR_ABORTED"), NOT_A_PAGE),
                (failed("Wait timed out after 300ms"), NOT_APPEARED),
                (
                    failed("option_not_found: No option matched [\"secret\"]"),
                    NO_OPTION,
                ),
                (
                    failed("ambiguous: Multiple options matched \"secret\""),
                    AMBIGUOUS,
                ),
                (
                    failed("not_editable: select target is not a <select>"),
                    NOT_SELECT,
                ),
                (
                    failed("not_editable: Element @e1 (<button>) cannot be filled"),
                    NOT_EDITABLE,
                ),
                (
                    failed("not_checkable: Element <button> is not a checkbox"),
                    NOT_CHECKABLE,
                ),
                (
                    failed("disabled: select target <select> is disabled"),
                    DISABLED,
                ),
                (
                    failed("Element '@e3' is disabled, so the click would not reach it"),
                    DISABLED,
                ),
                (
                    failed("Could not locate element with role=button name=secret"),
                    LOST,
                ),
                (
                    failed("Stale ref for role=button name=secret cannot be recovered: x"),
                    SEVERAL,
                ),
                (failed("Auto-launch failed: secret"), UNAVAILABLE),
                (failed("secret"), FAILED),
                (
                    r#"{"success":false,"error":"secret"}"#.to_owned(),
                    UNAVAILABLE,
                ),
                ("[]".to_owned(), FAILED),
            ] {
                let fake = Fake::new("", &[answer]);
                let clicked = fake.run(105, json!({"type": "click", "ref": "@e3"})).await;
                assert_eq!(clicked, Err(message));
            }
        }

        #[tokio::test]
        async fn a_hung_command_ends_at_the_limit_and_frees_the_bot() {
            let hung = Fake::new("exec sleep 60", &[]);
            let limit = Duration::from_millis(200);
            let result = hung
                .browser
                .run(106, &Action::Read { offset: 0 }, limit)
                .await;
            assert_eq!(result, Err(SLOW));
            let page = ok(r#"{"finalUrl":"https://one.example/","content":"Hello"}"#);
            let fake = Fake::new("", &[format!("[{},{page}]", ok("{}"))]);
            let (text, _) = fake.run(106, json!({"type": "read"})).await.expect("read");
            assert_eq!(text, "url: https://one.example/\n\nHello");
        }
    }
}
