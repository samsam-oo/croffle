//! Live view and human control of a bot's browser: the default one, the
//! engine's own browser service, and the one on a node, selected by the typed
//! opening at `/rpc/media`. Neither target ever falls
//! back to the other's browser.
//!
//! The handshake, the first frame, and refusals before [`READY`] are those
//! of the screen viewer ([`crate::viewer`]). The bot must exist, and the
//! browser service must answer or the node be linked with the `browser`
//! scope and open to the bot.
//!
//! After [`READY`] the socket carries two lanes that do not wait for each
//! other. All messages but the pictures are JSON text; the viewer's have at
//! most [`MAX_REQUEST`] bytes.
//!
//! **Pictures** are pushed, also between a request and its answer:
//!
//! - The viewer sends `{"type":"watch"}` to start them and `{"type":"pause"}`
//!   to stop them, as while its page is hidden. Neither is answered.
//! - The engine sends
//!   `{"type":"frame","url":"…","tabs":[{"index":n,"title":"…","active":bool}]}`
//!   directly followed by one binary message, the viewport as PNG or JPEG;
//!   or `{"type":"page","url":"…","tabs":[…]}` when only that changed. A page
//!   that does not change sends nothing. A tab also has an `id`, which names
//!   it for as long as this browser runs, and its `url`, both left out by a
//!   service or node from before them. `back` and `forward` beside `tabs` tell
//!   whether the tab in the picture can go there, if that is known, and
//!   `width` how many pixels wide a picture is at 100 % zoom; 1280 where it is
//!   left out.
//! - A tab that a chat of the bot works in has that chat's session ID as a
//!   decimal string in `chat`, and `"busy":true` while a turn of the chat is
//!   using the browser. A change of either is a `page` too. The chats are
//!   those of the viewer's own workspace, like the bot. Nothing else of them is
//!   sent, not even a title. After a restart of the engine no tab has one until
//!   its chat uses the browser again.
//! - The viewer sends `{"type":"view","tab":"…"}` to look at the tab with that
//!   `id` and `{"type":"view","tab":null}` to follow the active one again,
//!   which every view does at first. It is not answered, needs no control, and
//!   leaves the active tab active. A picture asked for before it is not sent
//!   after it, and one is sent even if it looks like the last. `url` is then
//!   that of the tab in the picture, and `shown` its `id` while that is not
//!   the active one. The view follows the active tab again once the other is
//!   gone, and when the viewer takes control.
//! - The viewer sends `{"type":"shown"}` for each picture once it is drawn.
//!   With [`MAX_UNSHOWN`] of them missing the engine asks the browser for no
//!   more, so a slow viewer gets fewer pictures but always the latest.
//! - `{"type":"missed","code":"…"}` says that the browser gave none:
//!   `limited` when service or node are busy, otherwise `unavailable`. The
//!   engine tries again by itself, at growing intervals up to 2 seconds.
//!
//! `{"type":"alive"}` comes every [`POLL_INTERVAL`], since a web page is not
//! told of pings and a page that does not change is silent otherwise.
//!
//! **Requests** are answered one at a time, in order:
//!
//! - `{"type":"take"}` pauses the bot in all its chats: it answers
//!   `{"type":"ok"}` once the bot's running action has ended, after which the
//!   viewer alone acts in this browser, in the active tab. One viewer at a time
//!   has control. The chat that acted last goes on in the tab the viewer leaves
//!   active, unless that one is another chat's.
//! - `{"type":"release"}` gives control back.
//! - Every other message is an action for the browser: `open`, `new_tab`,
//!   `tab`, `close_tab`, `back`, `forward`, `reload`, `pointer`, `type`,
//!   `press`, `scroll`, or `zoom`. It needs control and answers
//!   `{"type":"ok"}`. `close_tab` closes the active tab, or with the `id` of
//!   another as `tab` that one, and the active one stays active.
//! - `{"type":"thumbnail","tab":"…"}` answers the same message directly
//!   followed by one binary message, a picture of that tab as PNG or JPEG. It
//!   needs no control. It is no picture that `shown` confirms, and one that
//!   fails settles nothing.
//!
//! The answer to `take`, to an action that makes the page another one
//! ([`Action::replaces`]), and to anything that failed also settles what the
//! viewer sees: every picture sent after it was asked for after it, and one is
//! sent even if it looks like the last. Until then the viewer must not aim at
//! the picture it has.
//!
//! `{"type":"zoom","percent":80}` changes the page's resolution like the zoom
//! of a desktop browser. `percent` is 50, 67, 75, 80, 90, 100, 110, 125, 150,
//! 175, or 200; any other is `invalid`. At 100 the page, and so the picture,
//! is `width` pixels wide, 1536, at 50 it is 3072, always in the same
//! proportions. It
//! applies to every tab, stays when control is given back, and ends with the
//! bot's next look at its browser, which is at 100 again. An engine from
//! before `zoom` answers `invalid`, an older service or node `unavailable`.
//! One from before `width` is 1280 pixels wide at 100.
//!
//! `{"type":"pointer","x":3,"y":4}` is a left click at a pixel of the picture,
//! and with `"button":"right"` a right one, for a page with a menu of its own.
//! Any other button is `invalid`. An older engine, service or node refuses the
//! field as it does `zoom`.
//!
//! A request that fails answers `{"type":"error","code":"…"}` with a
//! [`Fault`] code and changes neither the connection nor who has control:
//! `invalid` for a malformed one, `conflict` without control or when
//! another viewer has it, `limited` for a busy service or node, and
//! `unavailable` when the service, the node, or its browser failed.
//!
//! Control ends with `release` and with the connection, however it ends; an
//! action still running then keeps the bot out until it has ended. The
//! engine pings the viewer every [`POLL_INTERVAL`] and drops one silent for
//! [`IDLE_TIMEOUT`]. The device and, on a node, the node's grant and whether
//! it is open to the bot are checked at the same interval, before every
//! action, and before every picture. A revoked device, a withdrawn grant,
//! a node closed to the bot, a second request before the first was answered,
//! or a `shown` without a picture ends the connection with an `error` message
//! and a close frame. Requests, URLs, and pictures are never logged.
//!
//! A view also ends once nobody has used the browser for
//! [`INACTIVE_AFTER`](crate::nodes::browser::INACTIVE_AFTER), with
//! `{"type":"error","code":"idle"}` and a close frame. Every view of the same
//! browser goes by the same clock, which starts over when one is opened, with
//! every action of the bot or a viewer, and when control is taken or given
//! back. An action under way stops it. Pictures, however many, do not, and
//! neither does a bot that waits for a viewer in control: it goes on once this
//! has ended the view. A browser that nobody looks at any more closes by
//! itself.
//!
//! Looking at another tab and thumbnails are pictures in this sense too.
//!
//! No picture is sent once the Vault was locked, although a look waits up to
//! a second in the browser and holds no lock meanwhile. What makes that safe
//! is the order: the engine first waits until the viewer has room for a
//! picture, then looks, then checks, and hands the picture to the socket
//! without waiting for anything in between ([`Link::checked`]). A lock raises
//! the Vault's epoch for good, so the check also fails for a lock that was
//! lifted during the look. The engine keeps no picture for later: one that
//! cannot be sent right after its check is checked again or thrown away.
//! Only what the socket already had when the lock came can still arrive.
//!
//! A service or node from before pushed pictures refuses the look the engine
//! prefers. It is then asked for single pictures, one every [`FRAME_PACE`];
//! the viewer notices only that they come slower and stop while an action
//! runs. One that knows no other tabs than the active one names no `id`, so
//! no app asks for one. If one does, the view goes on with the active tab and
//! a thumbnail is `unavailable`.

