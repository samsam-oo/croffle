//! Authenticated event stream at `GET /ws`.
//!
//! The handshake must offer the [`PROTOCOL`] subprotocol; the route guard in
//! [`crate::http`] has already refused query strings and cross-origin
//! browsers. Credentials never travel in the URL: the first frame must be a
//! binary `Authenticate` with a device key and a resume cursor, sent within
//! [`AUTH_TIMEOUT`]. Every frame is a validated `croffle.v1` envelope of at
//! most [`MAX_ENVELOPE_BYTES`].
//!
//! After authentication the engine bootstraps the default bot, replays the
//! shared event log after the cursor, sends `Ready`, and then streams new
//! events, woken by [`Events::subscribe`](crate::events::Events::subscribe)
//! with a database poll every [`POLL_INTERVAL`] for other engine instances.
//! The device is checked against the database again for every page of
//! events and before every action, so a revoked device is disconnected
//! within one poll and a long replay stops at the next page.
//!
//! Clients may send `Ping` (echoed), `SendChat` (streamed `Delta` frames,
//! then the stored events), and `Decide`. An action the chat layer releases
//! (allowed by the classifier or approved) is sent as an MCP task to a node
//! through [`Hub::execute`](crate::nodes::Hub::execute); the engine never
//! executes commands itself. A `/say` or `/react` goes only to the room it
//! was bound to through
//! [`Channels::dispatch`](crate::channels::Channels::dispatch), which
//! refuses it once that room is no longer linked. Its output is stored as a
//! `result` event, a failure as an `error` event with the [`Fault`] code,
//! both with the releasing device as actor. Approved actions run in the
//! background, at most [`MAX_DISPATCHES`] per connection, so the connection
//! keeps serving meanwhile. Failures are reported as `Error` frames with a
//! [`Fault`] code and nothing else; frame contents are never logged.

use std::time::Duration;

use axum::extract::State;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket, WebSocketUpgrade, close_code};
use axum::response::Response;
use croffle_proto::v1::envelope::Payload;
use croffle_proto::v1::{self, Envelope};
use croffle_proto::{MAX_CHAT_TEXT_BYTES, MAX_ENVELOPE_BYTES, decode_envelope, encode_envelope};
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;
use tokio::time::{self, MissedTickBehavior};

use crate::Fault;
use crate::auth::Kind;
use crate::chat::Action;
use crate::http::{self, AppState};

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

/// Streamed pieces buffered between the adapter and the socket.
const DELTA_QUEUE: usize = 32;
/// Outgoing bytes buffered before sending waits for the client.
const MAX_WRITE_BUFFER: usize = 4 * MAX_ENVELOPE_BYTES;

