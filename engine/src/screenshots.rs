//! Live screenshots of one chat at `GET /api/sessions/{id}/screenshots`.
//!
//! When the AI gets a picture of a computer or browser as the result of its
//! own action, the engine also sends that picture to the pages showing the
//! chat ([`Events::screenshot`](crate::events::Events::screenshot)). The
//! socket follows the policy of [`crate::viewer`]: the handshake must offer
//! the [`PROTOCOL`] subprotocol, the route guard in [`crate::http`] has
//! already refused query strings and cross-origin browsers, and the first
//! message must be a binary `Authenticate` envelope with an active device key
//! and cursor `0`. A session that does not exist or that only a channel uses
//! is `Invalid`. A failure is one `Error` envelope with a [`Fault`] code,
//! then a close frame.
//!
//! On success the engine sends the binary message [`READY`], then one binary
//! message per picture: the cursor of the `ai_tool` or `approval_requested`
//! event of the action (8 bytes, big-endian), its source (one byte: `0` for a
//! computer, `1` for a browser), and the unchanged PNG or JPEG bytes, at most
//! [`MAX_IMAGE`]. After `ready` the client sends nothing: any message ends
//! the connection as `Invalid`.
//!
//! Pictures are live only. They are never stored, logged, or replayed: a page
//! gets those taken on this engine instance while it is connected, and one
//! too slow to keep up misses the oldest of the at most [`CAPACITY`] waiting
//! ones. The device and the event's session are checked against the database
//! before every picture, so a revoked device gets none and is disconnected.
//! An idle connection costs no query; it is only pinged every
//! [`PING_INTERVAL`] and dropped once silent for [`IDLE_TIMEOUT`].

use std::convert::Infallible;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::rejection::PathRejection;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::Response;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use croffle_proto::MAX_ENVELOPE_BYTES;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{self, Instant, MissedTickBehavior};

use crate::Fault;
use crate::auth::Kind;
use crate::browser::IDLE_TIMEOUT;
use crate::http::{self, AppState};
use crate::node_wire::MAX_IMAGE;
use crate::nodes::Image;
use crate::socket::PROTOCOL;
use crate::viewer::{self, READY, Stop};

/// Pictures of the whole engine waiting for its slowest connection. Bounds
/// their memory to this many times [`MAX_IMAGE`]; older ones are dropped.
pub(crate) const CAPACITY: usize = 8;
/// Interval of the pings that notice a page that vanished.
const PING_INTERVAL: Duration = Duration::from_secs(10);
/// Bytes before the image: the cursor and the source.
const HEADER: usize = size_of::<i64>() + 1;

/// A picture on its way to the pages showing `session`.
#[derive(Clone)]
pub(crate) struct Shot {
    session: i64,
    cursor: i64,
    /// The whole message, shared by every connection.
    message: Bytes,
}

impl Shot {
    /// The picture `image` of the action logged at `cursor`; `None` only for
    /// data that is not base64, which no [`Image`] of a node or browser is.
    pub(crate) fn new(session: i64, cursor: i64, browser: bool, image: &Image) -> Option<Self> {
        let mut message =
            Vec::with_capacity(HEADER + base64::decoded_len_estimate(image.data.len()));
        message.extend_from_slice(&cursor.to_be_bytes());
        message.push(u8::from(browser));
        STANDARD.decode_vec(&image.data, &mut message).ok()?;
        Some(Self {
            session,
            cursor,
            message: message.into(),
        })
    }
}

/// Upgrades `GET /api/sessions/{id}/screenshots` to the live screenshots of
/// session `id`.
pub(crate) async fn upgrade(
    State(state): State<AppState>,
    session: Result<Path<i64>, PathRejection>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let (Ok(Path(session)), Ok(upgrade)) = (session, upgrade) else {
        return http::fault(Fault::Invalid);
    };
    if session <= 0 {
        return http::fault(Fault::Invalid);
    }
    let upgrade = upgrade.protocols([PROTOCOL]);
    if upgrade.selected_protocol().is_none() {
        return http::fault(Fault::Invalid);
    }
    upgrade
        .max_message_size(MAX_ENVELOPE_BYTES)
        .max_frame_size(MAX_ENVELOPE_BYTES)
        .max_write_buffer_size(2 * MAX_IMAGE)
        .on_upgrade(move |socket| async move {
            let mut feed = Feed {
                socket,
                state,
                session,
            };
            let (device, shots) = match feed.open().await {
                Ok(opened) => opened,
                Err(Stop::Close(fault)) => return viewer::refuse(&mut feed.socket, fault).await,
                Err(Stop::Gone) => return,
            };
            let Err(stop) = feed.serve(device, shots).await;
            if let Stop::Close(fault) = stop {
                tracing::debug!(fault = fault.code(), "screenshot stream closed");
                viewer::close(&mut feed.socket, viewer::code(fault)).await;
            }
        })
}

/// One page's connection.
struct Feed {
    socket: WebSocket,
    state: AppState,
    session: i64,
}

impl Feed {
    /// Authenticates the device and checks the session; answers the device
    /// and its pictures from here on once [`READY`] was sent.
    async fn open(&mut self) -> Result<(i64, Receiver<Shot>), Stop> {
        let device = viewer::authenticate(&mut self.socket, &mut self.state).await?;
        if !self.state.events.shows(self.session).await? {
            return Err(Fault::Invalid.into());
        }
        // Before `ready`, so a client that saw it misses nothing after it.
        let shots = self.state.events.screenshots();
        viewer::send(&mut self.socket, Message::Binary(READY.into())).await?;
        Ok((device, shots))
    }

    /// Sends the session's pictures until the connection ends.
    async fn serve(&mut self, device: i64, mut shots: Receiver<Shot>) -> Result<Infallible, Stop> {
        let mut ping = time::interval(PING_INTERVAL);
        ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
        ping.reset();
        let mut last_seen = Instant::now();
        loop {
            tokio::select! {
                // The page first: a pong that arrived while a picture was
                // being sent counts before its silence is measured.
                biased;
                message = self.socket.recv() => {
                    last_seen = Instant::now();
                    match message {
                        Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                        Some(Ok(Message::Text(_) | Message::Binary(_))) => {
                            return Err(Fault::Invalid.into());
                        }
                        Some(Ok(Message::Close(_)) | Err(_)) | None => return Err(Stop::Gone),
                    }
                }
                _ = ping.tick() => {
                    if last_seen.elapsed() >= IDLE_TIMEOUT {
                        return Err(Stop::Gone);
                    }
                    self.state.auth.check(device, Kind::Device).await?;
                    viewer::send(&mut self.socket, Message::Ping(Bytes::new())).await?;
                }
                shot = shots.recv() => match shot {
                    Ok(shot) if shot.session == self.session => self.deliver(device, shot).await?,
                    // Another chat's, or some were dropped for being late.
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return Err(Fault::Unavailable.into()),
                },
            }
        }
    }

    /// Sends `shot` if a device may see its event, checking `device` last.
    async fn deliver(&mut self, device: i64, shot: Shot) -> Result<(), Stop> {
        if !self
            .state
            .events
            .shows_action(shot.session, shot.cursor)
            .await?
        {
            return Ok(());
        }
        self.state.auth.check(device, Kind::Device).await?;
        viewer::send(&mut self.socket, Message::Binary(shot.message)).await
    }
}
