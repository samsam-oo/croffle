//! Typed media opening at `GET /rpc/media`, followed by the existing bounded
//! screen, browser, or live-screenshot stream.
//!
//! The socket follows the policy of [`crate::socket`]: the handshake must
//! offer the [`PROTOCOL`] subprotocol, the route guard in [`crate::http`]
//! has already refused query strings and cross-origin browsers, and the
//! first frame, sent within [`AUTH_TIMEOUT`], must be a binary
//! `RpcMediaOpen` with an active device key and a typed stream target.
//!
//! The engine then opens a stream to the node through
//! [`Hub::open`](crate::nodes::Hub::open), which requires the node's
//! `screen` scope. Until that succeeds a failure is one legacy `Error`
//! envelope with a [`Fault`] code, then a close
//! frame. On success it sends the single binary message [`READY`], and from
//! then on every binary message in either direction is raw RFB bytes of at
//! most [`MAX_MESSAGE`] bytes, relayed unchanged between the browser and the
//! node's local VNC server. The node never exposes a VNC port, and no
//! credential travels in a URL.
//!
//! The device and the node's grant are checked again every
//! [`POLL_INTERVAL`]; a revoked device, a withdrawn grant, a closed node
//! stream, or a stalled browser ends the connection with a close frame. The
//! node stream closes when the connection ends. Frame contents are never
//! logged.

use axum::extract::State;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket, WebSocketUpgrade, close_code};
use axum::response::Response;
use croffle_proto::v1::envelope::Payload;
use croffle_proto::v1::rpc_media_open::Stream as MediaStream;
use croffle_proto::v1::{self, Envelope};
use croffle_proto::{MAX_MEDIA_BYTES, decode_media, encode_envelope};
use futures_util::{Sink, SinkExt};
use tokio::time::{self, MissedTickBehavior};

use crate::Fault;
use crate::auth::Kind;
use crate::http::{self, AppState};
use crate::node_wire::{MAX_DATA, SCREEN};
use crate::nodes::Stream;
use crate::socket::{AUTH_TIMEOUT, POLL_INTERVAL, SEND_TIMEOUT};

/// Required protocol for typed media opening and the selected interactive stream.
pub const PROTOCOL: &str = "croffle.media.v1";

/// Message that marks successful typed opening and the switch to stream data.
pub const READY: &[u8] = b"ready";
/// Largest message in either direction: a typed opening before
/// [`READY`], one `rfb` payload after it.
pub const MAX_MESSAGE: usize = MAX_DATA;
const _: () = assert!(MAX_MEDIA_BYTES <= MAX_MESSAGE);

/// Outgoing bytes buffered before sending waits for the browser.
const MAX_WRITE_BUFFER: usize = 2 * crate::node_wire::MAX_IMAGE;

/// Upgrades the shared media endpoint. The first bounded binary message
/// authenticates the device and selects exactly one typed stream.
pub(crate) async fn upgrade(
    State(mut state): State<AppState>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let Ok(upgrade) = upgrade else {
        return http::fault(Fault::Invalid);
    };
    let upgrade = upgrade.protocols([PROTOCOL]);
    if upgrade.selected_protocol().is_none() {
        return http::fault(Fault::Invalid);
    }
    upgrade
        .max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .max_write_buffer_size(MAX_WRITE_BUFFER)
        .on_upgrade(move |mut socket| async move {
            let drain = state.drain().clone();
            let opened = tokio::select! {
                () = drain.reconnecting() => return reconnect(&mut socket).await,
                opened = opening(&mut socket, &mut state) => opened,
            };
            let (device, stream) = match opened {
                Ok(opened) => opened,
                Err(Stop::Close(fault)) => return refuse(&mut socket, fault).await,
                Err(Stop::Gone) => return,
            };
            match stream {
                MediaStream::Screen(node) => {
                    let mut viewer = Viewer {
                        socket,
                        state,
                        node,
                    };
                    let opened = tokio::select! {
                        () = drain.reconnecting() => return reconnect(&mut viewer.socket).await,
                        opened = viewer.open() => opened,
                    };
                    let outcome = match opened {
                        Ok(stream) => tokio::select! {
                            () = drain.reconnecting() => return reconnect(&mut viewer.socket).await,
                            result = viewer.relay(device, stream) => result,
                        },
                        Err(Stop::Close(fault)) => {
                            return refuse(&mut viewer.socket, fault).await;
                        }
                        Err(Stop::Gone) => return,
                    };
                    match outcome {
                        Ok(()) => close(&mut viewer.socket, close_code::NORMAL).await,
                        Err(Stop::Close(fault)) => {
                            tracing::debug!(fault = fault.code(), "screen stream closed");
                            close(&mut viewer.socket, code(fault)).await;
                        }
                        Err(Stop::Gone) => {}
                    }
                }
                MediaStream::Browser(browser) => {
                    let target = if browser.node == 0 {
                        crate::nodes::browser::Target::Default
                    } else {
                        crate::nodes::browser::Target::Node(browser.node)
                    };
                    crate::browser::stream(socket, state, device, target, browser.bot).await;
                }
                MediaStream::Screenshots(session) => {
                    crate::screenshots::stream(socket, state, device, session).await;
                }
            }
        })
}

