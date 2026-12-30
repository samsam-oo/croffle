//! Bounded, multiplexed device RPC at `GET /rpc`. The legacy `/ws` stream
//! and HTTP handlers remain independent during the first migration phase.

use std::collections::BTreeMap;
use std::future::poll_fn;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::task::Poll;
use std::time::Duration;

use axum::Extension;
use axum::extract::State;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::http::HeaderMap;
use axum::response::Response;
use croffle_proto::v1::rpc_frame::Payload;
use croffle_proto::v1::{self, RpcFrame};
use croffle_proto::{MAX_RPC_BYTES, decode_rpc, encode_rpc};
use futures_util::future::BoxFuture;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{self, Instant, MissedTickBehavior};

use crate::Fault;
use crate::auth::{Contact, Kind};
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::user_agent::Client;

mod calls;

pub const PROTOCOL: &str = "croffle.rpc.v1";
pub const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);
pub const SEND_TIMEOUT: Duration = Duration::from_secs(10);
pub const MAX_CALLS: usize = 16;
pub const MAX_UPLOADS: usize = 6;
const MAX_TIMEOUT_MS: u32 = 180_000;

/// Upgrade headers never select a workspace: only the authenticated first
/// protobuf frame may do so, exactly as on the legacy event stream.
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
        .max_message_size(MAX_RPC_BYTES)
        .max_frame_size(MAX_RPC_BYTES)
        .write_buffer_size(0)
        .max_write_buffer_size(4 * MAX_RPC_BYTES)
        .on_upgrade(move |socket| run(socket, state, from))
}

#[derive(Debug)]
enum Stop {
    Gone,
    Close(Fault),
}

impl From<Fault> for Stop {
    fn from(fault: Fault) -> Self {
        Self::Close(fault)
    }
}

/// A credit becomes usable only when the writer actually sends it. Zero
/// means no outstanding credit; an offset is represented as offset + 1.
#[derive(Default)]
struct Life {
    cancelled: AtomicBool,
    credit: AtomicU64,
}

struct Output {
    frame: RpcFrame,
    life: Option<Arc<Life>>,
    sent: Option<oneshot::Sender<()>>,
}

#[derive(Clone)]
struct Replies {
    id: u32,
    life: Arc<Life>,
    output: mpsc::Sender<Output>,
}

impl Replies {
    /// One acknowledged frame per worker bounds replay memory and ensures
    /// `Subscribed` follows every replay event on the wire.
    async fn send(&self, payload: Payload) -> Result<(), &'static str> {
        let (sent, received) = oneshot::channel();
        self.output
            .send(Output {
                frame: frame(self.id, payload),
                life: Some(self.life.clone()),
                sent: Some(sent),
            })
            .await
            .map_err(|_| "unavailable")?;
        received.await.map_err(|_| "unavailable")
    }
}

type Outcome = Result<Option<Payload>, &'static str>;

struct Call {
    work: BoxFuture<'static, Outcome>,
    life: Arc<Life>,
    chunks: Option<mpsc::Sender<v1::RpcChunk>>,
    subscription: bool,
}

async fn run(mut socket: WebSocket, mut state: AppState, from: Contact) {
    let authenticated = time::timeout(AUTH_TIMEOUT, async {
        let auth = receive_auth(&mut socket).await?;
        let device =
            crate::accounts::routing::authenticate(&mut state, &auth.key, Kind::Device).await?;
        state.auth.connected(device, from, None).await?;
        state.auth.check(device, Kind::Device).await?;
        let ready = frame(0, Payload::Ready(v1::RpcReady { device_id: device }));
        write(&mut socket, ready).await?;
        Ok::<_, Stop>(device)
    })
    .await;
    let device = match authenticated {
        Ok(Ok(device)) => device,
        Ok(Err(Stop::Gone)) => return,
        Ok(Err(Stop::Close(fault))) => {
            close(&mut socket, fault).await;
            return;
        }
        Err(_) => {
            close(&mut socket, Fault::Unauthorized).await;
            return;
        }
    };
    let (mut sink, stream) = socket.split();
    let result = serve(&mut sink, stream, state, device).await;
    if let Err(Stop::Close(fault)) = result {
        let _ = time::timeout(
            SEND_TIMEOUT,
            write_sink(&mut sink, frame(0, error(fault.code()))),
        )
        .await;
        let _ = time::timeout(
            SEND_TIMEOUT,
            sink.send(Message::Close(Some(CloseFrame {
                code: close_code::POLICY,
                reason: fault.code().into(),
            }))),
        )
        .await;
    }
}