use std::convert::Infallible;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket, close_code};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use tokio::sync::{Mutex, MutexGuard, mpsc, watch};
use tokio::time::{self, Instant, MissedTickBehavior};

use crate::Fault;
use crate::auth::Kind;
use crate::http::AppState;
use crate::nodes::browser::{Access, Action, Control, Page, Sight, Target, Turn, View, is_tab};
use crate::socket::{POLL_INTERVAL, SEND_TIMEOUT};
use crate::viewer::{self, READY, Stop};

/// Largest message a viewer may send, in bytes.
pub const MAX_REQUEST: usize = 16 * 1024;
/// A viewer that sent nothing, not even a pong, for this long is dropped.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(20);
/// Pictures a viewer may have been sent without having shown them.
pub const MAX_UNSHOWN: usize = 3;
/// The code of the `error` that ends a view of a browser nobody uses.
pub const IDLE: &str = "idle";
/// Time between two pictures of a browser from before pushed ones.
pub const FRAME_PACE: Duration = Duration::from_millis(100);
/// Shortest time between two looks at any other, which answers no faster by
/// itself.
const WATCH_PACE: Duration = Duration::from_millis(20);
/// Pauses after looks that failed in a row; the last one repeats.
const RETRY: [Duration; 3] = [
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
];

