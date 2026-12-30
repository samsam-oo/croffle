//! Authenticated event stream at `GET /ws`.
//!
//! The handshake must offer the [`PROTOCOL`] subprotocol; the route guard in
//! [`crate::http`] has already refused query strings and cross-origin
//! browsers. Credentials never travel in the URL: the first frame must be a
//! binary `Authenticate` with a device key and a resume cursor, sent within
//! [`AUTH_TIMEOUT`]. Every frame is a validated `croffle.v1` envelope of at
//! most [`MAX_ENVELOPE_BYTES`].
//!
//! After authentication the engine records the connection for the device
//! list (the admitted client address, the coarse
//! [`Client`] of the upgrade request, and the time; see
//! [`Auth::connected`](crate::auth::Auth::connected)) and replays the
//! shared event log: a nonzero cursor resumes after it, while cursor 0
//! loads only the recent tail (`Events::recent`), so a long log never loads
//! whole; older events come from `POST /api/chat/history`. Channel messages
//! and channel-only sessions are left out of every replay and of the live
//! stream, which only move the cursor past them. Then it
//! sends `Ready` with the cursor reached and streams new events,
//! woken by [`Events::subscribe`](crate::events::Events::subscribe)
//! with a database poll every [`POLL_INTERVAL`] for other engine instances.
//! The device is checked against the database again for every page of
//! events and before every action, so a revoked device is disconnected
//! within one poll and a long replay stops at the next page.
//!
//! With the Apple gateway configured, the connection pings the device
//! after `Ready` and after each finished reply, question to the user, or
//! approval request it streamed; the answer tells [`crate::notifications`]
//! that the device has everything up to there. From authentication until it
//! ends, the connection also shows there that its device is not gone.
//!
//! Clients may send `Ping` (echoed), `SendChat`, and `Decide`. A message
//! runs in the background, at most [`MAX_CHATS`] per connection. Messages
//! of one session, from every connection, are answered one at a time in
//! the order they arrived, at most
//! [`MAX_QUEUED`](crate::chat::MAX_QUEUED) waiting or running per session
//! (further ones get `limited`), so a message sent during a reply waits
//! for it instead of interrupting it (see [`crate::chat`]); replies
//! of different bots stream side by side. A reply reaches every device
//! only as stored events (`ai_delta` and the rest), and a message keeps
//! waiting and running when the connection goes away. While a reloading
//! engine drains ([`Drain`](crate::chat::Drain)), messages (follow-ups
//! included), approvals, and cancelling still work and are answered before
//! it exits; only once nothing is left and it is about to exit does a new
//! message get `unavailable`, storing nothing.
//! An AI turn is cancelled over HTTP, not here. A message's model, effort,
//! and Fast mode override, or the one account it pins, applies to its turn
//! only (see [`crate::ai`]); `Ready` says that this engine honors a pinned
//! account (`chat_account_override`) and takes messages with images
//! (`chat_images`) and files (`chat_files`), which name uploads of this
//! device (modules `images` and `files`), and messages that answer another
//! one of their chat (`chat_replies`, module `chat::quote`), and that it can
//! fork chats and take messages back (`chat_branches`, over HTTP). An
//! override that [`ModelOverride::new`] refuses (for example a model that
//! looks like a credential, an effort its provider lacks, or Fast mode on a
//! model without it), or any in a group chat, whose bots always answer with
//! their saved choices, fails the message as `invalid` before anything is
//! stored.
//!
//! A node action the chat layer releases (typed by a user and allowed by
//! the classifier or its bot's approval policy, or approved) is sent as an MCP task
//! to a node through
//! [`Hub::execute`](crate::nodes::Hub::execute); the engine never executes
//! commands itself. Channel posts are the AI's tools and never released
//! here. Its output, withheld when it looks like a credential, is stored
//! as a `result` event, a failure as an `error` event with the [`Fault`]
//! code, both with the releasing device as actor. Approved actions run in
//! the background,
//! at most [`MAX_DISPATCHES`] per connection, so the connection keeps
//! serving meanwhile. Failures are reported as `Error` frames with a
//! [`Fault`] code and nothing else; frame contents are never logged.

