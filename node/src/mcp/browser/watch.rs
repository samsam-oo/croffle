//! The live view: the newest picture of the tab a bot's browser shows.
//!
//! `{"type":"watch","seen":"…"}` is for the viewer alone and is not offered to
//! the AI. It answers `{"seen":"…","url":"…","tabs":[…]}`, `url` and `tabs` as
//! for `frame`, as soon as there is a picture other than the one that the
//! token `seen` names, with that picture as a JPEG in the page's own pixels.
//! It answers without a picture when only the URL or the tabs changed, and
//! after [`ANSWER`] in any case. An empty, unknown or outdated token gets the
//! current picture at once. There is no queue: whoever is slow misses
//! pictures, never the last one. `back` and `forward` in the answer say
//! whether the tab in the picture can go there, and are left out when that is
//! not known.
//!
//! With `"tab":"…"`, the `id` of a tab in the answer, it looks at that one,
//! also while another is active, and `shown` in the answer is its `id`. That
//! changes neither which tab is active nor what any page believes of itself.
//! For a tab that is active or gone the call is one without `tab`.
//!
//! `{"type":"thumbnail","tab":"…"}`, for the viewer alone as well, answers
//! `{"tab":"…"}` with one JPEG of that tab, active or not. It works on a
//! browser that somebody watched, never starts one, and fails after
//! [`THUMBNAIL`], as while a dialog blocks the page.
//!
//! All `watch` calls for one bot share one [`Capture`], which the first starts
//! and which ends [`LINGER`] after the last. It uses the loopback debugger
//! connection that Chrome has anyway, for a fixed screencast of the active
//! tab, screenshots of the others somebody looks at, and the news about tabs
//! and dialogs that go with it. No page, tool or viewer chooses a request, and
//! pictures and addresses are never logged.
//!
//! A call waits for neither `order` nor `state`, so pictures go on while an
//! action runs. One that starts after an action ended never gets a picture or
//! a tab list from before that end ([`Cast::ended`]).
//!
//! Which tab is active only agent-browser says. The capture reads the lists
//! that actions get anyway, and asks for one itself when a page opened or
//! closed a tab, and every [`KEEP`], which also keeps agent-browser from
//! closing a browser that somebody watches. URLs and titles come from Chrome,
//! which is asked for them after every action and every [`TITLES_AGAIN`].
//!
//! Chrome casts what it paints, up to 60 times a second and at most two
//! pictures ahead of their acknowledgement. Late acknowledgements set the
//! [`PACE`], but Chrome drops what it paints meanwhile, the end of an
//! animation included. A cast that starts over always begins with the current
//! picture, also of a page that a dialog blocks. So it does once such a page
//! has come to rest, and after an action that changed nothing. Chrome casts no
//! hidden tab; should the active one be hidden, a screenshot takes its place.
//!
//! Any other tab is hidden, and is shown by one screenshot after another
//! ([`POLL`]), during which it paints but stays hidden to itself. Chrome paints
//! a hidden page at most once a second, or not at all when nothing on it
//! moves, and has the screenshot wait for that; not so while it has a cast. So
//! the tab gets one too, whose pictures are never acknowledged: a few come
//! when it begins, also of a page that a dialog blocks, and then no more.
//!
//! The session with a tab has a part in its `navigator.platform` like any
//! other, see [`super::identity`]: it gives the same values and, after it
//! ended, has them restored. It never answers a dialog; ending does not close
//! one either.

use std::borrow::Cow;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::convert::Infallible;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::sync::{Notify, watch};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, sleep, sleep_until, timeout};
use url::Url;

use super::cdp::{Connection, endpoint};
use super::identity::PAGE_OVERRIDE;
use super::zoom::jpeg_size;
use super::{
    BAD_TAB, Browser, CLOSED, FAILED, LIMIT, QUALITY, SLOW, Tab, Turn, UNAVAILABLE, dialog, is_id,
    page, tabs,
};
use crate::wire::image_mime;

/// Longest a call waits for something new.
const ANSWER: Duration = Duration::from_secs(1);
/// Longest a call without a valid token waits for a page that has been shown
/// before. The first picture may take as long as an action, since the browser
/// may have to start.
const PATIENCE: Duration = Duration::from_secs(5);
/// Time without a call after which the capture ends, and how often it looks.
const LINGER: Duration = Duration::from_secs(3);
const LOOK: Duration = Duration::from_millis(500);
/// Between two acknowledgements, so about 30 pictures a second.
const PACE: Duration = Duration::from_millis(33);
/// Without another picture for this long, the page has come to rest.
const REST: Duration = Duration::from_millis(100);
/// Time for Chrome to paint what an action did, before it is asked to.
const PAINT: Duration = Duration::from_millis(45);
/// Time for a page to get its new size. Until then Chrome may still cast the
/// old one, on which a click would land elsewhere.
const RESIZE: Duration = Duration::from_millis(500);
/// Time for a cast to begin, before a screenshot is taken instead.
const BEGIN: Duration = Duration::from_millis(250);
/// Between a screenshot of a hidden tab and the next, so about 3 a second.
const POLL: Duration = Duration::from_millis(200);
/// Time for such a screenshot, before the cast starts over and another one is
/// taken: a page that goes to another site loses it. Doubled each time, up to
/// [`MAX_DOUBLED`] times. After that only the cast starts over, since a page
/// with a dialog keeps all of them waiting.
const STUCK: Duration = Duration::from_secs(1);
const MAX_DOUBLED: u32 = 2;
/// Longest a `thumbnail` takes.
const THUMBNAIL: Duration = Duration::from_secs(3);
/// Between two looks at the titles and URLs, after news of one and without:
/// Chrome does not tell of every change.
const TITLES: Duration = Duration::from_millis(100);
const TITLES_AGAIN: Duration = Duration::from_secs(1);
/// Longest that a new active tab is kept back for its picture.
const HOLD: Duration = Duration::from_secs(1);
/// agent-browser notices within about 100 ms that a page opened or closed a
/// tab, unless it is busy or that tab still loads.
const NOTICE: Duration = Duration::from_millis(60);
const NOTICE_AGAIN: Duration = Duration::from_millis(500);
/// Between two tab lists without another reason. Far below
/// [`super::IDLE_MS`].
const KEEP: Duration = Duration::from_secs(60);
/// Before another attempt after the browser did not start or went away.
const RETRY_MIN: Duration = Duration::from_millis(250);
const RETRY_MAX: Duration = Duration::from_secs(5);
/// Time for Chrome to take a connection, and to end a session.
const CONNECT: Duration = Duration::from_secs(2);

/// Longest token, in bytes.
const MAX_SEEN: usize = 64;
/// The engine knows a browser from before `tab` by it.
const BAD_SEEN: &str = "seen must be the text of at most 64 bytes from the last answer, or empty";

/// What only a viewer asks for, while anything else may run.
#[derive(Debug, PartialEq)]
pub(super) enum Look<'a> {
    Watch { seen: &'a str, tab: Option<&'a str> },
    Thumbnail(&'a str),
}

/// The look that an action is, `None` for any other action.
pub(super) fn request(fields: &Map<String, Value>) -> Option<Result<Look<'_>, &'static str>> {
    let tab = fields.get("tab").map(|tab| {
        let tab = tab.as_str().filter(|tab| is_id(tab));
        tab.ok_or(BAD_TAB)
    });
    match fields.get("type")?.as_str()? {
        "watch" => {
            let known = 2 + usize::from(tab.is_some());
            let seen = fields.get("seen").and_then(Value::as_str);
            let seen = seen
                .filter(|seen| seen.len() <= MAX_SEEN && fields.len() == known)
                .ok_or(BAD_SEEN);
            Some(seen.and_then(|seen| {
                let tab = tab.transpose()?;
                Ok(Look::Watch { seen, tab })
            }))
        }
        "thumbnail" => {
            let tab = tab.filter(|_| fields.len() == 2).unwrap_or(Err(BAD_TAB));
            Some(tab.map(Look::Thumbnail))
        }
        _ => None,
    }
}

/// What a caller has: the picture and the page data of one capture.
#[derive(Clone, Copy)]
struct Token {
    epoch: u64,
    picture: u64,
    page: u64,
}

impl Token {
    fn parse(seen: &str) -> Option<Self> {
        let mut parts = seen.splitn(3, '.');
        Some(Self {
            epoch: u64::from_str_radix(parts.next()?, 16).ok()?,
            picture: parts.next()?.parse().ok()?,
            page: parts.next()?.parse().ok()?,
        })
    }
}

/// What everything that runs in a bot's browser tells the capture. It is kept
/// without one too, so that a capture can begin while an action runs.
#[derive(Clone, Default)]
struct Known {
    endpoint: Option<Url>,
    tabs: Vec<Tab>,
    /// The message of the open dialog.
    dialog: Option<String>,
    /// When `tabs` was right.
    listed: Option<Instant>,
    /// When the last action ended.
    ended: Option<Instant>,
    /// What an action made the size of the page, and when.
    size: Option<((u64, u64), Instant)>,
    /// What [`super::identity`] gives every page, and how to have it restored.
    identity: Option<(Arc<Value>, Arc<Notify>)>,
}