/// Runs the browser protocol after the shared typed media opening.
pub(crate) async fn stream(
    mut socket: WebSocket,
    state: AppState,
    device: i64,
    target: Target,
    bot: i64,
) {
    let drain = state.drain().clone();
    let opened = tokio::select! {
        () = drain.reconnecting() => return viewer::reconnect(&mut socket).await,
        opened = open(&mut socket, state, device, target, bot) => opened,
    };
    let session = match opened {
        Ok(session) => session,
        Err(Stop::Close(fault)) => return viewer::refuse(&mut socket, fault).await,
        Err(Stop::Gone) => return,
    };
    // Control is given back in here, before the closing handshake.
    let ended = tokio::select! {
        () = drain.reconnecting() => return viewer::reconnect(&mut socket).await,
        ended = serve(&mut socket, &session) => ended,
    };
    let (reason, close) = match ended {
        End::Inactive => (IDLE, close_code::NORMAL),
        End::Stopped(Stop::Close(fault)) => (fault.code(), viewer::code(fault)),
        End::Stopped(Stop::Gone) => return,
    };
    tracing::debug!(reason, "browser view closed");
    if viewer::send(&mut socket, error(reason)).await.is_ok() {
        viewer::close(&mut socket, close).await;
    }
}

/// Why a view ends.
enum End {
    /// Nobody used the browser; see [`IDLE`].
    Inactive,
    Stopped(Stop),
}

/// Authenticates the device and checks the bot and `target`; answers once
/// [`READY`] was sent.
async fn open(
    socket: &mut WebSocket,
    state: AppState,
    device: i64,
    target: Target,
    bot: i64,
) -> Result<Session, Stop> {
    active_bot(&state, bot).await?;
    let access = state.nodes.check_browser(&state.pool, target, bot).await?;
    drop(state.nodes.use_browser(target, bot));
    viewer::send(socket, Message::Binary(READY.into())).await?;
    Ok(Session {
        state,
        device,
        target,
        bot,
        access,
    })
}

async fn active_bot(state: &AppState, bot: i64) -> Result<(), Fault> {
    sqlx::query("SELECT 1 FROM croffle.bots WHERE id = $1")
        .bind(bot)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(Fault::Invalid)?;
    Ok(())
}

/// One message of a viewer.
enum Incoming {
    /// Starts the pictures or stops them.
    Watch(bool),
    /// A picture was drawn.
    Shown,
    /// Looks at the tab with this ID, or at the active one.
    View(Option<Arc<str>>),
    /// Wants an answer, also when it is malformed.
    Ask(Result<Request, Fault>),
}

impl Incoming {
    fn parse(text: &str) -> Self {
        let Ok(message) = serde_json::from_str::<Value>(text) else {
            return Self::Ask(Err(Fault::Invalid));
        };
        let fields = message.as_object().map_or(0, serde_json::Map::len);
        let bare = fields == 1;
        // The other field, if there is one, is `tab`.
        let tab = message.get("tab").filter(|_| fields == 2);
        let id = tab.and_then(Value::as_str).filter(|id| is_tab(id));
        match message.get("type").and_then(Value::as_str) {
            Some("watch") if bare => Self::Watch(true),
            Some("pause") if bare => Self::Watch(false),
            Some("shown") if bare => Self::Shown,
            Some("take") if bare => Self::Ask(Ok(Request::Take)),
            Some("release") if bare => Self::Ask(Ok(Request::Release)),
            Some("view") if id.is_some() || tab.is_some_and(Value::is_null) => {
                Self::View(id.map(Arc::from))
            }
            Some("thumbnail") if let Some(id) = id => {
                Self::Ask(Ok(Request::Thumbnail(id.to_owned())))
            }
            _ => Self::Ask(Action::viewer(message).map(Request::Act)),
        }
    }
}

