//! A WebSocket to every server with which an open chat is shared, for what
//! this server sends there. The other server opens its own for the way back.
//!
//! The receiver calls the claimed domain back once, exactly as for a delivery
//! over the exchange, and binds the link to that answer; it asks again every
//! [`REPROOF`]. Policy is checked for every frame. Deliveries keep the lease,
//! the numbers and the receipts of the [`outbox`](super::outbox), so the
//! exchange can take over at any time. A server without this path is an older
//! one: its features are unknown, and nothing new is sent to it.

use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::Extension;
use axum::extract::State;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::postgres::{PgListener, PgPoolOptions};
use tokio::sync::{Notify, Semaphore, mpsc};
use tokio::task::JoinSet;
use tokio::time::{self, Instant, MissedTickBehavior};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};
use tokio_tungstenite::tungstenite::{self, Bytes};
use url::Url;

use super::outbox::{self, Lease, Outcome};
use super::transfers::{self, Fetch, Transfers};
use super::{Delivery, EXCHANGE, Receipt, arrival, auth, authenticate, authorize, dial, signals};
use crate::Fault;
use crate::chat::Pass;
use crate::db::PgPool;
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::people::live::{Origin, Signal};

pub(crate) const PATH: &str = "/api/federation/link";
/// What this version supports, by the names all versions share.
pub(crate) const FEATURES: [&str; 8] = [
    "room_log",
    signals::FEATURE,
    "asks",
    crate::people::files::FEATURE,
    crate::people::edits::FEATURE,
    crate::people::edits::REACTIONS,
    crate::people::REJOIN,
    crate::people::LARGE,
];
const MAX_FEATURES: usize = 32;

/// The first message, and any reply but a part of a file.
const MAX_REPLY: usize = 4 * 1024;
/// Time to say who is calling.
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
/// The whole opening as the caller sees it, with the call back.
const OPEN_TIMEOUT: Duration = Duration::from_secs(15);
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
const RECEIPT_TIMEOUT: Duration = Duration::from_secs(12);
const REPROOF: Duration = Duration::from_secs(10 * 60);
const PING: Duration = Duration::from_secs(15);
const MISSED_PINGS: u32 = 2;
/// The caller pings, so a silent link is dead a little later on this side.
const SILENCE: Duration = Duration::from_secs(50);
const SCAN: Duration = Duration::from_secs(2);
/// A link that lasted this long was not refused.
const STEADY: Duration = Duration::from_secs(30);
const MAX_PAUSE: u64 = 60;
/// First wait after the other server asked to come back, in seconds. Mostly
/// the proof of an author on a third server is still on its way.
const BACK_OFF: f64 = 0.25;
/// Signals waiting for one link. Late ones are worth nothing.
const SIGNALS: usize = 128;

/// Links from other servers, each of which holds one of the listener's
/// connections. Apps need the rest.
static ACCEPTED: Semaphore = Semaphore::const_new(128);
/// Callers that have not proved who they are.
const MAX_STRANGERS: usize = 32;
const MAX_STRANGERS_PER_SOURCE: usize = 4;

/// Fields may be added: only what the features allow is ever sent.
#[derive(Deserialize, Serialize)]
struct Hello {
    from: String,
    to: String,
    nonce: String,
}