/// The newest of everything.
#[derive(Default)]
struct Shown {
    /// Of the capture, never 0.
    epoch: u64,
    /// Numbers the pictures and pages of all tabs, so that none has that of
    /// another.
    count: u64,
    active: View,
    /// The other tabs that somebody looks at, by their ID, each once it has a
    /// picture.
    others: BTreeMap<String, View>,
    /// Why there is no browser.
    failure: Option<&'static str>,
}

/// What there is to see of one tab.
#[derive(Default)]
struct View {
    picture: Option<Picture>,
    /// The JSON object with `url` and `tabs`, and its number.
    page: String,
    number: u64,
    /// When `page` was right.
    listed: Option<Instant>,
}

struct Picture {
    /// Given by [`View::update`].
    number: u64,
    target: String,
    image: Vec<u8>,
    /// When it showed the page, or later.
    taken: Instant,
}

impl Picture {
    fn new(target: &str, image: &[u8], taken: Instant) -> Option<Self> {
        Some(Self {
            number: 0,
            target: target.to_owned(),
            image: STANDARD.decode(image).ok()?,
            taken,
        })
    }
}

impl Shown {
    /// The text for a caller that has `picture` of `view` from now on.
    fn text(&self, view: &View, picture: u64) -> String {
        let page = view.page.strip_prefix('{').unwrap_or("}");
        format!(
            "{{\"seen\":\"{:016x}.{picture}.{}\",{page}",
            self.epoch, view.number
        )
    }

    /// What a caller that wants `tab` gets, which is among the `known` ones
    /// unless it is gone. `None` until there is something of it.
    fn view(&self, tab: Option<&str>, known: &[Tab]) -> Option<&View> {
        let Some(tab) = tab.and_then(|id| known.iter().find(|tab| tab.id == id)) else {
            return Some(&self.active);
        };
        let view = if tab.active {
            &self.active
        } else {
            self.others.get(&tab.id)?
        };
        // It may still be of the tab that was active before.
        let picture = view.picture.as_ref();
        picture
            .is_none_or(|picture| picture.target == tab.target)
            .then_some(view)
    }
}

impl View {
    fn update(
        &mut self,
        page: String,
        listed: Option<Instant>,
        picture: Option<Picture>,
        count: &mut u64,
    ) {
        self.listed = listed;
        if self.page != page {
            *count += 1;
            self.number = *count;
            self.page = page;
        }
        match (&mut self.picture, picture) {
            (Some(last), Some(picture))
                if last.target == picture.target && last.image == picture.image =>
            {
                last.taken = last.taken.max(picture.taken);
            }
            (last, Some(picture)) => {
                *count += 1;
                *last = Some(Picture {
                    number: *count,
                    ..picture
                });
            }
            (_, None) => {}
        }
    }
}

/// The calls that want something.
#[derive(Default)]
struct Calls {
    running: usize,
    /// When the last one ended.
    left: Option<Instant>,
}

impl Calls {
    fn end(&mut self) {
        self.running -= 1;
        self.left = Some(Instant::now());
    }

    /// Whether there was none for [`LINGER`].
    fn over(&self) -> bool {
        self.running == 0 && self.left.is_none_or(|left| left.elapsed() >= LINGER)
    }
}

#[derive(Default)]
struct Run {
    calls: Calls,
    task: Option<JoinHandle<()>>,
}

/// The live view of one bot's browser.
#[derive(Default)]
pub(super) struct Cast {
    known: watch::Sender<Known>,
    shown: watch::Sender<Shown>,
    /// The IDs that calls name as `tab`, also of tabs that are active or gone.
    /// Only a new or a missing one counts as a change.
    wanted: watch::Sender<BTreeMap<String, Calls>>,
    run: Mutex<Run>,
}

impl Cast {
    fn run(&self) -> MutexGuard<'_, Run> {
        self.run.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A Chrome that agent-browser runs.
    pub(super) fn found(&self, endpoint: Url, tabs: Vec<Tab>, status: Option<&Value>) {
        self.known.send_modify(|known| {
            known.endpoint = Some(endpoint);
            known.tabs = tabs;
            known.dialog = status.and_then(dialog).map(str::to_owned);
            known.listed = Some(Instant::now());
        });
    }

    pub(super) fn identify(&self, identity: Option<Arc<Value>>, restore: &Arc<Notify>) {
        self.known.send_modify(|known| {
            known.identity = identity.map(|identity| (identity, restore.clone()));
        });
    }

    /// The tabs as they were listed last.
    pub(super) fn tabs(&self) -> Vec<Tab> {
        self.known.borrow().tabs.clone()
    }

    /// The tabs and, if asked for as well, the answer to `dialog status`.
    pub(super) fn listed(&self, tabs: &[Tab], status: Option<&Value>) {
        self.list(tabs.to_vec(), status, Instant::now());
    }

    fn list(&self, tabs: Vec<Tab>, status: Option<&Value>, at: Instant) {
        self.known.send_if_modified(|known| {
            let newer = !tabs.is_empty() && known.listed.is_none_or(|listed| listed <= at);
            if newer {
                known.tabs = tabs;
                known.listed = Some(at);
                if let Some(status) = status {
                    known.dialog = dialog(status).map(str::to_owned);
                }
            }
            newer
        });
    }

    /// An action ended, before its caller hears of it. After a `clean` one the
    /// tabs are those it listed last; else they are asked for.
    pub(super) fn ended(&self, clean: bool) {
        self.known.send_modify(|known| {
            let now = Instant::now();
            known.ended = Some(now);
            if clean && known.listed.is_some() {
                known.listed = Some(now);
            }
        });
    }

    /// An action, now at its end, changed the page to these pixels.
    pub(super) fn resized(&self, size: (u64, u64)) {
        self.known
            .send_modify(|known| known.size = Some((size, Instant::now())));
        self.ended(true);
    }

    /// Gives the newest picture of the active tab to `read`.
    pub(super) fn picture<T>(&self, read: impl FnOnce(&[u8]) -> T) -> Option<T> {
        let shown = self.shown.borrow();
        let picture = shown.active.picture.as_ref();
        picture.map(|picture| read(&picture.image))
    }

    /// Ends the capture at once.
    pub(super) async fn close(&self) {
        let task = self.run().task.take();
        if let Some(task) = task {
            task.abort();
            // Cancelled, which was the point.
            let _cancelled = task.await;
        }
    }

    /// Forgets the tabs that nobody has looked at for [`LINGER`], and resolves
    /// when that is so for the browser. The next call then starts another
    /// capture.
    async fn unwatched(&self) {
        loop {
            sleep(LOOK).await;
            self.wanted.send_if_modified(|wanted| {
                let before = wanted.len();
                wanted.retain(|_, calls| !calls.over());
                wanted.len() < before
            });
            let mut run = self.run();
            if run.calls.over() {
                run.task = None;
                self.shown.send_replace(Shown::default());
                return;
            }
        }
    }
}

/// Keeps the capture running, and `tab` in it, during a call.
struct Watcher<'a> {
    cast: &'a Cast,
    tab: Option<&'a str>,
}

impl<'a> Watcher<'a> {
    fn join(browser: &Browser, bot: i64, tab: Option<&'a str>, turn: &'a Arc<Turn>) -> Self {
        if let Some(tab) = tab {
            turn.cast.wanted.send_if_modified(|wanted| {
                let before = wanted.len();
                wanted.entry(tab.to_owned()).or_default().running += 1;
                wanted.len() > before
            });
        }
        let mut run = turn.cast.run();
        run.calls.running += 1;
        if run.task.as_ref().is_none_or(JoinHandle::is_finished) {
            let mut random = [0; 8];
            // Without randomness, tokens of an earlier process could count.
            let _filled = getrandom::fill(&mut random);
            turn.cast.shown.send_replace(Shown {
                epoch: u64::from_be_bytes(random).max(1),
                ..Shown::default()
            });
            run.task = Some(tokio::spawn(capture(browser.clone(), bot, turn.clone())));
        }
        Self {
            cast: &turn.cast,
            tab,
        }
    }
}

impl Drop for Watcher<'_> {
    fn drop(&mut self) {
        self.cast.run().calls.end();
        if let Some(tab) = self.tab {
            self.cast.wanted.send_if_modified(|wanted| {
                if let Some(calls) = wanted.get_mut(tab) {
                    calls.end();
                }
                false
            });
        }
    }
}