/// What a viewer waits for an answer to.
enum Request {
    Take,
    Release,
    Act(Action),
    /// A picture of the tab with this ID.
    Thumbnail(String),
}

impl Request {
    /// Whether the viewer needs a new picture once this has worked.
    fn renews(&self) -> bool {
        match self {
            // The bot worked on since the last one.
            Self::Take => true,
            Self::Release | Self::Thumbnail(_) => false,
            Self::Act(action) => action.replaces(),
        }
    }
}

/// What a request achieved.
enum Done {
    Taken(Control),
    Released,
    Acted,
    Pictured(String, Bytes),
}

/// The browser of `bot` at `target`, as `device` may use it.
struct Session {
    state: AppState,
    device: i64,
    target: Target,
    bot: i64,
    access: Access,
}

impl Session {
    /// The paired device and browser grant must still be valid. A Vault
    /// lock also ends existing views of protected profiles.
    async fn check(&self) -> Result<(), Fault> {
        self.state.auth.check(self.device, Kind::Device).await?;
        active_bot(&self.state, self.bot).await?;
        self.access
            .viewer_granted(&self.state.nodes, &self.state.pool)
            .await
    }

    /// Runs `request` for a viewer that has `control` or not. The outer
    /// fault, of [`Session::check`], ends the connection; the inner one is
    /// the answer.
    async fn perform(
        &self,
        request: Request,
        control: Option<&Arc<Control>>,
    ) -> Result<Result<Done, Fault>, Fault> {
        let nodes = &self.state.nodes;
        let done = match (request, control) {
            (Request::Release, Some(_)) => Ok(Done::Released),
            (Request::Take, Some(_)) => Ok(Done::Acted),
            (Request::Take, None) => {
                self.check().await?;
                let control = match nodes.take_browser(self.target, self.bot).await {
                    Ok(control) => control,
                    Err(fault) => return Ok(Err(fault)),
                };
                // Another viewer, cancellation or revocation while waiting
                // cannot dedicate the profile to private turns.
                self.check().await?;
                control.protect(&self.state.pool, self.access.epoch).await?;
                Ok(Done::Taken(control))
            }
            (Request::Act(action), Some(control)) => {
                self.check().await?;
                let claim = self.access.viewer_claim(&self.state.pool).await?;
                nodes
                    .control_browser(&self.state.pool, control, &action, claim)
                    .await
                    .map(|()| Done::Acted)
            }
            (Request::Release | Request::Act(_), None) => Err(Fault::Conflict),
            (Request::Thumbnail(tab), _) => self
                .thumbnail(&tab)
                .await?
                .map(|image| Done::Pictured(tab, image)),
        };
        Ok(done)
    }

    /// Looks once for a viewer that has `sight`, at `tab` or else the active
    /// one, without holding anything while the browser waits for a newer
    /// picture. `None` when the browser knows no other tabs or, without `tab`,
    /// wants a [`Sight::Frame`]. The outer fault ends the connection, the
    /// inner one is a miss. [`Session::check`] comes after a view, right
    /// before it is sent.
    async fn look(
        &self,
        sight: &Sight,
        tab: Option<Arc<str>>,
    ) -> Result<Result<Option<View>, Fault>, Fault> {
        let nodes = &self.state.nodes;
        self.glance(sight, |turn, claim| {
            nodes.watch_browser(&self.state.pool, turn, self.bot, sight, tab, claim)
        })
        .await
    }