use std::time::Duration;

use axum::Extension;
use axum::body::Bytes;
use axum::extract::State;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket, WebSocketUpgrade, close_code};
use axum::http::HeaderMap;
use axum::response::Response;
use croffle_proto::v1::envelope::Payload;
use croffle_proto::v1::{self, Envelope};
use croffle_proto::{MAX_CHAT_TEXT_BYTES, MAX_ENVELOPE_BYTES, decode_envelope, encode_envelope};
use tokio::sync::{broadcast, mpsc};
use tokio::time::{self, MissedTickBehavior};

use crate::Fault;
use crate::ai::ModelOverride;
use crate::auth::{Contact, Kind};
use crate::chat::{self, Action, Pass, Ticket};
use crate::guard;
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::user_agent::Client;

/// WebSocket subprotocol a client must offer: the wire package and version.
pub const PROTOCOL: &str = "croffle.v1";
/// Time a client has to send its `Authenticate` frame.
pub const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
/// Interval of the database poll and device check on an idle connection.
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);
/// Time one outgoing frame may take before a stalled client is dropped.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(10);
/// Approved actions one connection may have running at once; further
/// decisions get `limited` until one finishes.
pub const MAX_DISPATCHES: usize = 4;
/// Chat messages one connection may have running at once; further
/// messages get `limited` until one finishes.
pub const MAX_CHATS: usize = 8;

/// Outgoing bytes buffered before sending waits for the client.
const MAX_WRITE_BUFFER: usize = 4 * MAX_ENVELOPE_BYTES;

/// What a chat message or approved action running in the background hands
/// back to its connection: its outcome, and the drain pass it held, kept
/// until the connection has streamed what the work stored and reported
/// the outcome.
type Outcome = (Result<(), Fault>, Pass);

/// Upgrades `GET /ws` to the event stream.
pub async fn upgrade(
    State(state): State<AppState>,
    Extension(address): Extension<ClientAddr>,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let Ok(upgrade) = upgrade else {
        return http::fault(Fault::Invalid);
    };
    let upgrade = upgrade.protocols([PROTOCOL]);
    if upgrade.selected_protocol().is_none() {
        return http::fault(Fault::Invalid);
    }
    let from = Contact {
        ip: address.ip(),
        client: Client::from_headers(&headers),
    };
    upgrade
        .max_message_size(MAX_ENVELOPE_BYTES)
        .max_frame_size(MAX_ENVELOPE_BYTES)
        .max_write_buffer_size(MAX_WRITE_BUFFER)
        .on_upgrade(move |socket| async move {
            let mut connection = Connection {
                socket,
                state,
                from,
                device: 0,
                cursor: 0,
            };
            if let Err(Stop::Close(fault)) = connection.run().await {
                tracing::debug!(fault = fault.code(), "websocket closed");
                connection.close(fault).await;
            }
        })
}

/// Why a connection ends.
enum Stop {
    /// The client closed, vanished, or broke the transport.
    Gone,
    /// The engine ends the connection with an `Error` frame.
    Close(Fault),
}

impl From<Fault> for Stop {
    fn from(fault: Fault) -> Self {
        Self::Close(fault)
    }
}

struct Connection {
    socket: WebSocket,
    state: AppState,
    /// Admitted address and coarse client of the upgrade request.
    from: Contact,
    /// Authenticated device, zero until then.
    device: i64,
    /// Cursor through which every visible event was delivered.
    cursor: i64,
}