/// From the caller. Deliveries are byte for byte those of the exchange.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Frame {
    Deliver(Delivery),
    Signal(Value),
    Fetch(Fetch),
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Sent<'a> {
    Signal(&'a Signal),
    Fetch(&'a Fetch),
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Reply {
    Welcome {
        features: Vec<String>,
    },
    Receipt(Receipt),
    /// Not decided. The same delivery may come again.
    Deferred,
    /// The part asked for, in base64.
    Part(String),
    /// It is not here, or not for the caller. Which one is not told.
    NoPart,
}

fn encode<T: Serialize>(value: &T) -> Result<Bytes, Fault> {
    serde_json::to_vec(value)
        .map(Bytes::from)
        .map_err(|_| Fault::Invalid)
}

/// The links of this process, both ways.
#[derive(Clone, Default)]
pub(crate) struct Links(Arc<Inner>);

#[derive(Default)]
struct Inner {
    /// What proves the links we opened, by the commitment asked for.
    proofs: Mutex<HashMap<String, Proof>>,
    destinations: Mutex<HashMap<String, Arc<Destination>>>,
    /// The latest link of each peer; an earlier one is told to end.
    callers: Mutex<HashMap<String, Arc<Notify>>>,
    strangers: Mutex<HashMap<[u8; 16], usize>>,
    /// How far each person here has read, for links that open later.
    reads: Mutex<HashMap<(String, String), i64>>,
    exchange: Notify,
    rescan: Notify,
    limits: super::Limits,
}

struct Proof {
    from: String,
    to: String,
    key: [u8; 32],
}

struct Destination {
    wake: Notify,
    open: AtomicBool,
    /// No chat is shared any more: end after the current receipt.
    ending: AtomicBool,
    signals: mpsc::Sender<Signal>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Links {
    pub(super) fn limits(&self) -> &super::Limits {
        &self.0.limits
    }

    /// The secret behind `commitment`, if one of our links from `own` to
    /// `peer` rests on it.
    pub(super) fn key(&self, peer: &str, own: &str, commitment: &str) -> Option<[u8; 32]> {
        lock(&self.0.proofs)
            .get(commitment)
            .filter(|proof| proof.from == own && proof.to == peer)
            .map(|proof| proof.key)
    }

    pub(super) fn open(&self, peer: &str) -> bool {
        lock(&self.0.destinations)
            .get(peer)
            .is_some_and(|to| to.open.load(Ordering::Acquire))
    }

    /// Resolves when a delivery waits that no link takes.
    pub(super) async fn exchange(&self) {
        self.0.exchange.notified().await;
    }

    /// A commit queued something for `peer`, or closed a room if empty.
    fn wake(&self, peer: &str) {
        let to = lock(&self.0.destinations).get(peer).map(Arc::clone);
        match to.filter(|to| to.open.load(Ordering::Acquire)) {
            Some(to) => to.wake.notify_one(),
            None => self.0.exchange.notify_one(),
        }
        self.0.rescan.notify_one();
    }

    /// Anything may have been queued, for any destination.
    fn wake_all(&self) {
        for to in lock(&self.0.destinations).values() {
            to.wake.notify_one();
        }
        self.0.exchange.notify_one();
        self.0.rescan.notify_one();
    }

    fn prove(&self, from: &str, to: &str, key: [u8; 32]) -> Proven {
        let commitment = hex::encode(auth::digest(&key));
        let proof = Proof {
            from: from.to_owned(),
            to: to.to_owned(),
            key,
        };
        lock(&self.0.proofs).insert(commitment.clone(), proof);
        Proven {
            links: self.clone(),
            commitment,
        }
    }

    /// Room for one more unknown caller, few of them from one source.
    fn stranger(&self, source: [u8; 16]) -> Option<Stranger> {
        let mut strangers = lock(&self.0.strangers);
        if strangers.values().sum::<usize>() >= MAX_STRANGERS {
            return None;
        }
        let here = strangers.entry(source).or_default();
        if *here >= MAX_STRANGERS_PER_SOURCE {
            return None;
        }
        *here += 1;
        Some(Stranger {
            links: self.clone(),
            source,
        })
    }

    fn seat(&self, peer: &str) -> Seat {
        let replaced = Arc::new(Notify::new());
        if let Some(earlier) = lock(&self.0.callers).insert(peer.to_owned(), Arc::clone(&replaced))
        {
            earlier.notify_one();
        }
        Seat {
            links: self.clone(),
            peer: peer.to_owned(),
            replaced,
        }
    }
}

struct Proven {
    links: Links,
    commitment: String,
}

impl Drop for Proven {
    fn drop(&mut self) {
        lock(&self.links.0.proofs).remove(&self.commitment);
    }
}

struct Stranger {
    links: Links,
    source: [u8; 16],
}

impl Drop for Stranger {
    fn drop(&mut self) {
        if let Entry::Occupied(mut here) = lock(&self.links.0.strangers).entry(self.source) {
            *here.get_mut() -= 1;
            if *here.get() == 0 {
                here.remove();
            }
        }
    }
}

struct Seat {
    links: Links,
    peer: String,
    replaced: Arc<Notify>,
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut callers = lock(&self.links.0.callers);
        if callers
            .get(&self.peer)
            .is_some_and(|latest| Arc::ptr_eq(latest, &self.replaced))
        {
            callers.remove(&self.peer);
        }
    }
}

/// Hears every commit that queues a delivery, over a connection of its own.
/// An open link looks only when woken, so each new connection wakes them all
/// for what was missed without one.
pub(super) async fn listen(state: &AppState) -> Infallible {
    let options = state.accounts.control().connect_options();
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_lazy_with((*options).clone());
    loop {
        let Err(error) = hear(&pool, &state.links).await;
        tracing::debug!(
            db.kind = crate::db::DbFailure::from_sqlx(&error).kind(),
            "not listening for federation deliveries"
        );
        time::sleep(SCAN).await;
    }
}

async fn hear(pool: &sqlx::PgPool, links: &Links) -> Result<Infallible, sqlx::Error> {
    let mut listener = PgListener::connect_with(pool).await?;
    listener.listen(outbox::CHANNEL).await?;
    loop {
        links.wake_all();
        // None once it has lost its connection and has a new one.
        while let Some(note) = listener.try_recv().await? {
            links.wake(note.payload());
        }
    }
}

/// Keeps one link to each destination and hands it this engine's signals.
pub(super) async fn supervise(state: &AppState) -> Infallible {
    let mut live = state.live.subscribe();
    let mut scan = time::interval(SCAN);
    scan.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut tasks = JoinSet::new();
    loop {
        tokio::select! {
            _ = scan.tick() => rescan(state, &mut tasks).await,
            () = state.links.0.rescan.notified() => rescan(state, &mut tasks).await,
            Some(ended) = tasks.join_next(), if !tasks.is_empty() => {
                if ended.is_err() {
                    tracing::error!("federation link interrupted");
                }
            }
            // A receiver that fell behind goes on with the newer ones.
            heard = live.recv() => if let Ok((Origin::Here, signal)) = heard
                && let Err(fault) = forward(state, signal).await
            {
                tracing::debug!(federation.fault = fault.code(), "live signal dropped");
            },
        }
    }
}

async fn rescan(state: &AppState, tasks: &mut JoinSet<()>) {
    let wanted = match wanted(state.accounts.control()).await {
        Ok(wanted) => wanted,
        Err(fault) => {
            tracing::warn!(
                federation.fault = fault.code(),
                "federation links not checked"
            );
            return;
        }
    };
    let mut destinations = lock(&state.links.0.destinations);
    destinations.retain(|peer, to| {
        // Its task holds the other handle; without one nobody would send.
        let keep = wanted.contains(peer) && Arc::strong_count(to) > 1;
        if !keep {
            to.ending.store(true, Ordering::Release);
            to.wake.notify_one();
        }
        keep
    });
    for peer in wanted {
        if let Entry::Vacant(place) = destinations.entry(peer) {
            let (signals, queue) = mpsc::channel(SIGNALS);
            let to = Arc::new(Destination {
                wake: Notify::new(),
                open: AtomicBool::new(false),
                ending: AtomicBool::new(false),
                signals,
            });
            tasks.spawn(keep(
                state.clone(),
                place.key().clone(),
                Arc::clone(&to),
                queue,
            ));
            place.insert(to);
        }
    }
}

/// Every server with an open shared chat. A friend's server is also asked
/// once a day what it supports, since that decides whom a chat can admit.
async fn wanted(pool: &PgPool) -> Result<HashSet<String>, Fault> {
    let domains: Vec<String> = sqlx::query_scalar(
        "SELECT d.domain FROM ( \
             SELECT p.domain FROM croffle.local_rooms r \
             JOIN croffle.local_members m ON m.room = r.id AND NOT m.departed \
             JOIN croffle.remote_people p ON p.id = m.user_id WHERE r.status = 'active' \
             UNION SELECT origin FROM croffle.local_rooms WHERE status = 'active' AND origin IS NOT NULL \
             UNION SELECT p.domain FROM croffle.friends f \
             JOIN croffle.remote_people p ON p.id IN (f.left_id, f.right_id) \
             LEFT JOIN croffle.federation_sent s ON s.domain = p.domain \
             WHERE f.accepted AND f.remote_ticket IS NOT NULL \
               AND (s.asked_at IS NULL OR s.asked_at < now() - interval '1 day') \
         ) d(domain) CROSS JOIN croffle.federation_settings s WHERE s.enabled AND s.domain <> d.domain \
         AND NOT (d.domain = ANY(s.blocked)) AND (cardinality(s.allowed) = 0 OR d.domain = ANY(s.allowed))",
    )
    .fetch_all(pool)
    .await?;
    Ok(domains.into_iter().collect())
}

async fn forward(state: &AppState, signal: Signal) -> Result<(), Fault> {
    let peers = signals::audience(state.accounts.control(), &signal).await?;
    if peers.is_empty() {
        return Ok(());
    }
    let links = &state.links.0;
    if let Signal::Read { room, author, seq } = &signal {
        let mut reads = lock(&links.reads);
        let last = reads.entry((room.clone(), author.clone())).or_default();
        *last = (*last).max(*seq);
    }
    let destinations = lock(&links.destinations);
    for to in peers.iter().filter_map(|peer| destinations.get(peer)) {
        if to.open.load(Ordering::Acquire) {
            // A full queue means a slow link, which then misses this one.
            let _ = to.signals.try_send(signal.clone());
        }
    }
    Ok(())
}

/// Between one second and one minute, never the same for many links that
/// broke together.
fn pause(failures: u32) -> Duration {
    let most = MAX_PAUSE.min(2_u64 << failures.min(6)) * 1000;
    let mut random = [0; 4];
    // Without randomness the longest wait is as good as any.
    let part = match getrandom::fill(&mut random) {
        Ok(()) => u64::from(u32::from_le_bytes(random)),
        Err(_) => most - 1000,
    };
    Duration::from_millis(1000 + part % (most - 999))
}

/// Opens the link again and again until its destination is not wanted.
async fn keep(
    state: AppState,
    peer: String,
    to: Arc<Destination>,
    mut queue: mpsc::Receiver<Signal>,
) {
    let mut failures = 0;
    while !to.ending.load(Ordering::Acquire) {
        let began = Instant::now();
        let mut waiting = None;
        let mut transfers = Transfers::new();
        let Err(fault) =
            session(&state, &peer, &to, &mut queue, &mut waiting, &mut transfers).await;
        to.open.store(false, Ordering::Release);
        tracing::debug!(federation.fault = fault.code(), "federation link down");
        let pool = state.accounts.control();
        if let Some(Waiting { lease, .. }) = waiting {
            // A lease that is not given back ends by itself.
            let _ = outbox::settle(pool, &peer, &lease, Outcome::Deferred(BACK_OFF)).await;
        }
        transfers.stop(pool).await;
        state.links.0.exchange.notify_one();
        while queue.try_recv().is_ok() {}
        if began.elapsed() >= STEADY {
            failures = 0;
        }
        let until = Instant::now() + pause(failures);
        failures += 1;
        let ended = async {
            while !to.ending.load(Ordering::Acquire) {
                to.wake.notified().await;
            }
        };
        let _ = time::timeout_at(until, ended).await;
    }
}

/// The delivery whose receipt is due. A reload waits for it.
struct Waiting {
    lease: Lease,
    until: Instant,
    _pass: Pass,
}

type Socket = WebSocketStream<reqwest::Upgraded>;

async fn session(
    state: &AppState,
    peer: &str,
    to: &Destination,
    queue: &mut mpsc::Receiver<Signal>,
    waiting: &mut Option<Waiting>,
    transfers: &mut Transfers,
) -> Result<Infallible, Fault> {
    let pool = state.accounts.control();
    let mut tx = pool.begin().await?;
    let own = super::settings::check(&mut tx, peer).await?;
    tx.commit().await?;
    let hello = encode(&Hello {
        from: own.clone(),
        to: peer.to_owned(),
        nonce: hex::encode(auth::secret()?),
    })?;
    let _proven = state.links.prove(&own, peer, auth::digest(&hello));
    let (mut socket, features) = time::timeout(OPEN_TIMEOUT, open(pool, peer, &own, hello))
        .await
        .map_err(|_| Fault::Unavailable)??;
    outbox::record(pool, peer, Some(&features)).await?;
    if features.iter().any(|f| f == signals::FEATURE) {
        catch_up(state, peer, &mut socket).await?;
    }
    to.open.store(true, Ordering::Release);
    // Stop pre-existing exchange claims before releasing held rows or
    // fencing their leases. Later exchange claims see the open link.
    let mut released = outbox::release(pool, peer).await?;
    outbox::hurry(pool, peer).await?;

    let fetches = features.iter().any(|f| f == crate::people::files::FEATURE);
    let mut due = Some(Instant::now());
    let mut missed = 0;
    let mut ping = time::interval_at(Instant::now() + PING, PING);
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        if waiting.is_none() {
            if to.ending.load(Ordering::Acquire) {
                let _ = time::timeout(SEND_TIMEOUT, socket.close(None)).await;
                return Err(Fault::Conflict);
            }
            if due.is_some_and(|due| due <= Instant::now()) {
                due = None;
                if !released {
                    released = outbox::release(pool, peer).await?;
                }
                let pass = state.drain().automatic();
                let next = match &pass {
                    Ok(_) => outbox::claim(pool, peer, outbox::Route::Link(&features)).await?,
                    Err(_) => None,
                };
                if let (Some(next), Ok(pass)) = (next, pass) {
                    *waiting = Some(Waiting {
                        lease: next.lease,
                        until: Instant::now() + RECEIPT_TIMEOUT,
                        _pass: pass,
                    });
                    // Another domain of ours is another link.
                    if next.own != own {
                        return Err(Fault::Forbidden);
                    }
                    write(&mut socket, tungstenite::Message::Binary(next.bytes.into())).await?;
                } else if let Some(seconds) = outbox::next_due(pool, peer).await? {
                    // At once would be a lease of someone else, or a reload.
                    due = Some(Instant::now() + Duration::from_secs_f64(seconds.max(0.25)));
                }
            }
        }
        if fetches && let Some(fetch) = transfers.next(pool, peer).await? {
            ask(&mut socket, pool, peer, &own, &fetch).await?;
        }
        let until = waiting.as_ref().map(|waiting| waiting.until);
        let next = until.or(due);
        let transfer = transfers.due().filter(|_| fetches);
        tokio::select! {
            message = socket.next() => {
                missed = 0;
                match message {
                    Some(Ok(tungstenite::Message::Binary(bytes))) => {
                        let reply = serde_json::from_slice(&bytes).map_err(|_| Fault::Invalid);
                        let part = match &reply {
                            Ok(Reply::Part(part)) => Some(Some(part.as_str())),
                            Ok(Reply::NoPart) => Some(None),
                            _ => None,
                        };
                        if let Some(part) = part {
                            if let Some(fetch) = transfers.take(state, part).await? {
                                ask(&mut socket, pool, peer, &own, &fetch).await?;
                            }
                            continue;
                        }
                        let Waiting { lease, .. } = waiting.take().ok_or(Fault::Invalid)?;
                        let outcome = reply.and_then(|reply| match reply {
                            Reply::Receipt(receipt) => receipt.outcome(&lease.key),
                            Reply::Deferred => Ok(Outcome::Deferred(BACK_OFF)),
                            _ => Err(Fault::Invalid),
                        });
                        let broken = outcome.as_ref().err().copied();
                        let outcome = outcome.unwrap_or(Outcome::Deferred(BACK_OFF));
                        outbox::settle(pool, peer, &lease, outcome).await?;
                        if let Some(fault) = broken {
                            return Err(fault);
                        }
                        due = Some(Instant::now());
                    }
                    Some(Ok(tungstenite::Message::Ping(_) | tungstenite::Message::Pong(_))) => {}
                    _ => return Err(Fault::Unavailable),
                }
            }
            () = to.wake.notified() => {
                due = Some(Instant::now());
                transfers.wake();
            }
            () = time::sleep_until(transfer.unwrap_or_else(Instant::now)), if transfer.is_some() => {
                if transfers.overdue() {
                    return Err(Fault::Unavailable);
                }
            }
            Some(signal) = queue.recv() => {
                authorize(pool, peer, &own).await?;
                let bytes = encode(&Sent::Signal(&signal))?;
                write(&mut socket, tungstenite::Message::Binary(bytes)).await?;
            }
            () = time::sleep_until(next.unwrap_or_else(Instant::now)), if next.is_some() => {
                if until.is_some() {
                    return Err(Fault::Unavailable);
                }
            }
            _ = ping.tick() => {
                if missed >= MISSED_PINGS {
                    return Err(Fault::Unavailable);
                }
                missed += 1;
                authorize(pool, peer, &own).await?;
                write(&mut socket, tungstenite::Message::Ping(Bytes::new())).await?;
            }
        }
    }
}

async fn ask(
    socket: &mut Socket,
    pool: &PgPool,
    peer: &str,
    own: &str,
    fetch: &Fetch,
) -> Result<(), Fault> {
    authorize(pool, peer, own).await?;
    let bytes = encode(&Sent::Fetch(fetch))?;
    write(socket, tungstenite::Message::Binary(bytes)).await
}

/// The marks the other server may have missed while no link was open.
async fn catch_up(state: &AppState, peer: &str, socket: &mut Socket) -> Result<(), Fault> {
    let reads: Vec<Signal> = lock(&state.links.0.reads)
        .iter()
        .map(|((room, author), &seq)| Signal::Read {
            room: room.clone(),
            author: author.clone(),
            seq,
        })
        .collect();
    for read in reads {
        let peers = signals::audience(state.accounts.control(), &read).await?;
        if peers.iter().any(|other| other == peer) {
            let bytes = encode(&Sent::Signal(&read))?;
            write(socket, tungstenite::Message::Binary(bytes)).await?;
        } else if peers.is_empty()
            && let Signal::Read { room, author, .. } = read
        {
            lock(&state.links.0.reads).remove(&(room, author));
        }
    }
    Ok(())
}

async fn write(socket: &mut Socket, message: tungstenite::Message) -> Result<(), Fault> {
    match time::timeout(SEND_TIMEOUT, socket.send(message)).await {
        Ok(Ok(())) => Ok(()),
        _ => Err(Fault::Unavailable),
    }
}

async fn open(
    pool: &PgPool,
    peer: &str,
    own: &str,
    hello: Bytes,
) -> Result<(Socket, Vec<String>), Fault> {
    let (client, url) = dial(pool, peer, own, PATH).await?;
    let nonce = generate_key();
    let response = client
        .get(url)
        .header(header::CONNECTION, "Upgrade")
        .header(header::UPGRADE, "websocket")
        .header(header::SEC_WEBSOCKET_VERSION, "13")
        .header(header::SEC_WEBSOCKET_KEY, &nonce)
        .send()
        .await
        .map_err(|_| Fault::Unavailable)?;
    match response.status() {
        StatusCode::SWITCHING_PROTOCOLS => {}
        // An earlier version, or one again. What it said before is void.
        StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => {
            outbox::record(pool, peer, None).await?;
            return Err(Fault::Invalid);
        }
        _ => return Err(Fault::Unavailable),
    }
    let accepted = derive_accept_key(nonce.as_bytes());
    if response
        .headers()
        .get(header::SEC_WEBSOCKET_ACCEPT)
        .is_none_or(|value| value.as_bytes() != accepted.as_bytes())
    {
        return Err(Fault::Unavailable);
    }
    let stream = response.upgrade().await.map_err(|_| Fault::Unavailable)?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(transfers::MAX_REPLY))
        .max_frame_size(Some(transfers::MAX_REPLY));
    let mut socket = WebSocketStream::from_raw_socket(stream, Role::Client, Some(config)).await;
    write(&mut socket, tungstenite::Message::Binary(hello)).await?;
    loop {
        match socket.next().await {
            Some(Ok(tungstenite::Message::Binary(bytes))) => {
                let Ok(Reply::Welcome { features }) = serde_json::from_slice(&bytes) else {
                    return Err(Fault::Invalid);
                };
                if features.len() > MAX_FEATURES
                    || !features.iter().all(|name| {
                        (1..=32).contains(&name.len())
                            && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                    })
                {
                    return Err(Fault::Invalid);
                }
                return Ok((socket, features));
            }
            Some(Ok(tungstenite::Message::Ping(_) | tungstenite::Message::Pong(_))) => {}
            _ => return Err(Fault::Unavailable),
        }
    }
}

