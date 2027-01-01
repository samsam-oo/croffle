//! Bounded, multiplexed device RPC and the app event log at `GET /rpc`.

use std::collections::BTreeMap;
use std::future::poll_fn;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::task::Poll;
use std::time::Duration;

use axum::Extension;
use axum::extract::State;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::http::{HeaderMap, header};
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
mod domain;
mod log;
#[cfg(test)]
pub(crate) mod testing;

/// Only admitted, sanitized HTTP upgrade context may reach domain methods.
/// An invoke cannot supply headers or select another client address.
pub(super) struct Origin {
    pub(super) headers: HeaderMap,
    pub(super) client: ClientAddr,
    /// Whether the last subscription here took friend and group chats, so that
    /// the page knows them in the answers to later calls too.
    pub(super) rooms: AtomicBool,
}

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
    mut headers: HeaderMap,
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
    let cookie = match crate::mcp::oauth::bind_rpc(&mut headers, &address) {
        Ok(cookie) => cookie,
        Err(fault) => return http::fault(fault),
    };
    let origin = Arc::new(Origin {
        headers,
        client: address,
        rooms: AtomicBool::new(false),
    });
    let mut response = upgrade
        .max_message_size(MAX_RPC_BYTES)
        .max_frame_size(MAX_RPC_BYTES)
        .write_buffer_size(0)
        .max_write_buffer_size(4 * MAX_RPC_BYTES)
        .on_upgrade(move |socket| run(socket, state, from, origin));
    if let Some(cookie) = cookie {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

#[derive(Debug)]
enum Stop {
    Gone,
    Reconnect,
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

enum Outgoing {
    Rpc(RpcFrame),
    Probe(i64),
    /// The only output permitted after this connection revokes itself.
    /// No domain-controlled data or metadata may enter this receipt.
    Revoked(u32),
}

struct Output {
    message: Outgoing,
    life: Option<Arc<Life>>,
    sent: Option<oneshot::Sender<()>>,
}

#[derive(Clone)]
pub(super) struct Replies {
    id: u32,
    life: Arc<Life>,
    output: mpsc::Sender<Output>,
}

impl Replies {
    /// One acknowledged frame per worker bounds replay memory and ensures
    /// `Subscribed` follows every replay event on the wire.
    pub(super) async fn send(&self, payload: Payload) -> Result<(), &'static str> {
        self.write(Outgoing::Rpc(frame(self.id, payload))).await
    }

    pub(super) async fn probe(&self, cursor: i64) -> Result<(), &'static str> {
        self.write(Outgoing::Probe(cursor)).await
    }

    async fn revoked(&self) -> Result<(), &'static str> {
        self.write(Outgoing::Revoked(self.id)).await
    }

    async fn write(&self, message: Outgoing) -> Result<(), &'static str> {
        let (sent, received) = oneshot::channel();
        self.output
            .send(Output {
                message,
                life: Some(self.life.clone()),
                sent: Some(sent),
            })
            .await
            .map_err(|_| "unavailable")?;
        received.await.map_err(|_| "unavailable")
    }
}

type Outcome = Result<Option<Payload>, &'static str>;

#[derive(Clone)]
struct Session {
    state: AppState,
    device: i64,
    origin: Arc<Origin>,
    actions: log::Actions,
    revocations: Arc<AtomicUsize>,
}

struct Call {
    work: BoxFuture<'static, Outcome>,
    life: Arc<Life>,
    chunks: Option<mpsc::Sender<v1::RpcChunk>>,
    subscription: bool,
}