impl Connection {
    async fn run(&mut self) -> Result<(), Stop> {
        let auth = match time::timeout(AUTH_TIMEOUT, self.receive()).await {
            Err(_) => return Err(Fault::Unauthorized.into()),
            Ok(Ok(Payload::Authenticate(auth))) => auth,
            Ok(Ok(_)) => return Err(Fault::Invalid.into()),
            Ok(Err(stop)) => return Err(stop),
        };
        self.device =
            crate::accounts::routing::authenticate(&mut self.state, &auth.key, Kind::Device)
                .await?;
        self.state
            .auth
            .connected(self.device, self.from, None)
            .await?;
        let _open = self.state.notifications.connected(self.device);
        // Subscribe before the replay so that no wake-up is missed.
        let mut wakes = self.state.events.subscribe();
        if auth.cursor == 0 {
            // A fresh client gets the recent tail only, in cursor order, and
            // pages back over HTTP. Cursors commit in order, so paging from
            // the one reached misses nothing that commits meanwhile.
            let (recent, through) = self.state.events.recent().await?;
            self.state.auth.check(self.device, Kind::Device).await?;
            for event in recent {
                self.send(Payload::Event(event)).await?;
            }
            self.cursor = through;
        } else if auth.cursor > self.state.events.latest().await? {
            // The client knows a log this engine does not have.
            return Err(Fault::Conflict.into());
        } else {
            self.cursor = auth.cursor;
        }
        self.deliver().await?;
        self.send(Payload::Ready(v1::Ready {
            device_id: self.device,
            cursor: self.cursor,
            chat_account_override: true,
            chat_images: true,
            chat_files: true,
            chat_replies: true,
            chat_branches: true,
        }))
        .await?;
        self.probe().await?;
        self.serve(&mut wakes).await
    }

    async fn serve(&mut self, wakes: &mut broadcast::Receiver<()>) -> Result<(), Stop> {
        let mut poll = time::interval(POLL_INTERVAL);
        poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
        poll.reset();
        let mut subscribed = true;
        // Outcomes of messages and approved actions running in the
        // background. The capacities cover every running task, so a send
        // never waits.
        let (replied, mut replies) = mpsc::channel(MAX_CHATS);
        let mut chatting = 0;
        let (finished, mut outcomes) = mpsc::channel(MAX_DISPATCHES);
        let mut dispatching = 0;
        loop {
            tokio::select! {
                payload = self.receive() => match payload? {
                    Payload::Ping(ping) => self.send(Payload::Ping(ping)).await?,
                    Payload::SendChat(send) => {
                        let ticket = if chatting < MAX_CHATS {
                            self.state.auth.check(self.device, Kind::Device).await?;
                            // Refused only once a reloading engine is idle
                            // and about to exit.
                            let chat = &self.state.chat;
                            chat.drain().interactive().and_then(|pass| {
                                let ticket = chat.queue(send.session_id)?;
                                Ok((pass, ticket))
                            })
                        } else {
                            Err(Fault::Limited)
                        };
                        match ticket {
                            Ok((pass, ticket)) => {
                                self.start(send, ticket, pass, &replied);
                                chatting += 1;
                            }
                            Err(fault) => self.report(Err(fault)).await?,
                        }
                    }
                    Payload::Decide(decide) => {
                        let outcome = if dispatching < MAX_DISPATCHES {
                            let dispatched = self.decide(decide, &finished).await;
                            dispatching += usize::from(matches!(dispatched, Ok(true)));
                            dispatched.map(drop)
                        } else {
                            Err(Fault::Limited)
                        };
                        self.deliver().await?;
                        self.report(outcome).await?;
                    }
                    _ => return Err(Fault::Invalid.into()),
                },
                // Each pass is held until the events its work stored are
                // streamed and its outcome reported here, so a reloading
                // engine never exits before this connection has them.
                Some((outcome, _pass)) = replies.recv(), if chatting > 0 => {
                    chatting -= 1;
                    self.deliver().await?;
                    self.report(outcome).await?;
                }
                Some((outcome, _pass)) = outcomes.recv(), if dispatching > 0 => {
                    dispatching -= 1;
                    self.deliver().await?;
                    self.report(outcome).await?;
                }
                wake = wakes.recv(), if subscribed => match wake {
                    Ok(()) | Err(broadcast::error::RecvError::Lagged(_)) => self.deliver().await?,
                    // Without wake-ups the poll still delivers.
                    Err(broadcast::error::RecvError::Closed) => subscribed = false,
                },
                _ = poll.tick() => self.deliver().await?,
            }
        }
    }