    /// A picture of `tab`. Faults and checks as for [`Session::look`].
    async fn thumbnail(&self, tab: &str) -> Result<Result<Bytes, Fault>, Fault> {
        let nodes = &self.state.nodes;
        self.glance(&Sight::default(), |turn, claim| {
            nodes.thumbnail_browser(&self.state.pool, turn, self.bot, tab.to_owned(), claim)
        })
        .await
    }

    /// Runs `call` with a turn to look and the Vault's claim.
    async fn glance<T, F>(
        &self,
        sight: &Sight,
        call: impl FnOnce(Turn, Option<Transaction<'static, Postgres>>) -> F,
    ) -> Result<Result<T, Fault>, Fault>
    where
        F: Future<Output = Result<T, Fault>>,
    {
        // Before the claim, which would keep the Vault from being locked.
        let turn = match self.state.nodes.look_turn(self.target, sight).await {
            Ok(turn) => turn,
            Err(fault) => return Ok(Err(fault)),
        };
        self.state.auth.check(self.device, Kind::Device).await?;
        let claim = self.access.viewer_claim(&self.state.pool).await?;
        let seen = call(turn, claim).await;
        if seen.is_err() {
            self.check().await?;
        }
        Ok(seen)
    }
}

/// What the viewer has said about pictures and what it was answered.
#[derive(Clone, Default)]
struct Flow {
    watching: bool,
    /// The tab to look at instead of the active one.
    tab: Option<Arc<str>>,
    /// Pictures sent and not shown yet.
    unshown: usize,
    /// Counts the answers and changes of `tab` after which only newer
    /// pictures count.
    renewed: u64,
}

impl Flow {
    fn is_open(&self) -> bool {
        self.watching && self.unshown < MAX_UNSHOWN
    }
}

/// The first `flow` that is `ready`.
async fn until(
    flow: &mut watch::Receiver<Flow>,
    ready: impl Fn(&Flow) -> bool,
) -> Result<Flow, Stop> {
    let found = flow.wait_for(ready).await.map_err(|_| Stop::Gone)?;
    Ok(found.clone())
}

/// The sending half of the socket.
type Outgoing<'a> = SplitSink<&'a mut WebSocket, Message>;

/// The viewer's side of the connection, shared by its lanes.
struct Link<'a> {
    session: &'a Session,
    /// Held for one message, or for a picture with its page.
    sink: Mutex<Outgoing<'a>>,
    flow: watch::Sender<Flow>,
}

/// Serves the viewer until one of the lanes ends or the browser is inactive,
/// which ends the others: they run in this one task and are dropped together,
/// and with them `control`.
async fn serve(socket: &mut WebSocket, session: &Session) -> End {
    let (sink, stream) = socket.split();
    let link = Link {
        session,
        sink: Mutex::new(sink),
        flow: watch::Sender::new(Flow::default()),
    };
    // From `receive` until `answer` is about to send the answer.
    let busy = AtomicBool::new(false);
    let (asked, requests) = mpsc::channel(1);
    let Err(stop) = tokio::select! {
        ended = link.receive(stream, &asked, &busy) => ended,
        ended = link.answer(requests, &busy) => ended,
        ended = link.push() => ended,
        ended = link.beat() => ended,
        () = session.state.nodes.browser_inactive(session.target, session.bot) => {
            return End::Inactive;
        }
    };
    End::Stopped(stop)
}