async fn run(mut socket: WebSocket, mut state: AppState, from: Contact, origin: Arc<Origin>) {
    let drain = state.drain().clone();
    let authenticated = tokio::select! {
        biased;
        () = drain.reconnecting() => {
            reconnect(&mut socket).await;
            return;
        }
        result = time::timeout(AUTH_TIMEOUT, async {
        let auth = receive_auth(&mut socket).await?;
        let device =
            crate::accounts::routing::authenticate(&mut state, &auth.key, Kind::Device).await?;
        let contacted = state.auth.try_connected(device, from, None).await?;
        state.auth.check(device, Kind::Device).await?;
        let ready = frame(0, Payload::Ready(v1::RpcReady { device_id: device }));
        write(&mut socket, ready).await?;
        Ok::<_, Stop>((device, contacted))
        }) => result,
    };
    let (device, contacted) = match authenticated {
        Ok(Ok(result)) => result,
        Ok(Err(Stop::Gone | Stop::Reconnect)) => return,
        Ok(Err(Stop::Close(fault))) => {
            close(&mut socket, fault).await;
            return;
        }
        Err(_) => {
            // No key was refused: a page that slept or a busy database was
            // late. `Unauthorized` would have the device forget its key.
            close(&mut socket, Fault::Unavailable).await;
            return;
        }
    };
    let (mut sink, stream) = socket.split();
    let result = serve(
        &mut sink,
        stream,
        state,
        device,
        origin,
        (!contacted).then_some(from),
    )
    .await;
    if matches!(result, Err(Stop::Reconnect)) {
        let _ = time::timeout(
            croffle_engine_core::drain::CLOSE_GRACE,
            sink.send(Message::Close(Some(CloseFrame {
                code: 1012,
                reason: "reconnect".into(),
            }))),
        )
        .await;
        return;
    }
    if let Err(Stop::Close(fault)) = result {
        let _ = time::timeout(
            SEND_TIMEOUT,
            write_sink(&mut sink, frame(0, error(fault.code()))),
        )
        .await;
        let _ = time::timeout(
            SEND_TIMEOUT,
            sink.send(Message::Close(Some(CloseFrame {
                code: closing_code(fault),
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
    origin: Arc<Origin>,
    deferred_contact: Option<Contact>,
) -> Result<(), Stop> {
    let _connected = state.notifications.connected(device);
    let drain = state.drain().clone();
    let session = Session {
        state,
        device,
        origin,
        actions: log::Actions::default(),
        revocations: Arc::new(AtomicUsize::new(0)),
    };
    let sent_probe = AtomicI64::new(0);
    let (output, received) = mpsc::channel(MAX_CALLS);
    let writing = writer(
        sink,
        received,
        &session.state,
        device,
        &sent_probe,
        &session.revocations,
    );
    tokio::pin!(writing);
    let validity = watch_auth(&session.state, device, &session.revocations);
    tokio::pin!(validity);
    let contacting = async {
        if let Some(from) = deferred_contact {
            session.state.auth.connected(device, from, None).await?;
        }
        Ok::<_, Fault>(())
    };
    tokio::pin!(contacting);
    let mut contact_pending = deferred_contact.is_some();
    let mut calls = BTreeMap::<u32, Call>::new();
    let mut highest = 0;
    loop {
        let has_calls = !calls.is_empty();
        tokio::select! {
            () = drain.reconnecting() => return Err(Stop::Reconnect),
            result = &mut writing => return result,
            result = &mut validity => return result,
            result = &mut contacting, if contact_pending => {
                contact_pending = false;
                match result {
                    Ok(()) => {}
                    Err(Fault::Unauthorized) if session.revocations.load(Ordering::Acquire) != 0 => {}
                    Err(fault) => return Err(fault.into()),
                }
            }
            message = stream.next() => {
                let incoming = match message {
                    Some(Ok(Message::Binary(bytes))) => decode_rpc(&bytes).map_err(|_| Fault::Invalid)?,
                    Some(Ok(Message::Pong(bytes))) => {
                        if let Some(cursor) = receipt(&bytes, sent_probe.load(Ordering::Acquire)) {
                            session.state.notifications.acknowledge(device, cursor);
                        }
                        continue;
                    }
                    Some(Ok(Message::Ping(_))) => continue,
                    Some(Ok(Message::Text(_))) => return Err(Fault::Invalid.into()),
                    _ => return Err(Stop::Gone),
                };
                dispatch(incoming, &mut highest, &mut calls, &output, &session)?;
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
        }
    }
}

/// An idle revocation check must not block reads, cancellation, or deadlines
/// while its database request is pending.
async fn watch_auth(state: &AppState, device: i64, revocations: &AtomicUsize) -> Result<(), Stop> {
    let mut poll = time::interval(POLL_INTERVAL);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    poll.reset();
    loop {
        poll.tick().await;
        match time::timeout(SEND_TIMEOUT, state.auth.check(device, Kind::Device))
            .await
            .map_err(|_| Fault::Unavailable)?
        {
            Ok(()) => {}
            // Only the fixed self-revocation receipt may still be sent.
            // Its bounded call lifetime ends on cancel, timeout or disconnect.
            Err(Fault::Unauthorized) if revocations.load(Ordering::Acquire) != 0 => {}
            Err(fault) => return Err(fault.into()),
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
    session: &Session,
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
        | Payload::Download(_)
        | Payload::Invoke(_)
        | Payload::SendChat(_)
        | Payload::Decide(_) => {}
        _ => return Err(Fault::Invalid.into()),
    }
    if id == 0 || id <= *highest || !(1..=MAX_TIMEOUT_MS).contains(&timeout_ms) {
        return Err(Fault::Invalid.into());
    }
    *highest = id;
    let subscription = matches!(&payload, Payload::Subscribe(_));
    if let Payload::Subscribe(subscribe) = &payload {
        session
            .origin
            .rooms
            .store(subscribe.rooms, Ordering::Release);
    }
    let upload = matches!(&payload, Payload::Upload(_))
        || matches!(&payload, Payload::Invoke(meta) if meta.size as usize > croffle_proto::RPC_CHUNK_BYTES);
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
                session.clone(),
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
            message: Outgoing::Rpc(frame(id, payload)),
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
    sent_probe: &AtomicI64,
    revocations: &AtomicUsize,
) -> Result<(), Stop> {
    while let Some(output) = output.recv().await {
        if output
            .life
            .as_ref()
            .is_some_and(|life| life.cancelled.load(Ordering::Acquire))
        {
            continue;
        }
        let credit = match &output.message {
            Outgoing::Rpc(RpcFrame {
                payload: Some(Payload::Credit(credit)),
                ..
            }) => Some(credit.offset),
            _ => None,
        };
        let probe = match &output.message {
            Outgoing::Probe(cursor) => Some(*cursor),
            _ => None,
        };
        let revoked = matches!(&output.message, Outgoing::Revoked(_));
        let written = time::timeout(SEND_TIMEOUT, async {
            if !revoked {
                match state.auth.check(device, Kind::Device).await {
                    Ok(()) => {}
                    Err(Fault::Unauthorized) if revocations.load(Ordering::Acquire) != 0 => {
                        return Ok(false);
                    }
                    Err(fault) => return Err(fault.into()),
                }
            } else if revocations.load(Ordering::Acquire) == 0 {
                return Err(Fault::Unauthorized.into());
            }
            if output
                .life
                .as_ref()
                .is_some_and(|life| life.cancelled.load(Ordering::Acquire))
            {
                return Ok::<_, Stop>(false);
            }
            match output.message {
                Outgoing::Rpc(frame) => write_sink(sink, frame).await?,
                Outgoing::Probe(cursor) => {
                    sink.send(Message::Ping(cursor.to_be_bytes().to_vec().into()))
                        .await
                        .map_err(|_| Stop::Gone)?;
                }
                Outgoing::Revoked(id) => {
                    write_sink(sink, revoked_receipt(id)).await?;
                }
            }
            Ok(true)
        })
        .await
        .map_err(|_| Stop::Gone)??;
        if !written {
            continue;
        }
        if let Some(cursor) = probe {
            sent_probe.fetch_max(cursor, Ordering::Release);
        }
        if let (Some(offset), Some(life)) = (credit, &output.life) {
            life.credit.store(u64::from(offset) + 1, Ordering::Release);
        }
        if let Some(sent) = output.sent {
            let _ = sent.send(());
        }
        if revoked {
            return Err(Fault::Unauthorized.into());
        }
    }
    Err(Stop::Gone)
}

fn revoked_receipt(id: u32) -> RpcFrame {
    frame(
        id,
        Payload::Reply(v1::RpcReply {
            status: 200,
            ..Default::default()
        }),
    )
}

fn closing_code(fault: Fault) -> u16 {
    if matches!(fault, Fault::Invalid) {
        close_code::INVALID
    } else {
        close_code::POLICY
    }
}

fn receipt(bytes: &[u8], sent: i64) -> Option<i64> {
    let cursor = i64::from_be_bytes(bytes.try_into().ok()?);
    (cursor > 0 && cursor <= sent).then_some(cursor)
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

async fn reconnect(socket: &mut WebSocket) {
    let _ = time::timeout(
        croffle_engine_core::drain::CLOSE_GRACE,
        socket.send(Message::Close(Some(CloseFrame {
            code: 1012,
            reason: "reconnect".into(),
        }))),
    )
    .await;
}

async fn close(socket: &mut WebSocket, fault: Fault) {
    let _ = write(socket, frame(0, error(fault.code()))).await;
    let _ = time::timeout(
        SEND_TIMEOUT,
        socket.send(Message::Close(Some(CloseFrame {
            code: closing_code(fault),
            reason: fault.code().into(),
        }))),
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::{Payload, closing_code, receipt, revoked_receipt};
    use crate::Fault;

    #[test]
    fn self_revocation_receipt_cannot_carry_domain_values() {
        let frame = revoked_receipt(17);
        assert_eq!(frame.id, 17);
        assert_eq!(frame.timeout_ms, 0);
        let Some(Payload::Reply(reply)) = frame.payload else {
            panic!("expected revocation reply");
        };
        assert_eq!(reply.status, 200);
        assert_eq!(reply.size, 0);
        assert_eq!(reply.offset, 0);
        assert!(reply.data.is_empty());
        assert!(reply.etag.is_empty());
        assert!(reply.mime.is_empty());
        assert!(reply.cookie.is_empty());
        assert!(!reply.browser);
    }

    #[test]
    fn invalid_protocol_closes_as_invalid_data_not_policy() {
        assert_eq!(closing_code(Fault::Invalid), 1007);
        assert_eq!(closing_code(Fault::Unauthorized), 1008);
        assert_eq!(closing_code(Fault::Forbidden), 1008);
    }

    #[test]
    fn notification_receipts_cannot_advance_beyond_sent_probes() {
        assert_eq!(receipt(&9_i64.to_be_bytes(), 9), Some(9));
        assert_eq!(receipt(&8_i64.to_be_bytes(), 9), Some(8));
        assert_eq!(receipt(&10_i64.to_be_bytes(), 9), None);
        assert_eq!(receipt(&0_i64.to_be_bytes(), 9), None);
        assert_eq!(receipt(&(-1_i64).to_be_bytes(), 9), None);
        assert_eq!(receipt(&[0; 7], 9), None);
        assert_eq!(receipt(&1_i64.to_be_bytes(), 0), None);
    }
}
