//! Live view and human control of a bot's browser: the default one, the
//! engine's own browser service, at `GET /api/browser/{bot}`, and the one on
//! a node at `GET /api/nodes/{id}/browser/{bot}`. Neither route ever falls
//! back to the other's browser.
//!
//! The handshake, the first frame, and refusals before [`READY`] are those
//! of the screen viewer ([`crate::viewer`]). The bot must exist, and the
//! browser service must answer or the node be linked with the `browser`
//! scope and open to the bot.
//!
//! After [`READY`] the viewer sends one JSON text message of at most
//! [`MAX_REQUEST`] bytes at a time and waits for its answer:
//!
//! - `{"type":"frame"}` answers
//!   `{"type":"frame","url":"…","tabs":[{"index":n,"title":"…","active":bool}]}`
//!   followed by one binary message, the viewport as PNG or JPEG. The
//!   viewer pulls frames at its own pace, so a slow one is never flooded.
//! - `{"type":"take"}` pauses the bot: it answers `{"type":"ok"}` once the
//!   bot's running action has ended, after which the viewer alone acts in
//!   this browser. One viewer at a time has control.
//! - `{"type":"release"}` gives control back.
//! - Every other message is an action for the browser: `open`, `new_tab`,
//!   `tab`, `close_tab`, `back`, `forward`, `reload`, `pointer`, `type`,
//!   `press`, `scroll`, or `zoom`. It needs control and answers
//!   `{"type":"ok"}`.
//!
//! `{"type":"zoom","percent":80}` changes the page's resolution like the zoom
//! of a desktop browser. `percent` is 50, 67, 75, 80, 90, 100, 110, 125, 150,
//! 175, or 200; any other is `invalid`. At 100 the page, and so the picture,
//! is 1280 pixels wide, at 50 it is 2560, always in the same proportions. It
//! applies to every tab, stays when control is given back, and ends with the
//! bot's next look at its browser, which is at 100 again. An engine from
//! before `zoom` answers `invalid`, an older service or node `unavailable`.
//!
//! A request that fails answers `{"type":"error","code":"…"}` with a
//! [`Fault`] code and changes neither the connection nor who has control:
//! `invalid` for a malformed one, `conflict` without control or when
//! another viewer has it, `limited` for a frame of a busy service or node,
//! and `unavailable` when the service, the node, or its browser failed.
//!
//! Control ends with `release` and with the connection, however it ends; an
//! action still running then keeps the bot out until it has ended. The
//! engine pings the viewer every [`POLL_INTERVAL`] and drops one silent for
//! [`IDLE_TIMEOUT`]. The device and, on a node, the node's grant and whether
//! it is open to the bot are checked at the same interval, before every
//! action, and before a frame is shown. A revoked device, a withdrawn grant,
//! a node closed to the bot, or a second request before the first
//! was answered ends the connection with an `error` message and a close
//! frame. Requests, URLs, and frames are never logged.

use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::rejection::PathRejection;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::Response;
use serde_json::{Value, json};
use tokio::time::{self, Instant, Interval, MissedTickBehavior};

use crate::Fault;
use crate::auth::Kind;
use crate::http::{self, AppState};
use crate::node_wire::MAX_IMAGE;
use crate::nodes::browser::{Access, Action, Control, Target, View};
use crate::socket::{POLL_INTERVAL, PROTOCOL};
use crate::viewer::{self, READY, Stop};

/// Largest message a viewer may send, in bytes.
pub const MAX_REQUEST: usize = 16 * 1024;
/// A viewer that sent nothing, not even a pong, for this long is dropped.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(20);

/// Upgrades `GET /api/browser/{bot}` to a view of the default browser of
/// `bot`.
pub async fn upgrade_default(
    State(state): State<AppState>,
    path: Result<Path<i64>, PathRejection>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    match path {
        Ok(Path(bot)) => view(state, Target::Default, bot, upgrade),
        Err(_) => http::fault(Fault::Invalid),
    }
}

/// Upgrades `GET /api/nodes/{id}/browser/{bot}` to a view of the browser of
/// `bot` on node `id`.
pub async fn upgrade_node(
    State(state): State<AppState>,
    path: Result<Path<(i64, i64)>, PathRejection>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    match path {
        Ok(Path((node, bot))) if node > 0 => view(state, Target::Node(node), bot, upgrade),
        _ => http::fault(Fault::Invalid),
    }
}

fn view(
    state: AppState,
    target: Target,
    bot: i64,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let Ok(upgrade) = upgrade else {
        return http::fault(Fault::Invalid);
    };
    if bot <= 0 {
        return http::fault(Fault::Invalid);
    }
    let upgrade = upgrade.protocols([PROTOCOL]);
    if upgrade.selected_protocol().is_none() {
        return http::fault(Fault::Invalid);
    }
    upgrade
        .max_message_size(MAX_REQUEST)
        .max_frame_size(MAX_REQUEST)
        .max_write_buffer_size(2 * MAX_IMAGE)
        .on_upgrade(move |mut socket| async move {
            let session = match open(&mut socket, state, target, bot).await {
                Ok(session) => session,
                Err(Stop::Close(fault)) => return viewer::refuse(&mut socket, fault).await,
                Err(Stop::Gone) => return,
            };
            // Control is given back in here, before the closing handshake.
            let Err(stop) = Link::new(&mut socket).serve(&session).await;
            if let Stop::Close(fault) = stop {
                tracing::debug!(fault = fault.code(), "browser view closed");
                if viewer::send(&mut socket, error(fault)).await.is_ok() {
                    viewer::close(&mut socket, viewer::code(fault)).await;
                }
            }
        })
}