impl<'a> Link<'a> {
    /// Takes in what the viewer sends, and so notices one that leaves
    /// whatever else is going on. A binary message is `Invalid`; a close, a
    /// transport error (including an oversized message), the end of the
    /// stream, or a silent viewer is `Gone`.
    async fn receive(
        &self,
        mut stream: SplitStream<&mut WebSocket>,
        asked: &mpsc::Sender<Result<Request, Fault>>,
        busy: &AtomicBool,
    ) -> Result<Infallible, Stop> {
        loop {
            let text = match time::timeout(IDLE_TIMEOUT, stream.next()).await {
                Ok(Some(Ok(Message::Text(text)))) if text.len() <= MAX_REQUEST => text,
                Ok(Some(Ok(Message::Text(_)))) => return Err(Stop::Gone),
                Ok(Some(Ok(Message::Binary(_)))) => return Err(Fault::Invalid.into()),
                Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => continue,
                Ok(Some(Ok(Message::Close(_)) | Err(_)) | None) | Err(_) => return Err(Stop::Gone),
            };
            match Incoming::parse(&text) {
                Incoming::Watch(watching) => {
                    self.flow.send_modify(|flow| flow.watching = watching);
                }
                Incoming::Shown => {
                    let left = self.flow.borrow().unshown.checked_sub(1);
                    let left = left.ok_or(Fault::Invalid)?;
                    self.flow.send_modify(|flow| flow.unshown = left);
                }
                Incoming::View(tab) => self.flow.send_modify(|flow| {
                    flow.tab = tab;
                    flow.renewed += 1;
                }),
                Incoming::Ask(request) => {
                    if busy.swap(true, Ordering::Relaxed) || asked.try_send(request).is_err() {
                        return Err(Fault::Invalid.into());
                    }
                }
            }
        }
    }

    /// Answers requests one at a time.
    async fn answer(
        &self,
        mut requests: mpsc::Receiver<Result<Request, Fault>>,
        busy: &AtomicBool,
    ) -> Result<Infallible, Stop> {
        // Dropping it, on every way out, lets the bot act again.
        let mut control: Option<Arc<Control>> = None;
        loop {
            let request = requests.recv().await.ok_or(Stop::Gone)?;
            let renews = request.as_ref().map_or(true, Request::renews);
            let looks = matches!(request, Ok(Request::Thumbnail(_)));
            let outcome = match request {
                Ok(request) => self.session.perform(request, control.as_ref()).await?,
                Err(fault) => Err(fault),
            };
            // One that failed may still have changed the page.
            let renews = renews || (outcome.is_err() && !looks);
            let mut taken = false;
            let answer = match outcome {
                Ok(Done::Pictured(tab, image)) => {
                    let text = json!({ "type": "thumbnail", "tab": tab });
                    let sink = self.checked().await?;
                    busy.store(false, Ordering::Relaxed);
                    send_unit(sink, text_message(&text), Some(image)).await?;
                    continue;
                }
                Ok(done) => {
                    match done {
                        Done::Taken(new) => {
                            control = Some(Arc::new(new));
                            taken = true;
                        }
                        Done::Released => control = None,
                        Done::Acted | Done::Pictured(..) => {}
                    }
                    text_message(&json!({ "type": "ok" }))
                }
                // One of the node's own ends the view, as in `push`.
                Err(fault @ (Fault::Unauthorized | Fault::Forbidden)) if looks => {
                    return Err(fault.into());
                }
                Err(fault) if looks => error(looked(fault).code()),
                Err(fault) => error(fault.code()),
            };
            let mut sink = self.sink.lock().await;
            if renews {
                // With the socket held: an older picture was sent before the
                // answer, or `show` sees this and throws it away.
                self.flow.send_modify(|flow| {
                    flow.renewed += 1;
                    if taken {
                        flow.tab = None;
                    }
                });
            }
            busy.store(false, Ordering::Relaxed);
            viewer::send(&mut *sink, answer).await?;
        }
    }