/// Why a viewer's connection ends early.
pub(crate) enum Stop {
    /// The browser closed, vanished, or broke the transport.
    Gone,
    /// The engine ends the connection for this reason.
    Close(Fault),
}

impl From<Fault> for Stop {
    fn from(fault: Fault) -> Self {
        Self::Close(fault)
    }
}

struct Viewer {
    socket: WebSocket,
    state: AppState,
    node: i64,
}

impl Viewer {
    /// Opens the authenticated device's node stream before [`READY`].
    async fn open(&mut self) -> Result<Stream, Stop> {
        let stream = self.state.nodes.open(&self.state.pool, self.node).await?;
        send(&mut self.socket, Message::Binary(READY.into())).await?;
        Ok(stream)
    }

    /// Copies RFB bytes both ways until either side ends or a periodic
    /// check fails. `Ok` means the node ended the stream.
    async fn relay(&mut self, device: i64, mut stream: Stream) -> Result<(), Stop> {
        let mut poll = time::interval(POLL_INTERVAL);
        poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
        poll.reset();
        loop {
            tokio::select! {
                bytes = receive(&mut self.socket) => stream.send(bytes?).await?,
                bytes = stream.recv() => match bytes {
                    Some(bytes) => send(&mut self.socket, Message::Binary(bytes.into())).await?,
                    None => return Ok(()),
                },
                _ = poll.tick() => {
                    self.state.auth.check(device, Kind::Device).await?;
                    self.state.nodes.allowed(&self.state.pool, self.node, SCREEN).await?;
                }
            }
        }
    }
}

/// Authenticates an active device and selects its media stream. A node key
/// is forbidden; neither the key nor a target is accepted from the URL.
async fn opening(socket: &mut WebSocket, state: &mut AppState) -> Result<(i64, MediaStream), Stop> {
    let bytes = match time::timeout(AUTH_TIMEOUT, receive(socket)).await {
        Err(_) => return Err(Fault::Unauthorized.into()),
        Ok(result) => result?,
    };
    let open = decode_media(&bytes).map_err(|_| Fault::Invalid)?;
    let stream = open.stream.ok_or(Fault::Invalid)?;
    let device = crate::accounts::routing::authenticate(state, &open.key, Kind::Device).await?;
    Ok((device, stream))
}

/// Next non-empty binary message. Text is `Invalid`; a close, a transport
/// error (including an oversized message), or the end of the stream is
/// `Gone`.
async fn receive(socket: &mut WebSocket) -> Result<Vec<u8>, Stop> {
    loop {
        match socket.recv().await {
            Some(Ok(Message::Binary(bytes))) if bytes.is_empty() => {}
            Some(Ok(Message::Binary(bytes))) => return Ok(bytes.into()),
            Some(Ok(Message::Text(_))) => return Err(Fault::Invalid.into()),
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            Some(Ok(Message::Close(_)) | Err(_)) | None => return Err(Stop::Gone),
        }
    }
}

/// Sends `message` on a socket, or on the sending half of one.
pub(crate) async fn send(
    socket: &mut (impl Sink<Message> + Unpin),
    message: Message,
) -> Result<(), Stop> {
    match time::timeout(SEND_TIMEOUT, socket.send(message)).await {
        Ok(Ok(())) => Ok(()),
        _ => Err(Stop::Gone),
    }
}

/// Before [`READY`]: reports `fault` as an `Error` envelope and closes.
pub(crate) async fn refuse(socket: &mut WebSocket, fault: Fault) {
    let error = Envelope {
        payload: Some(Payload::Error(v1::Error {
            code: fault.code().to_owned(),
        })),
    };
    let Ok(bytes) = encode_envelope(&error) else {
        return;
    };
    if send(socket, Message::Binary(bytes.into())).await.is_ok() {
        close(socket, code(fault)).await;
    }
}

/// RFC 6455 service restart: reconnect rather than treat this as a policy error.
pub(crate) async fn reconnect(socket: &mut WebSocket) {
    let _ = time::timeout(
        croffle_engine_core::drain::CLOSE_GRACE,
        socket.send(Message::Close(Some(CloseFrame {
            code: 1012,
            reason: "reconnect".into(),
        }))),
    )
    .await;
}

pub(crate) async fn close(socket: &mut WebSocket, code: u16) {
    let frame = Message::Close(Some(CloseFrame {
        code,
        reason: Utf8Bytes::default(),
    }));
    let _ = send(socket, frame).await;
}

/// Close code for `fault`, as on [`crate::socket`].
pub(crate) fn code(fault: Fault) -> u16 {
    match fault {
        Fault::Invalid => close_code::INVALID,
        Fault::Limited | Fault::Runaway => close_code::AGAIN,
        Fault::Unavailable => close_code::ERROR,
        Fault::Unauthorized | Fault::Forbidden | Fault::Conflict => close_code::POLICY,
    }
}