    /// Next client envelope. Text frames and envelopes that fail validation
    /// are `Invalid`; a close, a transport error (including an oversized
    /// frame), or the end of the stream ends the connection silently.
    async fn receive(&mut self) -> Result<Payload, Stop> {
        loop {
            match self.socket.recv().await {
                Some(Ok(Message::Binary(bytes))) => {
                    return match decode_envelope(&bytes) {
                        Ok(Envelope {
                            payload: Some(payload),
                        }) => Ok(payload),
                        _ => Err(Fault::Invalid.into()),
                    };
                }
                Some(Ok(Message::Text(_))) => return Err(Fault::Invalid.into()),
                Some(Ok(Message::Pong(cursor))) => {
                    // Answers `probe`; never more than was sent.
                    if let Ok(cursor) = <[u8; 8]>::try_from(&cursor[..])
                        && let cursor @ 1.. = i64::from_be_bytes(cursor)
                        && cursor <= self.cursor
                    {
                        self.state.notifications.acknowledge(self.device, cursor);
                    }
                }
                Some(Ok(Message::Ping(_))) => {}
                Some(Ok(Message::Close(_)) | Err(_)) | None => return Err(Stop::Gone),
            }
        }
    }

    /// Sends every visible event after the cursor, page by page, re-checking
    /// the device for each page.
    async fn deliver(&mut self) -> Result<(), Stop> {
        loop {
            let (page, through) = self.state.events.visible(self.cursor).await?;
            self.state.auth.check(self.device, Kind::Device).await?;
            if through == self.cursor {
                return Ok(());
            }
            let notifies = page.iter().any(|event| {
                matches!(
                    event.kind.as_str(),
                    "assistant" | "ask_requested" | "approval_requested"
                )
            });
            for event in page {
                self.send(Payload::Event(event)).await?;
            }
            self.cursor = through;
            if notifies {
                self.probe().await?;
            }
        }
    }

    /// Asks the device, when the Apple gateway is configured, to show
    /// that it received everything up to the cursor: a pong returns it.
    async fn probe(&mut self) -> Result<(), Stop> {
        if !self.state.notifications.is_configured() {
            return Ok(());
        }
        let cursor = Bytes::copy_from_slice(&self.cursor.to_be_bytes());
        self.write(Message::Ping(cursor)).await
    }

    /// Answers a chat message at its place `ticket` in the background so
    /// that the connection keeps streaming and serving frames meanwhile;
    /// its outcome arrives on `replied` together with `pass`. Detached: the
    /// message still waits for its turn and its reply is stored when this
    /// connection goes away. `pass` keeps a reloading engine running until
    /// the reply, and the node action it hands back, are done and, while
    /// this connection lasts, streamed and reported over it.
    fn start(
        &self,
        send: v1::SendChat,
        ticket: Ticket,
        pass: Pass,
        replied: &mpsc::Sender<Outcome>,
    ) {
        let (state, device, replied) = (self.state.clone(), self.device, replied.clone());
        tokio::spawn(async move {
            let outcome = async {
                let model = send
                    .model_override
                    .map(|chosen| {
                        ModelOverride::new(
                            &chosen.provider,
                            &chosen.model,
                            chosen.effort.as_deref(),
                            chosen.use_saved_model,
                            chosen.fast,
                            chosen.account_id,
                        )
                    })
                    .transpose()?;
                let message = chat::Message {
                    text: &send.text,
                    uploads: chat::Uploads {
                        images: &send.image_ids,
                        files: &send.file_ids,
                    },
                    reply_to: send.reply_to,
                    model: model.as_ref(),
                };
                let action = state
                    .chat
                    .send_message(ticket, device, message, &state.channels)
                    .await?;
                match action {
                    Some(action) => release(&state, device, action, 0).await.map(drop),
                    None => Ok(()),
                }
            };
            // A connection gone meanwhile drops the pass with its outcome.
            let _ = replied.send((outcome.await, pass)).await;
        });
    }

    async fn report(&mut self, outcome: Result<(), Fault>) -> Result<(), Stop> {
        match outcome {
            Ok(()) => Ok(()),
            Err(fault) => self.send(error(fault)).await,
        }
    }