    /// Sends the viewer what changes, as fast as it shows it.
    async fn push(&self) -> Result<Infallible, Stop> {
        let mut flow = self.flow.subscribe();
        let mut renewed = 0;
        let mut sight = Sight::default();
        let mut page: Option<Page> = None;
        let Session { target, bot, .. } = *self.session;
        let nodes = &self.session.state.nodes;
        let mut renamed = nodes.browser_renamed(target, bot);
        let mut missed = 0;
        let mut due = Instant::now();
        loop {
            // First, so that no picture is kept until there is room for it.
            let Flow {
                tab, renewed: now, ..
            } = until(&mut flow, Flow::is_open).await?;
            if now != renewed {
                renewed = now;
                sight.forget();
            }
            let start = due.max(Instant::now());
            due = start
                + match sight {
                    Sight::Watch(_) => WATCH_PACE,
                    Sight::Frame(_) => FRAME_PACE,
                };
            let looked = {
                let mut look = pin!(async {
                    time::sleep_until(start).await;
                    self.session.look(&sight, tab.clone()).await
                });
                loop {
                    tokio::select! {
                        looked = &mut look => break Some(looked?),
                        // It would bring what was there before the answer.
                        newer = until(&mut flow, |flow| flow.renewed != renewed) => {
                            newer?;
                            break None;
                        }
                        // Not a word of the browser: the look goes on.
                        Ok(()) = renamed.changed() => {
                            let Some(mut now) = page.clone() else { continue };
                            nodes.label_browser(target, bot, &mut now);
                            if page.as_ref() != Some(&now) && self.show(&now, None, renewed).await? {
                                page = Some(now);
                            }
                        }
                    }
                }
            };
            let Some(looked) = looked else { continue };
            let mut view = match looked {
                Ok(Some(view)) => view,
                Ok(None) => {
                    match tab {
                        // It may still know `watch` without one.
                        Some(tab) => self.leave(&tab),
                        None => sight = Sight::Frame(Bytes::new()),
                    }
                    due = Instant::now();
                    continue;
                }
                Err(fault @ (Fault::Unauthorized | Fault::Forbidden)) => return Err(fault.into()),
                Err(fault) => {
                    // It may be a newer browser, or an older one, that comes
                    // back.
                    sight = Sight::default();
                    due = Instant::now() + RETRY[missed.min(RETRY.len() - 1)];
                    missed += 1;
                    if self.flow.borrow().watching {
                        self.send(miss(fault)).await?;
                    }
                    continue;
                }
            };
            missed = 0;
            // No other tab ever gets its ID.
            if let Some(tab) = tab.filter(|tab| !view.page.lists(tab)) {
                self.leave(&tab);
            }
            nodes.label_browser(target, bot, &mut view.page);
            // Without a picture that the viewer waits for, ask for it again.
            let answered = view.image.is_some() || !sight.is_empty();
            if !answered {
                due = Instant::now() + FRAME_PACE;
            }
            let same = view.image.is_none() && page.as_ref() == Some(&view.page);
            if same || self.show(&view.page, view.image, renewed).await? {
                page = Some(view.page);
                if answered {
                    sight = view.sight;
                }
            }
        }
    }

    /// Follows the active tab again, unless the viewer has turned from `tab`
    /// to another one by now.
    fn leave(&self, tab: &Arc<str>) {
        self.flow.send_modify(|flow| {
            flow.tab.take_if(|now| now == tab);
        });
    }