impl Browser {
    /// Answers one `watch`, see the module.
    pub(super) async fn watch(
        &self,
        bot: i64,
        seen: &str,
        tab: Option<&str>,
        turn: &Arc<Turn>,
    ) -> Result<(String, Vec<u8>), &'static str> {
        let start = Instant::now();
        let seen = Token::parse(seen);
        let ended = turn.cast.known.borrow().ended;
        let _watcher = Watcher::join(self, bot, tab, turn);
        let mut shown = turn.cast.shown.subscribe();
        loop {
            let until = {
                let shown = shown.borrow_and_update();
                let view = shown.view(tab, &turn.cast.known.borrow().tabs);
                let seen = seen.filter(|seen| seen.epoch == shown.epoch);
                if let Some(view) = view.filter(|view| view.listed >= ended) {
                    if let Some(picture) = &view.picture
                        && seen.is_none_or(|seen| seen.picture != picture.number)
                        && ended.is_none_or(|ended| picture.taken >= ended)
                    {
                        return Ok((shown.text(view, picture.number), picture.image.clone()));
                    }
                    if let Some(seen) = seen.filter(|seen| seen.page != view.number) {
                        return Ok((shown.text(view, seen.picture), Vec::new()));
                    }
                }
                let limit = if seen.is_some() || shown.failure.is_some() {
                    ANSWER
                } else if shown.active.picture.is_none() {
                    LIMIT
                } else {
                    PATIENCE
                };
                if start.elapsed() >= limit {
                    return match (seen, view) {
                        (Some(seen), Some(view)) => {
                            Ok((shown.text(view, seen.picture), Vec::new()))
                        }
                        _ => Err(shown.failure.unwrap_or(SLOW)),
                    };
                }
                start + limit
            };
            tokio::select! {
                _ = shown.changed() => {}
                () = sleep_until(until) => {}
            }
        }
    }
}

/// Answers one `thumbnail`, see the module.
pub(super) async fn thumbnail(tab: &str, turn: &Turn) -> Result<(String, Vec<u8>), &'static str> {
    let (endpoint, target, identity) = {
        let known = turn.cast.known.borrow();
        let listed = known.tabs.iter().find(|listed| listed.id == tab);
        let target = listed.map(|tab| tab.target.clone()).ok_or(CLOSED)?;
        let endpoint = known.endpoint.clone().ok_or(UNAVAILABLE)?;
        (endpoint, target, known.identity.clone())
    };
    let opened = timeout(CONNECT, Connection::open(&endpoint)).await;
    let mut chrome = opened.ok().flatten().ok_or(UNAVAILABLE)?;
    let params = json!({"targetId": target, "flatten": true});
    let joined = chrome.call(None, "Target.attachToTarget", params);
    let joined = timeout(CONNECT, joined).await.ok().flatten();
    let session = joined
        .as_ref()
        .and_then(|joined| joined["sessionId"].as_str());
    let session = session.ok_or(CLOSED)?;
    let platform = identity.as_ref().map(|(platform, _)| platform.as_ref());
    let image = timeout(THUMBNAIL, shoot(&mut chrome, session, platform)).await;
    // The end of the connection ends the session as well, only later.
    let left = json!({"sessionId": session});
    let _left = timeout(CONNECT, chrome.call(None, "Target.detachFromTarget", left)).await;
    if let Some((_, restore)) = &identity {
        restore.notify_one();
    }
    let image = image.map_err(|_| SLOW)?.ok_or(FAILED)?;
    Ok((json!({"tab": tab}).to_string(), image))
}

/// One screenshot of a tab that may be hidden, for which it needs a cast.
async fn shoot(
    chrome: &mut Connection,
    session: &str,
    identity: Option<&Value>,
) -> Option<Vec<u8>> {
    let jpeg = json!({"format": "jpeg", "quality": QUALITY});
    // Nothing waits for these answers, as in a capture.
    chrome
        .send(Some(session), "Page.enable", &json!({}))
        .await?;
    if let Some(identity) = identity {
        chrome.send(Some(session), PAGE_OVERRIDE, identity).await?;
    }
    chrome
        .send(Some(session), "Page.startScreencast", &jpeg)
        .await?;
    let shot = chrome
        .call(Some(session), "Page.captureScreenshot", jpeg)
        .await?;
    STANDARD.decode(shot["data"].as_str()?).ok()
}

/// Keeps `turn.cast.shown` up to date until nobody watches.
async fn capture(browser: Browser, bot: i64, turn: Arc<Turn>) {
    let mut last = None;
    tokio::select! {
        never = follow(&browser, bot, &turn, &mut last) => match never {},
        () = turn.cast.unwatched() => {}
    }
    if let Some(capture) = last {
        // Chrome may be gone or stuck. The end of the connection is enough
        // for it to stop.
        let _left = timeout(CONNECT, capture.leave()).await;
    }
}

/// Connects to one Chrome after another. The latest one is `last`.
async fn follow<'a>(
    browser: &Browser,
    bot: i64,
    turn: &'a Turn,
    last: &mut Option<Capture<'a>>,
) -> Infallible {
    let browser = Arc::new(browser.clone());
    let mut pause = RETRY_MIN;
    loop {
        match connect(&browser, bot, turn).await {
            Ok(chrome) => {
                let start = Instant::now();
                let capture = Capture::new(browser.clone(), bot, &turn.cast, chrome);
                let _ended = last.insert(capture).run().await;
                if start.elapsed() > RETRY_MAX {
                    pause = RETRY_MIN;
                }
            }
            Err(message) => turn.cast.shown.send_modify(|shown| {
                shown.failure = Some(message);
            }),
        }
        sleep(pause).await;
        pause = (pause * 2).min(RETRY_MAX);
    }
}

/// Connects to the bot's Chrome: the known one, which works while an action
/// runs, or else the one that agent-browser names, starting it if needed.
async fn connect(browser: &Browser, bot: i64, turn: &Turn) -> Result<Connection, &'static str> {
    let cast = &turn.cast;
    let mut known = cast.known.subscribe();
    let mut ask = std::pin::pin!(async {
        // Like an action, so that two never start one browser together.
        let (_state, _acting) = browser.enter(bot, turn).await;
        let commands = [
            json!(["tab", "list"]),
            json!(["get", "cdp-url"]),
            json!(["dialog", "status"]),
        ];
        let mut answers = timeout(LIMIT, browser.batch(bot, &commands, 2))
            .await
            .map_err(|_| SLOW)??;
        let endpoint = endpoint(&answers[1]).ok_or(FAILED)?;
        cast.found(endpoint, tabs(&mut answers[0]), answers.get(2));
        Ok::<_, &'static str>(())
    });
    let mut asked = false;
    loop {
        let endpoint = known.borrow_and_update().endpoint.clone();
        if let Some(endpoint) = endpoint {
            if let Ok(Some(chrome)) = timeout(CONNECT, Connection::open(&endpoint)).await {
                return Ok(chrome);
            }
            // That Chrome is gone, and its tabs with it.
            cast.known.send_if_modified(|known| {
                let same = known.endpoint.as_ref() == Some(&endpoint);
                if same {
                    known.endpoint = None;
                    known.tabs.clear();
                    known.dialog = None;
                }
                same
            });
        }
        if asked {
            return Err(UNAVAILABLE);
        }
        tokio::select! {
            answer = &mut ask => {
                answer?;
                asked = true;
            }
            _ = known.changed() => {}
        }
    }
}