/// Authenticates the device and checks the bot and `target`; answers once
/// [`READY`] was sent.
async fn open(
    socket: &mut WebSocket,
    mut state: AppState,
    target: Target,
    bot: i64,
) -> Result<Session, Stop> {
    let device = viewer::authenticate(socket, &mut state).await?;
    active_bot(&state, bot).await?;
    let access = state.nodes.check_browser(&state.pool, target, bot).await?;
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

/// One request of a viewer.
enum Request {
    Frame,
    Take,
    Release,
    Act(Action),
}

impl Request {
    fn parse(text: &str) -> Result<Self, Fault> {
        let request: Value = serde_json::from_str(text).map_err(|_| Fault::Invalid)?;
        let bare = request.as_object().is_some_and(|fields| fields.len() == 1);
        match request.get("type").and_then(Value::as_str) {
            Some("take") if bare => Ok(Self::Take),
            Some("release") if bare => Ok(Self::Release),
            _ => match Action::viewer(request)? {
                Action::Frame {} => Ok(Self::Frame),
                action => Ok(Self::Act(action)),
            },
        }
    }
}

/// What a request achieved.
enum Done {
    Seen(View),
    Taken(Control),
    Released,
    Acted,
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
            (Request::Frame, _) => {
                self.state.auth.check(self.device, Kind::Device).await?;
                let claim = self.access.viewer_claim(&self.state.pool).await?;
                let view = nodes.watch_browser(self.target, self.bot, claim).await;
                self.check().await?;
                view.map(Done::Seen)
            }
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
                    .control_browser(control, &action, claim)
                    .await
                    .map(|()| Done::Acted)
            }
            (Request::Release | Request::Act(_), None) => Err(Fault::Conflict),
        };
        Ok(done)
    }
}

/// The viewer's side of the connection.
struct Link<'a> {
    socket: &'a mut WebSocket,
    poll: Interval,
    last_seen: Instant,
}

impl<'a> Link<'a> {
    fn new(socket: &'a mut WebSocket) -> Self {
        let mut poll = time::interval(POLL_INTERVAL);
        poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
        poll.reset();
        Self {
            socket,
            poll,
            last_seen: Instant::now(),
        }
    }

    /// Answers requests one at a time until the connection ends. Dropping
    /// `control` on the way out lets the bot act again.
    async fn serve(mut self, session: &Session) -> Result<std::convert::Infallible, Stop> {
        let mut control: Option<Arc<Control>> = None;
        loop {
            let text = self.receive(session).await?;
            let outcome = match Request::parse(&text) {
                Ok(request) => {
                    let mut work = pin!(session.perform(request, control.as_ref()));
                    tokio::select! {
                        outcome = &mut work => outcome?,
                        // Keeps noticing a viewer that leaves meanwhile.
                        early = self.receive(session) => {
                            early?;
                            return Err(Fault::Invalid.into());
                        }
                    }
                }
                Err(fault) => Err(fault),
            };
            match outcome {
                Ok(Done::Seen(View { page, image })) => {
                    let shown = json!({ "type": "frame", "url": page.url, "tabs": page.tabs });
                    self.send(text_message(&shown)).await?;
                    self.send(Message::Binary(image.into())).await?;
                    continue;
                }
                Ok(Done::Taken(taken)) => control = Some(Arc::new(taken)),
                Ok(Done::Released) => control = None,
                Ok(Done::Acted) => {}
                Err(fault) => {
                    self.send(error(fault)).await?;
                    continue;
                }
            }
            self.send(text_message(&json!({ "type": "ok" }))).await?;
        }
    }

    /// Next request, meanwhile pinging the viewer and checking `session`.
    /// A binary message is `Invalid`; a close, a transport error (including
    /// an oversized message), the end of the stream, or a silent viewer is
    /// `Gone`. Giving up on it loses no message.
    async fn receive(&mut self, session: &Session) -> Result<Utf8Bytes, Stop> {
        loop {
            tokio::select! {
                message = self.socket.recv() => {
                    self.last_seen = Instant::now();
                    match message {
                        Some(Ok(Message::Text(text))) => return Ok(text),
                        Some(Ok(Message::Binary(_))) => return Err(Fault::Invalid.into()),
                        Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                        Some(Ok(Message::Close(_)) | Err(_)) | None => return Err(Stop::Gone),
                    }
                }
                _ = self.poll.tick() => {
                    if self.last_seen.elapsed() >= IDLE_TIMEOUT {
                        return Err(Stop::Gone);
                    }
                    session.check().await?;
                    self.send(Message::Ping(Default::default())).await?;
                }
            }
        }
    }

    async fn send(&mut self, message: Message) -> Result<(), Stop> {
        viewer::send(self.socket, message).await
    }
}

fn text_message(value: &Value) -> Message {
    Message::Text(value.to_string().into())
}

fn error(fault: Fault) -> Message {
    text_message(&json!({ "type": "error", "code": fault.code() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_and_release_are_exact_and_everything_else_is_an_action() {
        assert!(matches!(
            Request::parse(r#"{"type":"take"}"#),
            Ok(Request::Take)
        ));
        assert!(matches!(
            Request::parse(r#"{"type":"release"}"#),
            Ok(Request::Release)
        ));
        assert!(matches!(
            Request::parse(r#"{"type":"frame"}"#),
            Ok(Request::Frame)
        ));
        assert!(matches!(
            Request::parse(r#"{"type":"reload"}"#),
            Ok(Request::Act(Action::Reload {}))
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
            r#"{"type":"frame","bot_id":2}"#,
            r#"{"type":"snapshot"}"#,
            r#"{"action":{"type":"reload"}}"#,
        ] {
            assert!(matches!(Request::parse(bad), Err(Fault::Invalid)), "{bad}");
        }
    }
}