    /// Records a decision and, when approved, dispatches the action in the
    /// background; its outcome arrives on `finished` together with the pass
    /// that keeps a reloading engine running until then. Returns whether an
    /// action was dispatched.
    async fn decide(
        &mut self,
        decide: v1::Decide,
        finished: &mpsc::Sender<Outcome>,
    ) -> Result<bool, Fault> {
        self.state.auth.check(self.device, Kind::Device).await?;
        // Taken before the decision is stored, so an approved action keeps
        // a draining engine running; refused only once it is exiting.
        let pass = self.state.chat.drain().interactive()?;
        let Some(action) = self
            .state
            .chat
            .decide(self.device, decide.approval_id, decide.approve)
            .await?
        else {
            return Ok(false);
        };
        let (state, device, finished) = (self.state.clone(), self.device, finished.clone());
        // Detached: an approved action still runs and records its outcome
        // when this connection goes away.
        tokio::spawn(async move {
            let outcome = release(&state, device, action, decide.approval_id)
                .await
                .map(drop);
            let _ = finished.send((outcome, pass)).await;
        });
        Ok(true)
    }

    async fn send(&mut self, payload: Payload) -> Result<(), Stop> {
        let bytes = encode_envelope(&Envelope {
            payload: Some(payload),
        })
        .map_err(|_| Fault::Unavailable)?;
        self.write(Message::Binary(bytes.into())).await
    }

    async fn write(&mut self, message: Message) -> Result<(), Stop> {
        match time::timeout(SEND_TIMEOUT, self.socket.send(message)).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(Stop::Gone),
        }
    }

    /// Reports `fault` and closes with a matching close code.
    async fn close(&mut self, fault: Fault) {
        if self.send(error(fault)).await.is_err() {
            return;
        }
        let code = match fault {
            Fault::Invalid => close_code::INVALID,
            Fault::Limited | Fault::Runaway => close_code::AGAIN,
            Fault::Unavailable => close_code::ERROR,
            Fault::Unauthorized | Fault::Forbidden | Fault::Conflict => close_code::POLICY,
        };
        let frame = Message::Close(Some(CloseFrame {
            code,
            reason: Utf8Bytes::default(),
        }));
        let _ = time::timeout(SEND_TIMEOUT, self.socket.send(frame)).await;
    }
}

/// Runs `action` on a node open to its bot for `device` and records the
/// outcome as a `result` event, or the failure as an `error` event with its
/// code. The device is checked before dispatch and again before anything is
/// stored, so a revoked device releases and records nothing. Returns the
/// outcome once stored, its output exactly as in the event; the outer fault
/// is one that kept it from being released or stored.
pub(crate) async fn release(
    state: &AppState,
    device: i64,
    action: Action,
    approval_id: i64,
) -> Result<Result<String, Fault>, Fault> {
    state.auth.check(device, Kind::Device).await?;
    // A direct command releases its chat lease before dispatch, as does
    // an approval waiting for its device. The chat may since have retired.
    if !state.events.shows(action.session_id).await? {
        return Err(Fault::Invalid);
    }
    let outcome = state
        .nodes
        .execute(&state.pool, device, action.bot_id, &action.text)
        .await;
    let failed = outcome.as_ref().err().copied();
    let (kind, text) = match outcome {
        Ok(output) => {
            // Withheld before the cut, which could hide a credential's shape.
            let mut output = guard::withhold(output);
            output.truncate(output.floor_char_boundary(MAX_CHAT_TEXT_BYTES));
            ("result", output)
        }
        Err(fault) => ("error", fault.code().to_owned()),
    };
    state.auth.check(device, Kind::Device).await?;
    let stored = state
        .events
        .append(
            device,
            v1::Event {
                kind: kind.to_owned(),
                bot_id: action.bot_id,
                session_id: action.session_id,
                approval_id,
                text,
                ..v1::Event::default()
            },
        )
        .await?;
    Ok(failed.map_or(Ok(stored.text), Err))
}

fn error(fault: Fault) -> Payload {
    Payload::Error(v1::Error {
        code: fault.code().to_owned(),
    })
}