/// Whatever Chrome sends, reduced to what matters here. The picture stays
/// where it is.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Message<'a> {
    id: u64,
    #[serde(borrow)]
    method: Cow<'a, str>,
    #[serde(borrow)]
    session_id: Cow<'a, str>,
    #[serde(borrow)]
    params: Event<'a>,
    #[serde(borrow)]
    result: Answer<'a>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Event<'a> {
    #[serde(borrow)]
    data: Cow<'a, str>,
    metadata: Metadata,
    /// The number of a picture or the name of a session.
    session_id: Value,
    visible: bool,
    target_id: String,
    target_info: Target,
    r#type: String,
    message: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Metadata {
    /// Seconds since 1970.
    timestamp: f64,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Target {
    target_id: String,
    title: String,
    url: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Answer<'a> {
    #[serde(borrow)]
    data: Cow<'a, str>,
    session_id: String,
    target_infos: Vec<Target>,
    current_index: Option<usize>,
    #[serde(borrow)]
    entries: Vec<Visited<'a>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Visited<'a> {
    #[serde(borrow)]
    url: Cow<'a, str>,
}

/// Whether a tab at `at` of the pages it `visited` can go back and forward.
/// The blank page that agent-browser opens a tab with is none to go back to.
fn history(at: usize, visited: &[Visited<'_>]) -> (bool, bool) {
    let blank = visited
        .first()
        .is_some_and(|first| first.url == "about:blank");
    (at > usize::from(blank), at + 1 < visited.len())
}

/// The session with a tab that is seen.
struct Session {
    id: String,
    target: String,
    /// Only for a tab that is not the active one.
    poll: Option<Poll>,
    /// Whether the tab can go back and forward, once Chrome said so, and the
    /// request for it.
    history: Option<(bool, bool)>,
    recalling: Option<u64>,
    /// When the cast last began, and the request until it is answered. What
    /// comes before the answer belongs to the cast before.
    began: Instant,
    beginning: Option<u64>,
    /// When to acknowledge which picture.
    due: VecDeque<(Instant, Value)>,
    next: Instant,
    /// Chrome may have dropped a picture.
    dropped: bool,
    /// When the page counts as at rest.
    rest: Option<Instant>,
    /// When to take a screenshot, for want of a picture.
    missing: Option<Instant>,
    /// The request for the latest one and when it was sent, until it is
    /// answered.
    shot: Option<(u64, Instant)>,
}

struct Poll {
    /// When to take the next screenshot, or to give up on the one under way.
    due: Instant,
    /// How many in a row were given up.
    missed: u32,
}

impl Poll {
    fn now() -> Self {
        Self {
            due: Instant::now(),
            missed: 0,
        }
    }
}

impl Session {
    fn new(id: String, target: String, poll: Option<Poll>) -> Self {
        let now = Instant::now();
        Self {
            id,
            target,
            poll,
            history: None,
            recalling: None,
            began: now,
            beginning: None,
            due: VecDeque::new(),
            next: now,
            dropped: false,
            rest: None,
            missing: None,
            shot: None,
        }
    }

    /// Starts the cast, or starts it over.
    async fn begin(&mut self, chrome: &mut Connection) -> Option<()> {
        chrome
            .send(Some(&self.id), "Page.stopScreencast", &json!({}))
            .await?;
        self.began = Instant::now();
        let jpeg = json!({"format": "jpeg", "quality": QUALITY});
        let id = chrome
            .send(Some(&self.id), "Page.startScreencast", &jpeg)
            .await?;
        self.beginning = Some(id);
        self.due.clear();
        self.dropped = false;
        self.rest = None;
        self.missing = self.poll.is_none().then_some(self.began + BEGIN);
        Some(())
    }

    async fn shoot(&mut self, chrome: &mut Connection, now: Instant) -> Option<()> {
        let jpeg = json!({"format": "jpeg", "quality": QUALITY});
        let id = chrome
            .send(Some(&self.id), "Page.captureScreenshot", &jpeg)
            .await?;
        self.shot = Some((id, now));
        Some(())
    }

    async fn recall(&mut self, chrome: &mut Connection) -> Option<()> {
        let id = chrome
            .send(Some(&self.id), "Page.getNavigationHistory", &json!({}))
            .await?;
        self.recalling = Some(id);
        Some(())
    }

    /// The picture that the cast sent, unless it belongs to the cast before.
    fn cast_picture(&mut self, event: Event<'_>) -> Option<Picture> {
        if self.beginning.is_some() {
            return None;
        }
        let now = Instant::now();
        if self.poll.is_none() {
            let at = self.next.max(now);
            self.next = at + PACE;
            self.dropped |= at > now;
            self.due.push_back((at, event.session_id));
            self.rest = Some(now + REST);
            self.missing = None;
            self.shot = None;
        }
        // Chrome gives the time of the clock, which may jump. A picture of
        // this cast is never older than the cast.
        let age = Duration::try_from_secs_f64(event.metadata.timestamp)
            .ok()
            .and_then(|taken| SystemTime::now().duration_since(UNIX_EPOCH + taken).ok())
            .unwrap_or_default();
        let taken = now.checked_sub(age).unwrap_or(now).max(self.began);
        Picture::new(&self.target, event.data.as_bytes(), taken)
    }
}

/// One connection to a Chrome.
struct Capture<'a> {
    browser: Arc<Browser>,
    bot: i64,
    cast: &'a Cast,
    news: watch::Receiver<Known>,
    wanted: watch::Receiver<BTreeMap<String, Calls>>,
    chrome: Connection,
    /// The latest titles and URLs.
    targets: BTreeMap<String, Target>,
    /// The target of the active tab.
    active: Option<String>,
    /// With the active tab and the others that somebody looks at.
    sessions: Vec<Session>,
    /// The requests for a session with that tab.
    joining: Vec<(u64, String)>,
    /// The requests to end a session, until it has ended.
    leaving: BTreeSet<u64>,
    /// When to have the page painted that an action left.
    paint: Option<Instant>,
    /// When to ask for titles and URLs, the request, and when the latest that
    /// was answered was sent.
    titles: Instant,
    asking: Option<(u64, Instant)>,
    titled: Option<Instant>,
    /// Until when an active tab without a picture is kept back.
    hold: Option<Instant>,
    /// When to ask for the tabs, and when once more.
    list: Instant,
    list_again: Option<Instant>,
    /// Ends with this connection.
    lists: JoinSet<bool>,
}

impl<'a> Capture<'a> {
    fn new(browser: Arc<Browser>, bot: i64, cast: &'a Cast, chrome: Connection) -> Self {
        Self {
            browser,
            bot,
            cast,
            news: cast.known.subscribe(),
            wanted: cast.wanted.subscribe(),
            chrome,
            targets: BTreeMap::new(),
            active: None,
            sessions: Vec::new(),
            joining: Vec::new(),
            leaving: BTreeSet::new(),
            paint: None,
            titles: Instant::now(),
            asking: None,
            titled: None,
            hold: None,
            list: Instant::now() + KEEP,
            list_again: None,
            lists: JoinSet::new(),
        }
    }

    /// Follows the tabs that are seen until the connection ends.
    async fn run(&mut self) -> Option<()> {
        let mut tabs = pages();
        tabs["discover"] = true.into();
        self.chrome
            .send(None, "Target.setDiscoverTargets", &tabs)
            .await?;
        // Their answer comes before any picture.
        self.ask_titles().await?;
        self.hear().await?;
        loop {
            let due = self.due();
            tokio::select! {
                text = self.chrome.receive() => {
                    if let Ok(message) = serde_json::from_str(&text?) {
                        self.take(message).await?;
                    }
                }
                _ = self.news.changed() => self.hear().await?,
                _ = self.wanted.changed() => self.hear().await?,
                Some(listed) = self.lists.join_next() => {
                    if !matches!(listed, Ok(true)) {
                        self.list = self.list.min(Instant::now() + RETRY_MAX);
                    }
                }
                () = sleep_until(due) => self.tick().await?,
            }
        }
    }

    /// When [`Capture::tick`] has something to do.
    fn due(&self) -> Instant {
        let sessions = self.sessions.iter().flat_map(|session| {
            [
                session.due.front().map(|(at, _)| *at),
                session.rest,
                session.missing,
                session.poll.as_ref().map(|poll| poll.due),
            ]
        });
        [self.paint, self.hold, Some(self.titles)]
            .into_iter()
            .chain(sessions)
            .flatten()
            .fold(self.list, Instant::min)
    }

    async fn tick(&mut self) -> Option<()> {
        let now = Instant::now();
        let passed = |at: Option<Instant>| at.is_some_and(|at| at <= now);
        if self.list <= now {
            self.ask(now);
        }
        if self.titles <= now {
            self.ask_titles().await?;
        }
        if passed(self.hold) {
            self.show(None);
        }
        let painted = passed(self.paint);
        if painted {
            self.paint = None;
        }
        for session in &mut self.sessions {
            if let Some(poll) = &mut session.poll {
                if poll.due <= now {
                    let stuck = session.shot.is_some();
                    let another = !stuck || poll.missed < MAX_DOUBLED;
                    if stuck {
                        poll.missed = (poll.missed + 1).min(MAX_DOUBLED);
                    }
                    poll.due = now + STUCK * (1 << poll.missed);
                    if stuck {
                        session.begin(&mut self.chrome).await?;
                    }
                    if another {
                        session.shoot(&mut self.chrome, now).await?;
                    }
                }
                continue;
            }
            while let Some((at, _)) = session.due.front()
                && *at <= now
                && let Some((_, number)) = session.due.pop_front()
            {
                let number = json!({"sessionId": number});
                self.chrome
                    .send(Some(&session.id), "Page.screencastFrameAck", &number)
                    .await?;
            }
            let mut again = false;
            if passed(session.rest) {
                session.rest = None;
                again = session.dropped;
                self.titles = now;
            }
            if painted {
                let known = self.news.borrow();
                again |= known.ended.is_some_and(|ended| session.began < ended)
                    && outdated(&self.cast.shown.borrow(), &known);
            }
            if again {
                session.begin(&mut self.chrome).await?;
            } else if passed(session.missing) {
                session.missing = None;
                session.shoot(&mut self.chrome, now).await?;
            }
        }
        Some(())
    }

    /// Asks for the titles and URLs, and before that for the histories, so
    /// that both are shown at once.
    async fn ask_titles(&mut self) -> Option<()> {
        let now = Instant::now();
        self.titles = now + TITLES_AGAIN;
        for session in &mut self.sessions {
            session.recall(&mut self.chrome).await?;
        }
        let id = self
            .chrome
            .send(None, "Target.getTargets", &pages())
            .await?;
        self.asking = Some((id, now));
        Some(())
    }

    /// Asks agent-browser for the tabs. That waits for a running action.
    fn ask(&mut self, now: Instant) {
        if !self.lists.is_empty() {
            self.list = now + TITLES;
            return;
        }
        self.list = self.list_again.take().unwrap_or(now + KEEP);
        let (browser, bot) = (self.browser.clone(), self.bot);
        self.lists.spawn(async move {
            let commands = [json!(["tab", "list"]), json!(["dialog", "status"])];
            let Ok(Ok(mut answers)) = timeout(LIMIT, browser.batch(bot, &commands, 1)).await else {
                return false;
            };
            let tabs = tabs(&mut answers[0]);
            super::turn(bot).cast.list(tabs, answers.get(1), now);
            true
        });
    }

    /// A page opened or closed a tab.
    fn notice(&mut self) {
        let now = Instant::now();
        self.list = self.list.min(now + NOTICE);
        self.list_again = Some(now + NOTICE_AGAIN);
    }

    /// Something ran in the browser, or other tabs are looked at.
    async fn hear(&mut self) -> Option<()> {
        let (active, others, stale) = {
            let known = self.news.borrow_and_update();
            if self.titled < known.ended {
                self.titles = Instant::now();
            }
            if outdated(&self.cast.shown.borrow(), &known) {
                self.paint = known.ended.map(|ended| ended + PAINT);
            }
            let active = known.tabs.iter().find(|tab| tab.active);
            let active = active.map(|tab| tab.target.clone());
            let wanted = self.wanted.borrow_and_update();
            let others = others(&known.tabs, &wanted);
            let others: Vec<String> = others.map(|tab| tab.target.clone()).collect();
            (active, others, known.listed < known.ended)
        };
        if stale {
            self.list = Instant::now();
        }
        if let Some(active) = active.filter(|active| !active.is_empty()) {
            self.attend(active, others).await?;
        }
        self.show(None);
        Some(())
    }

    /// Has a session with these tabs and with no other.
    async fn attend(&mut self, active: String, others: Vec<String>) -> Option<()> {
        let seen = |target: &String| *target == active || others.contains(target);
        let left: Vec<Session> = self
            .sessions
            .extract_if(.., |session| !seen(&session.target))
            .collect();
        self.joining.retain(|(_, target)| seen(target));
        for session in left {
            self.end(&session.id).await?;
        }
        for session in &mut self.sessions {
            if session.target != active {
                if session.poll.is_none() {
                    session.poll = Some(Poll::now());
                    session.shot = None;
                    session.begin(&mut self.chrome).await?;
                }
            } else if session.poll.take().is_some() {
                session.shot = None;
                session.begin(&mut self.chrome).await?;
            }
        }
        if self.active.as_ref() != Some(&active) {
            self.active = Some(active.clone());
            self.hold = Some(Instant::now() + HOLD);
        }
        for target in others.into_iter().chain([active]) {
            let joined = self.sessions.iter().any(|session| session.target == target);
            if !joined && self.joining.iter().all(|(_, joining)| *joining != target) {
                self.join(target).await?;
            }
        }
        Some(())
    }

    /// Asks for a session with `target`.
    async fn join(&mut self, target: String) -> Option<()> {
        let params = json!({"targetId": target, "flatten": true});
        let id = self
            .chrome
            .send(None, "Target.attachToTarget", &params)
            .await?;
        self.joining.push((id, target));
        Some(())
    }

    async fn end(&mut self, session: &str) -> Option<()> {
        let session = json!({"sessionId": session});
        let id = self
            .chrome
            .send(None, "Target.detachFromTarget", &session)
            .await?;
        self.leaving.insert(id);
        Some(())
    }

    /// The session `id` with `target` is there. Nothing waits for an answer,
    /// since a page with an open dialog does not give all of them.
    async fn joined(&mut self, id: String, target: String) -> Option<()> {
        self.chrome
            .send(Some(&id), "Page.enable", &json!({}))
            .await?;
        let identity = self.news.borrow().identity.clone();
        if let Some((identity, _)) = identity {
            self.chrome
                .send(Some(&id), PAGE_OVERRIDE, &identity)
                .await?;
        }
        let poll = (self.active.as_ref() != Some(&target)).then(Poll::now);
        let mut session = Session::new(id, target, poll);
        session.recall(&mut self.chrome).await?;
        session.begin(&mut self.chrome).await?;
        self.sessions.push(session);
        Some(())
    }

    async fn take(&mut self, message: Message<'_>) -> Option<()> {
        let Message {
            id,
            method,
            session_id,
            params,
            result,
        } = message;
        if id != 0 {
            return self.answered(id, result).await;
        }
        let session = self
            .sessions
            .iter_mut()
            .find(|session| session.id == session_id);
        let active = session
            .as_ref()
            .is_some_and(|session| session.poll.is_none());
        match method.as_ref() {
            "Page.screencastFrame" => {
                if let Some(picture) = session.and_then(|session| session.cast_picture(params)) {
                    self.show_cast(picture);
                }
            }
            // Every screenshot of a hidden tab says so.
            "Page.screencastVisibilityChanged" if active && !params.visible => self.notice(),
            "Page.javascriptDialogOpening"
                // agent-browser answers the others by itself.
                if active && matches!(params.r#type.as_str(), "confirm" | "prompt") =>
            {
                self.cast
                    .known
                    .send_modify(|known| known.dialog = Some(params.message));
            }
            "Page.javascriptDialogClosed" if active => {
                self.cast.known.send_modify(|known| known.dialog = None);
            }
            "Page.javascriptDialogClosed" => {
                if let Some(poll) = session.and_then(|session| session.poll.as_mut()) {
                    *poll = Poll::now();
                }
            }
            "Target.targetCreated" | "Target.targetInfoChanged" => {
                let target = params.target_info;
                let listed = |id: &str| {
                    let known = self.news.borrow();
                    known.tabs.iter().any(|tab| tab.target == id)
                };
                if listed(&target.target_id) {
                    self.titles = self.titles.min(Instant::now() + TITLES);
                } else if !target.url.starts_with("chrome")
                    && !self.targets.contains_key(&target.target_id)
                {
                    self.notice();
                }
                self.targets.insert(target.target_id.clone(), target);
            }
            "Target.targetDestroyed" => {
                if self.targets.remove(&params.target_id).is_some() {
                    self.notice();
                }
            }
            "Target.detachedFromTarget" => {
                // Only when the tab went away, not when this end left it.
                let before = self.sessions.len();
                self.sessions
                    .retain(|session| params.session_id != session.id.as_str());
                if self.sessions.len() < before {
                    self.notice();
                }
            }
            _ => {}
        }
        Some(())
    }

    async fn answered(&mut self, id: u64, result: Answer<'_>) -> Option<()> {
        if let Some(at) = self.joining.iter().position(|(joining, _)| *joining == id) {
            let (_, target) = self.joining.swap_remove(at);
            if result.session_id.is_empty() {
                // The tab went away.
                self.notice();
                return Some(());
            }
            return self.joined(result.session_id, target).await;
        }
        if !result.session_id.is_empty() {
            // Nobody wanted to see the tab any more before this was there.
            return self.end(&result.session_id).await;
        }
        if self.leaving.remove(&id) {
            self.restore();
        }
        if let Some((_, sent)) = self.asking.take_if(|(asking, _)| *asking == id) {
            let targets = result.target_infos.into_iter();
            self.targets = targets.map(|tab| (tab.target_id.clone(), tab)).collect();
            self.titled = Some(sent);
            self.show(None);
            return Some(());
        }
        let mut news = false;
        for session in &mut self.sessions {
            if session.beginning == Some(id) {
                session.beginning = None;
                return Some(());
            }
            if session.recalling.take_if(|asked| *asked == id).is_some() {
                let at = result.current_index;
                let history = at.map(|at| history(at, &result.entries));
                news = session.history != history && self.asking.is_none();
                session.history = history;
                break;
            }
            if let Some((_, taken)) = session.shot.take_if(|(shot, _)| *shot == id) {
                if let Some(poll) = &mut session.poll {
                    *poll = Poll {
                        due: Instant::now() + POLL,
                        missed: 0,
                    };
                }
                let picture = Picture::new(&session.target, result.data.as_bytes(), taken);
                if picture.is_some() {
                    self.show(picture);
                }
                return Some(());
            }
        }
        // Otherwise the titles come next.
        if news {
            self.show(None);
        }
        Some(())
    }

    fn show_cast(&mut self, picture: Picture) {
        let size = self.news.borrow().size;
        if self.active.as_ref() == Some(&picture.target)
            && size.is_some_and(|(size, at)| {
                at.elapsed() < RESIZE
                    && jpeg_size(&picture.image).is_some_and(|shown| shown != size)
            })
        {
            // Has the cast start over if no other picture follows.
            for session in &mut self.sessions {
                session.dropped |= session.poll.is_none();
            }
            return;
        }
        self.show(Some(picture));
    }

    /// Publishes the page data and, if there is one, a picture. What is no
    /// valid image, or of a tab that nobody looks at, is left out.
    fn show(&mut self, picture: Option<Picture>) {
        let known = self.news.borrow();
        let Some(active) = known.tabs.iter().find(|tab| tab.active) else {
            return;
        };
        let picture = picture.filter(|picture| image_mime(&picture.image).is_some());
        let (mut picture, mut other) = match picture {
            Some(picture) if picture.target != active.target => (None, Some(picture)),
            picture => (picture, None),
        };
        let pictured = picture.is_some() || {
            let shown = self.cast.shown.borrow();
            let last = shown.active.picture.as_ref();
            last.is_some_and(|last| last.target == active.target)
        };
        let held = !pictured && self.hold.is_some_and(|hold| hold > Instant::now());
        if !held {
            self.hold = None;
        }
        // Most pictures are of the active tab, and what is new for the others
        // comes with the titles.
        let all = picture.is_none();
        let mut tabs = known.tabs.clone();
        for tab in &mut tabs {
            if let Some(target) = self.targets.get(&tab.target) {
                if !target.title.is_empty() {
                    tab.title.clone_from(&target.title);
                }
                if !target.url.is_empty() {
                    tab.url.clone_from(&target.url);
                }
            }
        }
        let status = known
            .dialog
            .as_ref()
            .map(|message| json!({"hasDialog": true, "message": message}));
        let page = |shown: &Tab| {
            let session = self
                .sessions
                .iter()
                .find(|session| session.target == shown.target);
            let history = session.and_then(|session| session.history);
            page(&tabs, Some(shown), status.as_ref(), history)
        };
        // Both ways, nothing on a page is older.
        let listed = known.listed.min(self.titled);
        let wanted = self.wanted.borrow();
        self.cast.shown.send_modify(|shown| {
            if !held && let Some(active) = tabs.iter().find(|tab| tab.active) {
                shown.failure = None;
                if !pictured {
                    shown.active.picture = None;
                }
                let picture = picture.take();
                let view = &mut shown.active;
                view.update(page(active), listed, picture, &mut shown.count);
            }
            if !all {
                return;
            }
            shown.others.retain(|id, view| {
                let picture = view.picture.as_ref();
                let of = |tab: &Tab| picture.is_some_and(|picture| picture.target == tab.target);
                others(&tabs, &wanted).any(|tab| tab.id == *id && of(tab))
            });
            for tab in others(&tabs, &wanted) {
                let picture = other.take_if(|picture| picture.target == tab.target);
                let view = match shown.others.entry(tab.id.clone()) {
                    Entry::Occupied(view) => view.into_mut(),
                    Entry::Vacant(none) if picture.is_some() => none.insert(View::default()),
                    Entry::Vacant(_) => continue,
                };
                view.update(page(tab), listed, picture, &mut shown.count);
            }
        });
        if outdated(&self.cast.shown.borrow(), &known) && self.paint.is_none() {
            self.paint = Some(Instant::now() + PAINT);
        }
    }

    /// Has the platform restored that the end of a session wiped.
    fn restore(&self) {
        if let Some((_, restore)) = &self.news.borrow().identity {
            restore.notify_one();
        }
    }

    /// Ends the sessions and waits until they have.
    async fn leave(mut self) -> Option<()> {
        for session in std::mem::take(&mut self.sessions) {
            self.end(&session.id).await?;
        }
        while !self.leaving.is_empty() {
            if let Some(id) = self.chrome.next().await?["id"].as_u64() {
                self.leaving.remove(&id);
            }
        }
        self.restore();
        Some(())
    }
}

/// The tabs that somebody looks at without their being active.
fn others<'a>(
    tabs: &'a [Tab],
    wanted: &'a BTreeMap<String, Calls>,
) -> impl Iterator<Item = &'a Tab> {
    tabs.iter()
        .filter(|tab| !tab.active && !tab.target.is_empty() && wanted.contains_key(&tab.id))
}

/// The filter for tabs alone.
fn pages() -> Value {
    json!({"filter": [{"type": "page"}]})
}

/// Whether the picture is from before the last action ended.
fn outdated(shown: &Shown, known: &Known) -> bool {
    let taken = shown.active.picture.as_ref();
    let taken = taken.map(|picture| picture.taken);
    taken < known.ended
}

#[cfg(all(test, unix))]
mod tests {
    use futures_util::{SinkExt, StreamExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::broadcast;
    use tokio_tungstenite::accept_async;
    use tokio_tungstenite::tungstenite::Message as Frame;

    use super::super::tests::commands::Fake;
    use super::super::{Action, turn};
    use super::*;

    const SOON: Duration = Duration::from_millis(600);

    /// A picture of a page that looks like `look`.
    fn jpeg(look: u8) -> Vec<u8> {
        sized(look, 1_536, 777)
    }

    fn sized(look: u8, width: u16, height: u16) -> Vec<u8> {
        let ([h0, h1], [w0, w1]) = (height.to_be_bytes(), width.to_be_bytes());
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xc0, 0, 8, 8, h0, h1, w0, w1, look];
        jpeg.extend([0xff, 0xd9]);
        jpeg
    }

    /// What the stand-in for Chrome shows and was asked for.
    #[derive(Default)]
    struct Page {
        /// The picture of each tab.
        pictures: BTreeMap<String, Vec<u8>>,
        titles: BTreeMap<String, String>,
        heard: Vec<(String, Value)>,
        /// How many casts began.
        casts: u64,
        /// Tabs that a dialog blocks: they give no screenshot.
        blocked: Vec<String>,
    }

    /// A stand-in for a Chrome with the tabs `a` and `b` and for the
    /// agent-browser that runs it. The session with a tab has its name.
    struct Chrome {
        page: Arc<Mutex<Page>>,
        say: broadcast::Sender<Option<Value>>,
        fake: Fake,
        bot: i64,
    }

    impl Chrome {
        async fn start(bot: i64) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("listen");
            let address = listener.local_addr().expect("address");
            let page = Arc::new(Mutex::new(Page::default()));
            for (tab, look) in [("a", 1), ("b", 2)] {
                let mut page = page.lock().expect("page");
                page.pictures.insert(tab.to_owned(), jpeg(look));
                page.titles.insert(tab.to_owned(), format!("Tab {tab}"));
            }
            let say = broadcast::Sender::new(64);
            tokio::spawn(serve(listener, page.clone(), say.clone()));
            let fake = Fake::new(
                "case $(cat \"$HOME/input$n\") in\n\
                 *cdp-url*) cat \"$HOME/found\";;\n\
                 '[[\"tab\",\"list\"]]') cat \"$HOME/tabs\";;\n\
                 '[[\"tab\",\"list\"],[\"dialog\"'*) cat \"$HOME/list\";;\n\
                 *) cat \"$HOME/acted\";;\nesac; exit",
                &[],
            );
            let chrome = Self {
                page,
                say,
                fake,
                bot,
            };
            chrome.activate("a", &format!("ws://{address}/devtools/browser/test"));
            chrome
        }

        /// Has agent-browser name `active` from now on.
        fn activate(&self, active: &str, endpoint: &str) {
            let ok = |result: Value| json!({"success": true, "result": result});
            let tab = |id: &str| {
                json!({"tabId": format!("t{id}"), "targetId": id, "title": "Early",
                    "url": format!("https://{id}.example/"), "active": id == active})
            };
            let list = ok(json!({"tabs": [tab("a"), tab("b")]}));
            let status = ok(json!({"hasDialog": false}));
            for (name, answers) in [
                (
                    "found",
                    json!([list, ok(json!({"cdpUrl": endpoint})), status]),
                ),
                ("tabs", json!([list])),
                ("list", json!([list, status])),
                ("acted", json!([ok(json!({})), list, status])),
            ] {
                let path = self.fake.dir.path().join(name);
                std::fs::write(path, answers.to_string()).expect("answer");
            }
        }

        fn page(&self) -> MutexGuard<'_, Page> {
            self.page.lock().expect("page")
        }

        fn heard(&self, method: &str) -> Vec<Value> {
            let page = self.page();
            let heard = page.heard.iter().filter(|(heard, _)| heard == method);
            heard.map(|(_, request)| request.clone()).collect()
        }

        fn say(&self, event: Value) {
            self.say.send(Some(event)).expect("running");
        }

        /// The page of `tab` looks like `image` now.
        fn paint(&self, tab: &str, image: &[u8]) {
            let number = {
                let mut page = self.page();
                page.pictures.insert(tab.to_owned(), image.to_vec());
                page.casts
            };
            self.say(painted(tab, number, image));
        }

        /// Waits until calls would get `image`.
        async fn shows(&self, image: &[u8]) {
            let turn = turn(self.bot);
            let shown = async {
                while turn.cast.picture(|shown| shown == image) != Some(true) {
                    sleep(Duration::from_millis(5)).await;
                }
            };
            timeout(SOON, shown).await.expect("shown");
        }

        /// Waits for `count` requests with `method`.
        async fn until(&self, method: &str, count: usize) {
            let asked = async {
                while self.heard(method).len() < count {
                    sleep(Duration::from_millis(5)).await;
                }
            };
            timeout(Duration::from_secs(6), asked).await.expect(method);
        }

        async fn watch(&self, seen: &str) -> (Value, Vec<u8>) {
            self.look(seen, None).await
        }

        async fn look(&self, seen: &str, tab: Option<&str>) -> (Value, Vec<u8>) {
            let turn = turn(self.bot);
            let answer = self.fake.browser.watch(self.bot, seen, tab, &turn).await;
            let (text, image) = answer.expect("answer");
            (serde_json::from_str(&text).expect("json"), image)
        }

        async fn act(&self, action: Value) {
            let action = Action::parse(&action, false).expect("action");
            let done = self.fake.browser.run(self.bot, &action, None, LIMIT).await;
            assert!(done.is_ok(), "{action:?}");
        }
    }

    fn token(answer: &Value) -> &str {
        answer["seen"].as_str().expect("token")
    }

    fn painted(tab: &str, number: u64, image: &[u8]) -> Value {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        json!({"method": "Page.screencastFrame", "sessionId": tab, "params": {
            "data": STANDARD.encode(image), "sessionId": number,
            "metadata": {"timestamp": now.expect("clock").as_secs_f64()}
        }})
    }

    /// Plays Chrome on every connection, and sends what is said. `None` ends
    /// the connections.
    async fn serve(
        listener: TcpListener,
        page: Arc<Mutex<Page>>,
        say: broadcast::Sender<Option<Value>>,
    ) {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(connection(stream, page.clone(), say.subscribe()));
        }
    }

    async fn connection(
        stream: TcpStream,
        page: Arc<Mutex<Page>>,
        mut said: broadcast::Receiver<Option<Value>>,
    ) {
        let mut socket = accept_async(stream).await.expect("handshake");
        loop {
            let says = tokio::select! {
                request = socket.next() => {
                    let Some(Ok(request)) = request else { break };
                    let Ok(request) = serde_json::from_slice(&request.into_data()) else {
                        continue;
                    };
                    answer(&mut page.lock().expect("page"), request)
                }
                event = said.recv() => match event {
                    Ok(Some(event)) => vec![event],
                    _ => break,
                },
            };
            for say in says {
                let _gone = socket.send(Frame::Text(say.to_string().into())).await;
            }
        }
    }

    fn answer(page: &mut Page, request: Value) -> Vec<Value> {
        let method = request["method"].as_str().expect("method").to_owned();
        let session = request["sessionId"].as_str().unwrap_or_default();
        if method == "Page.captureScreenshot" && page.blocked.iter().any(|tab| tab == session) {
            page.heard.push((method, request));
            return Vec::new();
        }
        let result = match method.as_str() {
            "Page.captureScreenshot" => {
                json!({"data": page.pictures.get(session).map(|image| STANDARD.encode(image))})
            }
            // Tab `b` went back once.
            "Page.getNavigationHistory" => {
                let pages = ["about:blank", "https://a.example/", "https://b.example/"];
                let entries = pages.map(|url| json!({"url": url}));
                json!({"currentIndex": 1, "entries": entries[..if session == "b" { 3 } else { 2 }]})
            }
            "Target.attachToTarget" => json!({"sessionId": request["params"]["targetId"]}),
            "Target.getTargets" => {
                let infos = page.titles.iter().map(|(tab, title)| {
                    json!({"targetId": tab, "title": title, "url": format!("https://{tab}.example/")})
                });
                json!({"targetInfos": infos.collect::<Vec<_>>()})
            }
            _ => json!({}),
        };
        let mut says = vec![json!({"id": request["id"], "result": result})];
        if method == "Page.startScreencast" {
            page.casts += 1;
            says.extend(
                page.pictures
                    .get(session)
                    .map(|image| painted(session, page.casts, image)),
            );
        }
        page.heard.push((method, request));
        says
    }

    #[test]
    fn a_token_is_short_and_nothing_else_can_be_asked() {
        let ask = |action: &Value, wanted: Option<Result<Look<'_>, &'static str>>| {
            let fields = action.as_object().expect("object");
            assert_eq!(request(fields), wanted, "{action}");
        };
        for seen in ["", "1.2.3", &"é".repeat(MAX_SEEN / 2)] {
            let mut action = json!({"type": "watch", "seen": seen});
            ask(&action, Some(Ok(Look::Watch { seen, tab: None })));
            action["tab"] = "t2".into();
            let tab = Some("t2");
            ask(&action, Some(Ok(Look::Watch { seen, tab })));
        }
        for action in [
            json!({"type": "watch"}),
            json!({"type": "watch", "seen": 1}),
            json!({"type": "watch", "seen": "a".repeat(MAX_SEEN + 1)}),
            json!({"type": "watch", "seen": "", "quality": 100}),
            json!({"type": "watch", "tab": "t2"}),
        ] {
            ask(&action, Some(Err(BAD_SEEN)));
        }
        ask(
            &json!({"type": "thumbnail", "tab": "t2"}),
            Some(Ok(Look::Thumbnail("t2"))),
        );
        for action in [
            json!({"type": "watch", "seen": "", "tab": null}),
            json!({"type": "watch", "seen": "", "tab": "a b"}),
            json!({"type": "thumbnail"}),
            json!({"type": "thumbnail", "tab": "a".repeat(65)}),
            json!({"type": "thumbnail", "tab": "t2", "quality": 100}),
        ] {
            ask(&action, Some(Err(BAD_TAB)));
        }
        ask(&json!({"type": "frame"}), None);
        for seen in ["", "1", "1.2", "1.2.x", "x.1.2", "1.2.3.4", "-1.2.3"] {
            assert!(Token::parse(seen).is_none(), "{seen}");
        }
    }

    #[tokio::test]
    async fn a_call_gets_the_newest_picture_once() {
        let chrome = Chrome::start(160).await;
        let (first, image) = chrome.watch("").await;
        assert_eq!(image, jpeg(1));
        assert_eq!(first["url"], "https://a.example/");
        // The title is Chrome's, not the early one that agent-browser keeps.
        assert_eq!(
            first["tabs"],
            json!([
                {"index": 0, "title": "Tab a", "active": true, "id": "ta", "pin": "ta.a",
                    "url": "https://a.example/"},
                {"index": 1, "title": "Tab b", "active": false, "id": "tb", "pin": "tb.b",
                    "url": "https://b.example/"}
            ])
        );
        assert_eq!(first["width"], 1_536);
        // The blank page before it is none to go back to.
        assert_eq!(
            (&first["back"], &first["forward"]),
            (&json!(false), &json!(false))
        );
        assert_eq!(first.get("shown"), None);
        let cast = &chrome.heard("Page.startScreencast")[0];
        assert_eq!(
            cast["params"],
            json!({"format": "jpeg", "quality": QUALITY})
        );

        // Nothing new, neither for a picture that looks the same nor for one
        // that is none.
        chrome.paint("a", &jpeg(1));
        chrome.say(painted("a", 1, b"GIF89a"));
        let start = Instant::now();
        let (same, image) = chrome.watch(token(&first)).await;
        assert!(start.elapsed() >= ANSWER);
        assert_eq!((&same, image), (&first, Vec::new()));

        for look in 3..=6 {
            chrome.paint("a", &jpeg(look));
        }
        chrome.shows(&jpeg(6)).await;
        let (newest, image) = chrome.watch(token(&first)).await;
        assert_eq!(image, jpeg(6));
        for seen in ["", "unknown", "1.1.1"] {
            let start = Instant::now();
            let (current, image) = chrome.watch(seen).await;
            assert!(start.elapsed() < SOON);
            assert_eq!((current, image), (newest.clone(), jpeg(6)));
        }

        // Chrome stops casting without these.
        chrome.until("Page.screencastFrameAck", 3).await;

        // A call that waits hears of a picture and of a new title at once.
        let (waited, ()) = tokio::join!(chrome.watch(token(&newest)), async {
            chrome.paint("a", &jpeg(7));
        });
        assert_eq!(waited.1, jpeg(7));
        chrome
            .page()
            .titles
            .insert("a".to_owned(), "Renamed".to_owned());
        chrome.say(json!({"method": "Target.targetInfoChanged", "params": {
            "targetInfo": {"targetId": "a", "title": "Tab a", "url": "https://a.example/"}
        }}));
        let (renamed, image) = chrome.watch(token(&waited.0)).await;
        assert_eq!(renamed["tabs"][0]["title"], "Renamed");
        assert!(image.is_empty());
    }

    #[tokio::test]
    async fn pictures_go_on_while_an_action_runs() {
        let chrome = Chrome::start(161).await;
        let (mut last, _) = chrome.watch("").await;
        let turn = turn(161);
        let _order = turn.order.lock().await;
        let _state = turn.state.lock().await;
        for look in 3..6 {
            chrome.paint("a", &jpeg(look));
            let next = timeout(SOON, chrome.watch(token(&last))).await;
            let (text, image) = next.expect("not held up");
            assert_eq!(image, jpeg(look));
            last = text;
        }
    }

    #[tokio::test]
    async fn nothing_from_before_an_action_is_shown_after_it() {
        let chrome = Chrome::start(162).await;
        let (first, _) = chrome.watch("").await;
        let restore = Arc::new(Notify::new());
        let identity = json!({"platform": "Win32"});
        turn(162)
            .cast
            .identify(Some(Arc::new(identity.clone())), &restore);

        let endpoint = turn(162).cast.known.borrow().endpoint.clone();
        chrome.activate("b", endpoint.expect("found").as_str());
        chrome.act(json!({"type": "tab", "index": 1})).await;
        let (second, image) = chrome.watch("").await;
        assert_eq!(second["url"], "https://b.example/");
        assert_eq!(image, jpeg(2));
        assert_ne!(token(&second), token(&first));
        // The new session keeps the platform and the end of the old one,
        // which wiped it, is made good.
        assert_eq!(chrome.heard("Target.detachFromTarget").len(), 1);
        let kept = &chrome.heard(PAGE_OVERRIDE)[0];
        assert_eq!(
            (&kept["sessionId"], &kept["params"]),
            (&json!("b"), &identity)
        );
        assert!(timeout(SOON, restore.notified()).await.is_ok());

        // An action that changes nothing has the page cast anew.
        let casts = chrome.page().casts;
        chrome.act(json!({"type": "press", "key": "a"})).await;
        let start = Instant::now();
        let (_, image) = chrome.watch("").await;
        assert!(start.elapsed() < SOON);
        assert_eq!(image, jpeg(2));
        assert!(chrome.page().casts > casts);

        // Nor is a picture of the old size right after a zoom.
        chrome.paint("b", &jpeg(8));
        turn(162).cast.resized((768, 389));
        chrome.paint("b", &jpeg(9));
        let (zoomed, ()) = tokio::join!(chrome.watch(""), async {
            sleep(Duration::from_millis(100)).await;
            chrome.paint("b", &sized(9, 768, 389));
        });
        assert_eq!(zoomed.1, sized(9, 768, 389));
    }

    #[tokio::test]
    async fn a_dialog_is_announced_but_left_alone() {
        let chrome = Chrome::start(163).await;
        let (first, image) = chrome.watch("").await;
        let opened = |kind: &str| {
            chrome.say(
                json!({"method": "Page.javascriptDialogOpening", "sessionId": "a",
                "params": {"type": kind, "message": "Pay?", "url": "https://a.example/"}}),
            );
        };
        // agent-browser closes this one by itself.
        opened("alert");
        let (same, _) = chrome.watch(token(&first)).await;
        assert_eq!(same, first);
        opened("confirm");
        let (asked, none) = chrome.watch(token(&first)).await;
        let title = "[Enter accepts, Escape dismisses: Pay?]";
        assert_eq!(asked["tabs"][0]["title"], title);
        assert!(none.is_empty());
        assert_eq!(chrome.watch("").await, (asked.clone(), image));
        chrome.say(
            json!({"method": "Page.javascriptDialogClosed", "sessionId": "a",
            "params": {"result": false}}),
        );
        let (closed, _) = chrome.watch(token(&asked)).await;
        assert_eq!(closed["tabs"][0]["title"], "Tab a");
        assert!(chrome.heard("Page.handleJavaScriptDialog").is_empty());
    }

    #[tokio::test]
    async fn a_capture_ends_after_the_last_call_and_the_next_one_starts_anew() {
        let chrome = Chrome::start(164).await;
        let (first, _) = chrome.watch("").await;
        chrome.until("Target.detachFromTarget", 1).await;
        assert!(turn(164).cast.run().task.is_none());
        assert!(turn(164).cast.picture(|_| ()).is_none());
        // Its picture has the same number, but is of another capture.
        let (second, image) = chrome.watch(token(&first)).await;
        assert_eq!(image, jpeg(1));
        assert_ne!(token(&second), token(&first));

        turn(164).cast.close().await;
        assert!(turn(164).cast.run().task.is_none());
    }

    #[tokio::test]
    async fn a_lost_chrome_is_found_again_and_a_missing_one_reported() {
        let chrome = Chrome::start(165).await;
        let (first, _) = chrome.watch("").await;
        chrome.page().pictures.insert("a".to_owned(), jpeg(5));
        chrome.say.send(None).expect("running");
        let again = async {
            let mut last = first;
            loop {
                let (next, image) = chrome.watch(token(&last)).await;
                if !image.is_empty() {
                    return image;
                }
                last = next;
            }
        };
        let image = timeout(Duration::from_secs(5), again).await;
        assert_eq!(image.expect("found again"), jpeg(5));

        let none = Fake::new("exit", &[]);
        let missing = none.browser.watch(166, "", None, &turn(166)).await;
        assert_eq!(missing, Err(UNAVAILABLE));
    }

    #[tokio::test]
    async fn another_tab_is_looked_at_without_becoming_the_active_one() {
        const B: Option<&str> = Some("tb");
        let chrome = Chrome::start(167).await;
        let restore = Arc::new(Notify::new());
        let identity = json!({"platform": "Win32"});
        turn(167)
            .cast
            .identify(Some(Arc::new(identity.clone())), &restore);
        let (first, _) = chrome.watch("").await;
        let (other, image) = chrome.look("", B).await;
        assert_eq!(image, jpeg(2));
        assert_eq!(
            [
                &other["shown"],
                &other["url"],
                &other["back"],
                &other["forward"]
            ],
            [
                &json!("tb"),
                &json!("https://b.example/"),
                &json!(false),
                &json!(true)
            ]
        );
        assert_eq!(other["tabs"], first["tabs"]);
        let given = |tab: &str| {
            let given = chrome.heard(PAGE_OVERRIDE);
            given
                .iter()
                .any(|given| given["sessionId"] == tab && given["params"] == identity)
        };
        assert!(given("a") && given("b"));

        // Each viewer goes on with its own tab, also while an action runs.
        // The pictures of both have their numbers from one row.
        {
            let turn = turn(167);
            let _order = turn.order.lock().await;
            let _state = turn.state.lock().await;
            chrome.page().pictures.insert("b".to_owned(), jpeg(8));
            let next = timeout(SOON, chrome.look(token(&other), B)).await;
            let (next, image) = next.expect("not held up");
            assert_eq!((&next["shown"], image), (&json!("tb"), jpeg(8)));
            chrome.paint("a", &jpeg(7));
            let (active, image) = chrome.watch(token(&first)).await;
            assert_eq!((active.get("shown"), image), (None, jpeg(7)));
            let (switched, image) = chrome.look(token(&active), B).await;
            assert_eq!((&switched["shown"], image), (&json!("tb"), jpeg(8)));
            // What looks the same is not sent again.
            let (same, image) = chrome.look(token(&switched), B).await;
            assert_eq!((same, image), (switched, Vec::new()));
        }

        // The bot goes to that tab, and the viewer sees no other meanwhile.
        let endpoint = turn(167).cast.known.borrow().endpoint.clone();
        let endpoint = endpoint.expect("found");
        chrome.activate("b", endpoint.as_str());
        chrome.act(json!({"type": "tab", "index": 1})).await;
        let (active, image) = chrome.look("", B).await;
        assert_eq!((active.get("shown"), image), (None, jpeg(8)));
        let (left, image) = chrome.look("", Some("ta")).await;
        assert_eq!((&left["shown"], image), (&json!("ta"), jpeg(7)));
        // One that is gone is as none.
        let (gone, image) = chrome.look("", Some("tc")).await;
        assert_eq!((gone.get("shown"), image), (None, jpeg(8)));

        // Nobody looks at `a` any more, and its session ends before the view.
        let ended = chrome.heard("Target.detachFromTarget").len();
        let mut last = gone;
        while chrome.heard("Target.detachFromTarget").len() == ended {
            last = chrome.look(token(&last), None).await.0;
        }
        let shots = chrome.heard("Page.captureScreenshot").len();
        sleep(2 * POLL).await;
        assert_eq!(chrome.heard("Page.captureScreenshot").len(), shots);
        for method in ["Target.activateTarget", "Page.bringToFront"] {
            assert!(chrome.heard(method).is_empty(), "{method}");
        }
    }

    #[tokio::test]
    async fn a_thumbnail_waits_for_nothing_and_not_forever() {
        let chrome = Chrome::start(168).await;
        let turn = turn(168);
        assert_eq!(thumbnail("ta", &turn).await, Err(CLOSED));
        let (first, _) = chrome.watch("").await;
        let _order = turn.order.lock().await;
        let _state = turn.state.lock().await;
        for (tab, look) in [("ta", 1), ("tb", 2)] {
            let (text, image) = thumbnail(tab, &turn).await.expect("picture");
            assert_eq!((text, image), (json!({"tab": tab}).to_string(), jpeg(look)));
        }
        assert_eq!(chrome.heard("Target.detachFromTarget").len(), 2);
        assert_eq!(thumbnail("tc", &turn).await, Err(CLOSED));

        chrome.page().blocked.push("b".to_owned());
        let start = Instant::now();
        assert_eq!(thumbnail("tb", &turn).await, Err(SLOW));
        assert!(start.elapsed() < THUMBNAIL + CONNECT);
        // A viewer still sees a page that cannot be photographed.
        let (blocked, image) = chrome.look(token(&first), Some("tb")).await;
        assert_eq!((&blocked["shown"], image), (&json!("tb"), jpeg(2)));
    }
}