/// Upgrades `GET /ws` to the event stream.
pub async fn upgrade(
    State(state): State<AppState>,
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
        .max_message_size(MAX_ENVELOPE_BYTES)
        .max_frame_size(MAX_ENVELOPE_BYTES)
        .max_write_buffer_size(MAX_WRITE_BUFFER)
        .on_upgrade(move |socket| async move {
            let mut connection = Connection {
                socket,
                state,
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

/// A `SendChat` in progress: its streamed pieces and its outcome.
struct Job {
    session_id: i64,
    deltas: mpsc::Receiver<String>,
    task: JoinHandle<Result<(), Fault>>,
}

enum Step {
    Delta(String),
    Done(Result<(), Fault>),
}

impl Job {
    /// Next piece, or the outcome once every piece was taken.
    async fn step(&mut self) -> Step {
        tokio::select! {
            biased;
            Some(text) = self.deltas.recv() => Step::Delta(text),
            done = &mut self.task => Step::Done(done.unwrap_or(Err(Fault::Unavailable))),
        }
    }
}

struct Connection {
    socket: WebSocket,
    state: AppState,
    /// Authenticated device, zero until then.
    device: i64,
    /// Last event cursor delivered.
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
        let principal = self.state.auth.verify(&auth.key).await?;
        if principal.kind != Kind::Device {
            return Err(Fault::Forbidden.into());
        }
        self.device = principal.id;
        self.state.chat.bootstrap(self.device).await?;
        // Subscribe before the replay so that no wake-up is missed.
        let mut wakes = self.state.events.subscribe();
        if auth.cursor > self.state.events.latest().await? {
            // The client knows a log this engine does not have.
            return Err(Fault::Conflict.into());
        }
        self.cursor = auth.cursor;
        self.deliver(None).await?;
        self.send(Payload::Ready(v1::Ready {
            device_id: self.device,
            cursor: self.cursor,
        }))
        .await?;
        self.serve(&mut wakes).await
    }

    async fn serve(&mut self, wakes: &mut broadcast::Receiver<()>) -> Result<(), Stop> {
        let mut poll = time::interval(POLL_INTERVAL);
        poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
        poll.reset();
        let mut job: Option<Job> = None;
        let mut subscribed = true;
        // Outcomes of approved actions running in the background. The
        // capacity covers every running dispatch, so a send never waits.
        let (finished, mut outcomes) = mpsc::channel(MAX_DISPATCHES);
        let mut dispatching = 0;
        loop {
            tokio::select! {
                payload = self.receive() => match payload? {
                    Payload::Ping(ping) => self.send(Payload::Ping(ping)).await?,
                    Payload::SendChat(send) => {
                        // One reply at a time: a new message waits for the
                        // previous reply, which keeps reads bounded.
                        if let Some(mut previous) = job.take() {
                            self.wait(&mut previous).await?;
                        }
                        job = Some(self.start(send).await?);
                    }
                    Payload::Decide(decide) => {
                        let outcome = if dispatching < MAX_DISPATCHES {
                            let dispatched = self.decide(decide, &finished).await;
                            dispatching += usize::from(matches!(dispatched, Ok(true)));
                            dispatched.map(drop)
                        } else {
                            Err(Fault::Limited)
                        };
                        self.deliver(job.as_mut()).await?;
                        self.report(outcome).await?;
                    }
                    _ => return Err(Fault::Invalid.into()),
                },
                Some(outcome) = outcomes.recv(), if dispatching > 0 => {
                    dispatching -= 1;
                    self.deliver(job.as_mut()).await?;
                    self.report(outcome).await?;
                }
                Some(step) = async { Some(job.as_mut()?.step().await) }, if job.is_some() => match step {
                    Step::Delta(text) => {
                        let session_id = job.as_ref().map_or(0, |running| running.session_id);
                        self.delta(session_id, &text).await?;
                    }
                    Step::Done(outcome) => {
                        if let Some(mut finished) = job.take() {
                            self.finish(&mut finished, outcome).await?;
                        }
                    }
                },
                wake = wakes.recv(), if subscribed => match wake {
                    Ok(()) | Err(broadcast::error::RecvError::Lagged(_)) => {
                        self.deliver(job.as_mut()).await?;
                    }
                    // Without wake-ups the poll still delivers.
                    Err(broadcast::error::RecvError::Closed) => subscribed = false,
                },
                _ = poll.tick() => self.deliver(job.as_mut()).await?,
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
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                Some(Ok(Message::Close(_)) | Err(_)) | None => return Err(Stop::Gone),
            }
        }
    }

    /// Sends every event after the cursor, page by page, re-checking the
    /// device for each page.
    ///
    /// A reply's pieces are queued before its event is stored, so draining
    /// `job` after reading a page and before sending it puts every `Delta`
    /// ahead of the event that completes it.
    async fn deliver(&mut self, mut job: Option<&mut Job>) -> Result<(), Stop> {
        loop {
            let page = self.state.events.page(self.cursor).await?;
            self.state.auth.check(self.device, Kind::Device).await?;
            if let Some(job) = job.as_deref_mut() {
                while let Ok(text) = job.deltas.try_recv() {
                    self.delta(job.session_id, &text).await?;
                }
            }
            if page.is_empty() {
                return Ok(());
            }
            for event in page {
                self.cursor = event.cursor;
                self.send(Payload::Event(event)).await?;
            }
        }
    }

    /// Starts a chat reply in the background so that the connection keeps
    /// streaming and serving frames meanwhile.
    async fn start(&mut self, send: v1::SendChat) -> Result<Job, Stop> {
        self.state.auth.check(self.device, Kind::Device).await?;
        let (sender, deltas) = mpsc::channel(DELTA_QUEUE);
        let state = self.state.clone();
        let device = self.device;
        let session_id = send.session_id;
        let task = tokio::spawn(async move {
            let action = state
                .chat
                .send(device, session_id, &send.text, &state.channels, sender)
                .await?;
            match action {
                Some(action) => release(&state, device, action, 0).await,
                None => Ok(()),
            }
        });
        Ok(Job {
            session_id,
            deltas,
            task,
        })
    }

    /// Streams the rest of `job` and reports its outcome.
    async fn wait(&mut self, job: &mut Job) -> Result<(), Stop> {
        loop {
            match job.step().await {
                Step::Delta(text) => self.delta(job.session_id, &text).await?,
                Step::Done(outcome) => return self.finish(job, outcome).await,
            }
        }
    }

    /// Delivers the events a finished `job` stored, then its failure, if any.
    async fn finish(&mut self, job: &mut Job, outcome: Result<(), Fault>) -> Result<(), Stop> {
        self.deliver(Some(job)).await?;
        self.report(outcome).await
    }

    async fn report(&mut self, outcome: Result<(), Fault>) -> Result<(), Stop> {
        match outcome {
            Ok(()) => Ok(()),
            Err(fault) => self.send(error(fault)).await,
        }
    }

    /// Records a decision and, when approved, dispatches the action in the
    /// background; its outcome arrives on `finished`. Returns whether an
    /// action was dispatched.
    async fn decide(
        &mut self,
        decide: v1::Decide,
        finished: &mpsc::Sender<Result<(), Fault>>,
    ) -> Result<bool, Fault> {
        self.state.auth.check(self.device, Kind::Device).await?;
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
            let outcome = release(&state, device, action, decide.approval_id).await;
            let _ = finished.send(outcome).await;
        });
        Ok(true)
    }

    /// Streams one adapter piece, split to the wire limit on character
    /// boundaries; empty pieces are dropped.
    async fn delta(&mut self, session_id: i64, mut text: &str) -> Result<(), Stop> {
        while !text.is_empty() {
            let (piece, rest) = text.split_at(text.floor_char_boundary(MAX_CHAT_TEXT_BYTES));
            self.send(Payload::Delta(v1::Delta {
                session_id,
                text: piece.to_owned(),
            }))
            .await?;
            text = rest;
        }
        Ok(())
    }

    async fn send(&mut self, payload: Payload) -> Result<(), Stop> {
        let bytes = encode_envelope(&Envelope {
            payload: Some(payload),
        })
        .map_err(|_| Fault::Unavailable)?;
        match time::timeout(
            SEND_TIMEOUT,
            self.socket.send(Message::Binary(bytes.into())),
        )
        .await
        {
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
            Fault::Limited => close_code::AGAIN,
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

/// Runs `action` on a node, or sends a channel command to its bound room,
/// for `device` and records the outcome as a `result` event, or the failure
/// as an `error` event with its code. The device is checked before dispatch
/// and again before anything is stored, so a revoked device releases and
/// records nothing.
async fn release(
    state: &AppState,
    device: i64,
    action: Action,
    approval_id: i64,
) -> Result<(), Fault> {
    state.auth.check(device, Kind::Device).await?;
    let outcome = match &action.room {
        Some(room) => {
            state
                .channels
                .dispatch(&state.pool, device, &action.text, room)
                .await
        }
        None => state.nodes.execute(&state.pool, device, &action.text).await,
    };
    let (kind, text) = match outcome {
        Ok(mut output) => {
            output.truncate(output.floor_char_boundary(MAX_CHAT_TEXT_BYTES));
            ("result", output)
        }
        Err(fault) => ("error", fault.code().to_owned()),
    };
    state.auth.check(device, Kind::Device).await?;
    state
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
        .await
        .map(drop)
}

fn error(fault: Fault) -> Payload {
    Payload::Error(v1::Error {
        code: fault.code().to_owned(),
    })
}