    /// Sends `page`, with `image` if any, right after a check; whether it
    /// did. `false` when the viewer paused, looked elsewhere, or got an answer
    /// meanwhile that makes this too old, see `renewed`.
    async fn show(&self, page: &Page, image: Option<Bytes>, renewed: u64) -> Result<bool, Stop> {
        #[derive(Serialize)]
        struct Shown<'a> {
            r#type: &'static str,
            #[serde(flatten)]
            page: &'a Page,
        }
        let r#type = if image.is_some() { "frame" } else { "page" };
        let text = text_message(&json!(Shown { r#type, page }));
        let sink = self.checked().await?;
        {
            let now = self.flow.borrow();
            if !now.watching || now.renewed != renewed {
                return Ok(false);
            }
        }
        if image.is_some() {
            self.flow.send_modify(|flow| flow.unshown += 1);
        }
        send_unit(sink, text, image).await?;
        Ok(true)
    }

    /// The socket right after a check. Nothing may wait between this and
    /// [`send_unit`].
    async fn checked(&self) -> Result<MutexGuard<'_, Outgoing<'a>>, Stop> {
        loop {
            self.session.check().await?;
            match self.sink.try_lock() {
                Ok(sink) => return Ok(sink),
                // Something else is being sent, for as long as the viewer
                // takes. The check has to be the last thing before the
                // picture.
                Err(_) => drop(self.sink.lock().await),
            }
        }
    }

    /// Checks the session and lets both ends notice a dead connection, at
    /// intervals.
    async fn beat(&self) -> Result<Infallible, Stop> {
        let mut poll = time::interval(POLL_INTERVAL);
        poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
        poll.reset();
        loop {
            poll.tick().await;
            self.session.check().await?;
            self.send(Message::Ping(Bytes::new())).await?;
            self.send(text_message(&json!({ "type": "alive" }))).await?;
        }
    }

    async fn send(&self, message: Message) -> Result<(), Stop> {
        viewer::send(&mut *self.sink.lock().await, message).await
    }
}

/// Hands `text`, and `image` if any, to the socket without waiting for
/// anything before that.
async fn send_unit(
    mut sink: MutexGuard<'_, Outgoing<'_>>,
    text: Message,
    image: Option<Bytes>,
) -> Result<(), Stop> {
    let sent = async {
        // `send` would wait until the viewer took the text.
        sink.feed(text).await?;
        if let Some(image) = image {
            sink.feed(Message::Binary(image)).await?;
        }
        sink.flush().await
    };
    match time::timeout(SEND_TIMEOUT, sent).await {
        Ok(Ok(())) => Ok(()),
        _ => Err(Stop::Gone),
    }
}

fn text_message(value: &Value) -> Message {
    Message::Text(value.to_string().into())
}

fn error(code: &str) -> Message {
    text_message(&json!({ "type": "error", "code": code }))
}

/// What a viewer hears of a look that failed with `fault`.
fn looked(fault: Fault) -> Fault {
    match fault {
        Fault::Limited => fault,
        _ => Fault::Unavailable,
    }
}

/// Tells of a look that failed with `fault`.
fn miss(fault: Fault) -> Message {
    text_message(&json!({ "type": "missed", "code": looked(fault).code() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_viewer_sends_is_exact_and_everything_else_is_an_action() {
        for (text, watching) in [
            (r#"{"type":"watch"}"#, true),
            (r#"{"type":"pause"}"#, false),
        ] {
            assert!(
                matches!(Incoming::parse(text), Incoming::Watch(wanted) if wanted == watching),
                "{text}"
            );
        }
        assert!(matches!(
            Incoming::parse(r#"{"type":"shown"}"#),
            Incoming::Shown
        ));
        assert!(matches!(
            Incoming::parse(r#"{"type":"take"}"#),
            Incoming::Ask(Ok(Request::Take))
        ));
        assert!(matches!(
            Incoming::parse(r#"{"type":"release"}"#),
            Incoming::Ask(Ok(Request::Release))
        ));
        assert!(matches!(
            Incoming::parse(r#"{"type":"reload"}"#),
            Incoming::Ask(Ok(Request::Act(Action::Reload {})))
        ));
        assert!(matches!(
            Incoming::parse(r#"{"type":"view","tab":"t2"}"#),
            Incoming::View(Some(tab)) if &*tab == "t2"
        ));
        assert!(matches!(
            Incoming::parse(r#"{"type":"view","tab":null}"#),
            Incoming::View(None)
        ));
        assert!(matches!(
            Incoming::parse(r#"{"type":"thumbnail","tab":"t2"}"#),
            Incoming::Ask(Ok(Request::Thumbnail(tab))) if tab == "t2"
        ));
        for bad in [
            "",
            "take",
            "[]",
            r#"["take"]"#,
            r#"["frame"]"#,
            r#"["reload"]"#,
            r#"{"type":"take","force":true}"#,
            r#"{"type":"release","bot":2}"#,
            r#"{"type":"frame"}"#,
            r#"{"type":"watch","seen":""}"#,
            r#"{"type":"shown","count":2}"#,
            r#"{"type":"view"}"#,
            r#"{"type":"view","tab":2}"#,
            r#"{"type":"view","tab":""}"#,
            r#"{"type":"view","tab":"a b"}"#,
            r#"{"type":"view","tab":"t2","seen":""}"#,
            r#"{"type":"thumbnail"}"#,
            r#"{"type":"thumbnail","tab":null}"#,
            r#"{"type":"thumbnail","tab":"é"}"#,
            r#"{"type":"snapshot"}"#,
            r#"{"action":{"type":"reload"}}"#,
        ] {
            assert!(
                matches!(Incoming::parse(bad), Incoming::Ask(Err(Fault::Invalid))),
                "{bad}"
            );
        }
    }
}