/// Upgrades `GET /api/federation/link`. Anyone can call it, so before the
/// proof everything is small, short and counted.
pub(crate) async fn upgrade(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let origin = match arrival(&headers, &client) {
        Ok(origin) => origin,
        Err(fault) => return http::fault(fault),
    };
    let Ok(upgrade) = upgrade else {
        return http::fault(Fault::Invalid);
    };
    let Ok(place) = ACCEPTED.try_acquire() else {
        return http::fault(Fault::Limited);
    };
    let Some(stranger) = state.links.stranger(auth::source(client.ip())) else {
        return http::fault(Fault::Limited);
    };
    if let Err(fault) = super::admit(state.accounts.control(), client).await {
        return http::fault(fault);
    }
    upgrade
        .max_message_size(super::MAX_BYTES)
        .max_frame_size(super::MAX_BYTES)
        .write_buffer_size(0)
        .max_write_buffer_size(2 * transfers::MAX_REPLY)
        .on_upgrade(move |mut socket| async move {
            let _place = place;
            let Err(fault) = serve(&mut socket, &state, &origin, stranger).await;
            tracing::debug!(federation.fault = fault.code(), "peer link closed");
            let code = match fault {
                Fault::Invalid => close_code::INVALID,
                Fault::Unauthorized | Fault::Forbidden | Fault::Conflict => close_code::POLICY,
                Fault::Limited | Fault::Runaway | Fault::Unavailable => close_code::AGAIN,
            };
            let close = Message::Close(Some(CloseFrame {
                code,
                reason: Default::default(),
            }));
            let _ = time::timeout(SEND_TIMEOUT, socket.send(close)).await;
        })
}