async fn receive_auth(socket: &mut WebSocket) -> Result<v1::Authenticate, Stop> {
    loop {
        match socket.recv().await {
            Some(Ok(Message::Binary(bytes))) => {
                let frame = decode_rpc(&bytes).map_err(|_| Fault::Invalid)?;
                return match frame {
                    RpcFrame {
                        id: 0,
                        timeout_ms: 0,
                        payload: Some(Payload::Authenticate(auth)),
                    } if auth.cursor == 0 => Ok(auth),
                    _ => Err(Fault::Invalid.into()),
                };
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            Some(Ok(Message::Text(_))) => return Err(Fault::Invalid.into()),
            _ => return Err(Stop::Gone),
        }
    }
}

/// The writer is a future in this select, not an awaited send in the read
/// branch: a stalled peer cannot prevent cancellation or call deadlines.
async fn serve(
    sink: &mut SplitSink<WebSocket, Message>,
    mut stream: SplitStream<WebSocket>,
    state: AppState,
    device: i64,
) -> Result<(), Stop> {
    let (output, received) = mpsc::channel(MAX_CALLS);
    let writing = writer(sink, received, &state, device);
    tokio::pin!(writing);
    let mut calls = BTreeMap::<u32, Call>::new();
    let mut highest = 0;
    let mut poll = time::interval(POLL_INTERVAL);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    poll.reset();
    loop {
        let has_calls = !calls.is_empty();
        tokio::select! {
            result = &mut writing => return result,
            message = stream.next() => {
                let incoming = match message {
                    Some(Ok(Message::Binary(bytes))) => decode_rpc(&bytes).map_err(|_| Fault::Invalid)?,
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    Some(Ok(Message::Text(_))) => return Err(Fault::Invalid.into()),
                    _ => return Err(Stop::Gone),
                };
                dispatch(incoming, &mut highest, &mut calls, &output, &state, device)?;
            }
            (id, result) = next_call(&mut calls), if has_calls => {
                let Some(call) = calls.remove(&id) else { continue };
                match result {
                    Ok(Some(payload)) => enqueue(&output, id, payload, Some(call.life))?,
                    Ok(None) => {}
                    Err(code) => {
                        call.life.cancelled.store(true, Ordering::Release);
                        enqueue(&output, id, error(code), None)?;
                    }
                }
            }
            _ = poll.tick() => {
                match time::timeout(SEND_TIMEOUT, state.auth.check(device, Kind::Device)).await {
                    Ok(result) => result?,
                    Err(_) => return Err(Fault::Unavailable.into()),
                }
            }
        }
    }
}

async fn next_call(calls: &mut BTreeMap<u32, Call>) -> (u32, Outcome) {
    poll_fn(|cx| {
        for (&id, call) in calls.iter_mut() {
            if let Poll::Ready(result) = call.work.as_mut().poll(cx) {
                return Poll::Ready((id, result));
            }
        }
        Poll::Pending
    })
    .await
}

fn dispatch(
    incoming: RpcFrame,
    highest: &mut u32,
    calls: &mut BTreeMap<u32, Call>,
    output: &mpsc::Sender<Output>,
    state: &AppState,
    device: i64,
) -> Result<(), Stop> {
    let RpcFrame {
        id,
        timeout_ms,
        payload,
    } = incoming;
    let payload = payload.ok_or(Fault::Invalid)?;
    match payload {
        Payload::Ping(ping) if id == 0 && timeout_ms == 0 => {
            return enqueue(output, 0, Payload::Ping(ping), None);
        }
        Payload::Cancel(_) if id != 0 && timeout_ms == 0 && id <= *highest => {
            if let Some(call) = calls.remove(&id) {
                call.life.cancelled.store(true, Ordering::Release);
                // Removing the owned future immediately drops database work,
                // pending uploads and any held aggregate upload permit.
            }
            return Ok(());
        }
        Payload::Chunk(chunk) if id != 0 && timeout_ms == 0 && id <= *highest => {
            let Some(call) = calls.get(&id) else {
                return Ok(());
            };
            let valid_credit = call
                .life
                .credit
                .compare_exchange(
                    u64::from(chunk.offset) + 1,
                    0,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok();
            if !valid_credit
                || call
                    .chunks
                    .as_ref()
                    .is_none_or(|chunks| chunks.try_send(chunk).is_err())
            {
                if let Some(call) = calls.remove(&id) {
                    call.life.cancelled.store(true, Ordering::Release);
                }
                return enqueue(output, id, error("invalid"), None);
            }
            return Ok(());
        }
        Payload::Subscribe(_)
        | Payload::MarkRead(_)
        | Payload::Upload(_)
        | Payload::ListFiles(_)
        | Payload::Download(_) => {}
        _ => return Err(Fault::Invalid.into()),
    }
    if id == 0 || id <= *highest || !(1..=MAX_TIMEOUT_MS).contains(&timeout_ms) {
        return Err(Fault::Invalid.into());
    }
    *highest = id;
    let subscription = matches!(&payload, Payload::Subscribe(_));
    let upload = matches!(&payload, Payload::Upload(_));
    if calls.len() >= MAX_CALLS
        || (subscription && calls.values().any(|call| call.subscription))
        || (upload && calls.values().filter(|call| call.chunks.is_some()).count() >= MAX_UPLOADS)
    {
        return enqueue(output, id, error("limited"), None);
    }
    let life = Arc::new(Life::default());
    let replies = Replies {
        id,
        life: life.clone(),
        output: output.clone(),
    };
    let (chunks, receiving) = if upload {
        let (send, receive) = mpsc::channel(1);
        (Some(send), Some(receive))
    } else {
        (None, None)
    };
    let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
    calls.insert(
        id,
        Call {
            work: Box::pin(calls::run(
                state.clone(),
                device,
                payload,
                deadline,
                replies,
                receiving,
            )),
            life,
            chunks,
            subscription,
        },
    );
    Ok(())
}

fn enqueue(
    output: &mpsc::Sender<Output>,
    id: u32,
    payload: Payload,
    life: Option<Arc<Life>>,
) -> Result<(), Stop> {
    output
        .try_send(Output {
            frame: frame(id, payload),
            life,
            sent: None,
        })
        .map_err(|_| Stop::Close(Fault::Limited))
}

async fn writer(
    sink: &mut SplitSink<WebSocket, Message>,
    mut output: mpsc::Receiver<Output>,
    state: &AppState,
    device: i64,
) -> Result<(), Stop> {
    while let Some(output) = output.recv().await {
        if output
            .life
            .as_ref()
            .is_some_and(|life| life.cancelled.load(Ordering::Acquire))
        {
            continue;
        }
        let credit = match &output.frame.payload {
            Some(Payload::Credit(credit)) => Some(credit.offset),
            _ => None,
        };
        time::timeout(SEND_TIMEOUT, async {
            state.auth.check(device, Kind::Device).await?;
            if output
                .life
                .as_ref()
                .is_some_and(|life| life.cancelled.load(Ordering::Acquire))
            {
                return Ok(());
            }
            write_sink(sink, output.frame).await
        })
        .await
        .map_err(|_| Stop::Gone)??;
        if let (Some(offset), Some(life)) = (credit, &output.life) {
            life.credit.store(u64::from(offset) + 1, Ordering::Release);
        }
        if let Some(sent) = output.sent {
            let _ = sent.send(());
        }
    }
    Err(Stop::Gone)
}

fn frame(id: u32, payload: Payload) -> RpcFrame {
    RpcFrame {
        id,
        timeout_ms: 0,
        payload: Some(payload),
    }
}

fn error(code: &'static str) -> Payload {
    Payload::Error(v1::Error {
        code: code.to_owned(),
    })
}

async fn write(socket: &mut WebSocket, frame: RpcFrame) -> Result<(), Stop> {
    let bytes = encode_rpc(&frame).map_err(|_| Fault::Unavailable)?;
    time::timeout(SEND_TIMEOUT, socket.send(Message::Binary(bytes.into())))
        .await
        .map_err(|_| Stop::Gone)?
        .map_err(|_| Stop::Gone)
}

async fn write_sink(sink: &mut SplitSink<WebSocket, Message>, frame: RpcFrame) -> Result<(), Stop> {
    let bytes = encode_rpc(&frame).map_err(|_| Fault::Unavailable)?;
    sink.send(Message::Binary(bytes.into()))
        .await
        .map_err(|_| Stop::Gone)
}

async fn close(socket: &mut WebSocket, fault: Fault) {
    let _ = write(socket, frame(0, error(fault.code()))).await;
    let _ = time::timeout(
        SEND_TIMEOUT,
        socket.send(Message::Close(Some(CloseFrame {
            code: close_code::POLICY,
            reason: fault.code().into(),
        }))),
    )
    .await;
}