/// The next message of the caller. Text is no part of this protocol.
async fn read(socket: &mut WebSocket) -> Result<Bytes, Fault> {
    loop {
        // Pings count as signs of life, and axum answers them.
        match time::timeout(SILENCE, socket.recv()).await {
            Ok(Some(Ok(Message::Binary(bytes)))) => return Ok(bytes),
            Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => {}
            Ok(Some(Ok(Message::Text(_)))) => return Err(Fault::Invalid),
            _ => return Err(Fault::Unavailable),
        }
    }
}

async fn reply(socket: &mut WebSocket, reply: &Reply) -> Result<(), Fault> {
    let message = Message::Binary(encode(reply)?);
    match time::timeout(SEND_TIMEOUT, socket.send(message)).await {
        Ok(Ok(())) => Ok(()),
        _ => Err(Fault::Unavailable),
    }
}

async fn serve(
    socket: &mut WebSocket,
    state: &AppState,
    origin: &Url,
    stranger: Stranger,
) -> Result<Infallible, Fault> {
    let hello = time::timeout(HELLO_TIMEOUT, read(socket))
        .await
        .map_err(|_| Fault::Unauthorized)??;
    if hello.len() > MAX_REPLY {
        return Err(Fault::Invalid);
    }
    let Hello {
        from: peer,
        to: own,
        nonce,
    } = serde_json::from_slice(&hello).map_err(|_| Fault::Invalid)?;
    if auth::decode(&nonce).is_none() {
        return Err(Fault::Invalid);
    }
    if super::endpoint(&own, EXCHANGE)?.origin() != origin.origin() {
        return Err(Fault::Forbidden);
    }
    let pool = state.accounts.control();
    let key = auth::digest(&hello);
    authorize(pool, &peer, &own).await?;
    let source = stranger.source;
    authenticate(pool, &state.links, &peer, &own, &key, source).await?;
    drop(stranger);
    let seat = state.links.seat(&peer);
    let features = FEATURES.map(str::to_owned).to_vec();
    reply(socket, &Reply::Welcome { features }).await?;

    let mut shown = signals::Shown::default();
    frames(
        socket,
        state,
        &seat,
        (&peer, &own),
        (&key, source),
        &mut shown,
    )
    .await
}

async fn frames(
    socket: &mut WebSocket,
    state: &AppState,
    seat: &Seat,
    (peer, own): (&str, &str),
    (key, source): (&[u8; 32], [u8; 16]),
    shown: &mut signals::Shown,
) -> Result<Infallible, Fault> {
    let pool = state.accounts.control();
    let mut reproof = time::interval_at(Instant::now() + REPROOF, REPROOF);
    let mut proved = Instant::now();
    reproof.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        let bytes = tokio::select! {
            bytes = read(socket) => bytes?,
            _ = reproof.tick() => {
                match authenticate(pool, &state.links, peer, own, key, source).await {
                    Ok(()) => proved = Instant::now(),
                    // Busy for a moment; never long enough to go unproved.
                    Err(Fault::Limited) if proved.elapsed() < 2 * REPROOF => {
                        reproof.reset_at(Instant::now() + SCAN);
                    }
                    Err(fault) => return Err(fault),
                }
                continue;
            }
            () = seat.replaced.notified() => return Err(Fault::Conflict),
        };
        match serde_json::from_slice(&bytes).map_err(|_| Fault::Invalid)? {
            Frame::Deliver(event) => {
                event.check()?;
                if event.from != peer || event.to != own {
                    return Err(Fault::Forbidden);
                }
                // Checks the policy in the transaction that applies it.
                let answer = match super::receive(pool, event).await {
                    Ok(accepted) => Reply::Receipt(Receipt::new(&auth::digest(&bytes), accepted)),
                    Err(Fault::Limited | Fault::Unavailable) => Reply::Deferred,
                    Err(fault) => return Err(fault),
                };
                reply(socket, &answer).await?;
            }
            Frame::Signal(signal) => {
                authorize(pool, peer, own).await?;
                shown.take(pool, &state.live, peer, signal).await?;
            }
            Frame::Fetch(fetch) => {
                authorize(pool, peer, own).await?;
                let part = fetch.answer(pool, peer).await?;
                reply(socket, &part.map_or(Reply::NoPart, Reply::Part)).await?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn link_handoff_keeps_held_deliveries_and_fences_stale_exchange_attempts() {
        use croffle_engine_core::testing::Database;

        let db = Database::create().await;
        let peer = "two.example.com";
        sqlx::query(
            "UPDATE croffle.federation_settings SET enabled = true, pinned = true, domain = 'one.example.com'",
        )
        .execute(&db.pool)
        .await
        .expect("enable federation");
        let body = serde_json::json!({"op":"missing","ticket":"held-delivery"});
        let features = ["edits".to_owned()];
        let mut tx = db.pool.begin().await.expect("queue transaction");
        outbox::enqueue_needing(&mut tx, peer, "social", body.clone(), &["edits"])
            .await
            .expect("queue a feature-gated delivery");
        tx.commit().await.expect("commit queue");
        let links = Links::default();

        // A lost link left an uncertain delivery. The fallback exchange
        // holds its body and asks for the fate of its original number.
        let initial = outbox::claim(&db.pool, peer, outbox::Route::Link(&features))
            .await
            .expect("claim on old link")
            .expect("old delivery");
        let initial: Value = serde_json::from_slice(&initial.bytes).expect("initial envelope");
        let seq = initial["deliver"]["seq"].as_i64().expect("initial number");
        outbox::hurry(&db.pool, peer)
            .await
            .expect("expire old lease");
        let exchange = outbox::claim(&db.pool, peer, outbox::Route::Exchange(&links))
            .await
            .expect("claim over exchange")
            .expect("probe of held number");

        let (signals, _queue) = mpsc::channel(SIGNALS);
        lock(&links.0.destinations).insert(
            peer.to_owned(),
            Arc::new(Destination {
                wake: Notify::new(),
                open: AtomicBool::new(true),
                ending: AtomicBool::new(false),
                signals,
            }),
        );
        assert!(
            !outbox::release(&db.pool, peer)
                .await
                .expect("handoff barrier")
        );
        outbox::hurry(&db.pool, peer)
            .await
            .expect("fence old attempt");
        outbox::settle(&db.pool, peer, &exchange.lease, Outcome::Deferred(2.0))
            .await
            .expect("late exchange failure");

        // The late failure cannot impose back-off, and fencing must not
        // forget that the held number still needs a conclusive receipt.
        let probe = outbox::claim(&db.pool, peer, outbox::Route::Link(&features))
            .await
            .expect("claim on new link")
            .expect("probe without back-off");
        let value: Value = serde_json::from_slice(&probe.bytes).expect("probe envelope");
        assert_eq!(value["deliver"].get("body"), Some(&Value::Null));
        assert_eq!(value["deliver"]["seq"].as_i64(), Some(seq));
        outbox::settle(&db.pool, peer, &probe.lease, Outcome::Rejected)
            .await
            .expect("number was unused");
        assert!(
            outbox::release(&db.pool, peer)
                .await
                .expect("release held body")
        );

        // A flush selected before the link opened must not hold the body
        // again after the link's once-only release.
        assert!(
            outbox::claim(&db.pool, peer, outbox::Route::Exchange(&links))
                .await
                .expect("stale exchange claim")
                .is_none()
        );
        let delivery = outbox::claim(&db.pool, peer, outbox::Route::Link(&features))
            .await
            .expect("claim supported body")
            .expect("held delivery survives handoff");
        let value: Value = serde_json::from_slice(&delivery.bytes).expect("delivery envelope");
        assert_eq!(value["deliver"]["body"], body);
        db.drop().await;
    }

    #[test]
    fn reconnecting_waits_one_second_to_one_minute() {
        for failures in [0, 1, 5, 6, 40, u32::MAX] {
            for _ in 0..50 {
                let wait = pause(failures);
                assert!((1..=60).contains(&wait.as_secs()), "{failures}: {wait:?}");
            }
        }
        assert!((0..50).any(|_| pause(9) > Duration::from_secs(5)));
        assert!((0..50).all(|_| pause(0) <= Duration::from_secs(2)));
    }

    #[test]
    fn one_source_cannot_use_up_the_unproven_callers() {
        let links = Links::default();
        let held: Vec<_> = (0..MAX_STRANGERS_PER_SOURCE)
            .map(|_| links.stranger([1; 16]).expect("within the bound"))
            .collect();
        assert!(links.stranger([1; 16]).is_none());
        assert!(links.stranger([2; 16]).is_some());
        drop(held);
        assert!(links.stranger([1; 16]).is_some());
    }

    #[test]
    fn a_link_proves_only_its_own_pair_and_only_while_it_lives() {
        let links = Links::default();
        let key = [7; 32];
        let commitment = hex::encode(auth::digest(&key));
        let proven = links.prove("one.example.com", "two.example.com", key);
        let asked = |peer, own| links.key(peer, own, &commitment);
        assert_eq!(asked("two.example.com", "one.example.com"), Some(key));
        assert_eq!(asked("three.example.com", "one.example.com"), None);
        assert_eq!(asked("two.example.com", "three.example.com"), None);
        drop(proven);
        assert_eq!(asked("two.example.com", "one.example.com"), None);
    }
}
