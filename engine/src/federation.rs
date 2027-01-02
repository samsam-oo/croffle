//! Ordered delivery between independently configured installations.
//!
//! The receiver calls back the claimed sender, never an address in the
//! application data. The callback carries only a commitment and a fresh
//! challenge. Only the sender has the digest of the exact nonce-bearing
//! delivery needed to answer it. Responses from a generic echo endpoint,
//! proofs for other recipients and proofs from earlier attempts do not work.
//!
//! Servers that share an open chat also keep a [`link`] to each other. It
//! carries the same numbered deliveries as the exchange, as soon as they are
//! committed, what a room shows without storing it, and the [`transfers`] of
//! its files.

pub(crate) mod link;
mod outbox;
pub(crate) mod settings;
mod signals;
mod transfers;

use std::collections::{HashMap, hash_map::Entry};
use std::convert::Infallible;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use crate::db::PgPool;
use aws_lc_rs::hmac;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use futures_util::{StreamExt, future, stream};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::Acquire;
use tokio::sync::{Semaphore, SemaphorePermit};
use tokio::time::{self, MissedTickBehavior};
use url::Url;

use crate::accounts::social;
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::mcp::transport::{webhook_client, webhook_endpoint};
use crate::{Fault, api, auth, outbound, people};

pub(crate) use link::FEATURES;
use outbox::{Attempt, Outcome};
pub(crate) use outbox::{CHANNEL, enqueue, enqueue_needing, room_supports, supports};

pub(crate) const EXCHANGE: &str = "/api/federation/exchange";
const MAX_PAYLOAD: usize = 1024 * 1024;
pub(crate) const MAX_BYTES: usize = MAX_PAYLOAD + 1024;
const MAX_REPLY: usize = 1024;
const CALLBACK_TIMEOUT: Duration = Duration::from_secs(5);
const DELIVERY_TIMEOUT: Duration = Duration::from_secs(12);
/// First wait after a failed exchange, in seconds.
const BACK_OFF: f64 = 2.0;

/// What one engine takes from other servers at a time.
struct Limits {
    exchanges: Slots,
    /// Fewer, to leave room to serve proofs while every callback waits.
    callbacks: Slots,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            exchanges: Slots::new(32, 16),
            callbacks: Slots::new(8, 4),
        }
    }
}

struct Slots {
    total: Semaphore,
    per_source: usize,
    sources: Mutex<HashMap<[u8; 16], usize>>,
}

impl Slots {
    fn new(total: usize, per_source: usize) -> Self {
        Self {
            total: Semaphore::new(total),
            per_source,
            sources: Mutex::new(HashMap::new()),
        }
    }

    fn acquire(&self, source: [u8; 16]) -> Result<Slot<'_>, Fault> {
        let permit = self.total.try_acquire().map_err(|_| Fault::Limited)?;
        let mut sources = self.sources.lock().unwrap_or_else(PoisonError::into_inner);
        let count = sources.entry(source).or_default();
        if *count >= self.per_source {
            return Err(Fault::Limited);
        }
        *count += 1;
        Ok(Slot {
            slots: self,
            source,
            _permit: permit,
        })
    }
}

struct Slot<'a> {
    slots: &'a Slots,
    source: [u8; 16],
    _permit: SemaphorePermit<'a>,
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        let mut sources = self
            .slots
            .sources
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Entry::Occupied(mut count) = sources.entry(self.source) {
            *count.get_mut() -= 1;
            if *count.get() == 0 {
                count.remove();
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Exchange {
    Deliver(Delivery),
    Verify(Challenge),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Delivery {
    from: String,
    to: String,
    seq: i64,
    nonce: String,
    kind: String,
    body: Value,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Challenge {
    from: String,
    to: String,
    commitment: String,
    challenge: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    proof: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    accepted: bool,
    proof: String,
}

impl Delivery {
    fn check(&self) -> Result<(), Fault> {
        if self.seq <= 0
            || auth::decode(&self.nonce).is_none()
            || !matches!(self.kind.as_str(), "social" | "room")
        {
            return Err(Fault::Invalid);
        }
        Ok(())
    }
}

impl Receipt {
    fn new(key: &[u8], accepted: bool) -> Self {
        let proof = sign(key, decision(accepted));
        Self { accepted, proof }
    }

    fn outcome(&self, key: &[u8]) -> Result<Outcome, Fault> {
        verify(key, decision(self.accepted), &self.proof)?;
        Ok(if self.accepted {
            Outcome::Accepted
        } else {
            Outcome::Rejected
        })
    }
}

fn sign(key: &[u8], input: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, key);
    hex::encode(hmac::sign(&key, input))
}

fn verify(key: &[u8], input: &[u8], proof: &str) -> Result<(), Fault> {
    let key = hmac::Key::new(hmac::HMAC_SHA256, key);
    let mut tag = [0; 32];
    hex::decode_to_slice(proof, &mut tag).map_err(|_| Fault::Unauthorized)?;
    hmac::verify(&key, input, &tag).map_err(|_| Fault::Unauthorized)
}

// Neither receipt label is the size of a callback's SHA-256 challenge digest.
fn decision(accepted: bool) -> &'static [u8] {
    if accepted { b"accepted" } else { b"rejected" }
}

fn endpoint(domain: &str, path: &str) -> Result<Url, Fault> {
    settings::validate(domain)?;
    if domain.starts_with("127.0.0.1:") {
        Url::parse(&format!("http://{domain}{path}")).map_err(|_| Fault::Invalid)
    } else {
        webhook_endpoint(&format!("https://{domain}{path}"))
    }
}

/// A client pinned to the checked public addresses of `peer`, right after
/// checking the pair once more.
async fn dial(
    pool: &PgPool,
    peer: &str,
    own: &str,
    path: &str,
) -> Result<(reqwest::Client, Url), Fault> {
    let url = endpoint(peer, path)?;
    let client = if url.scheme() == "https" {
        webhook_client(&url).await?
    } else {
        outbound::client()?
    };
    authorize(pool, peer, own).await?;
    Ok((client, url))
}

/// Check both before DNS and immediately before transmission. No database
/// connection, lease transaction or row lock spans network I/O.
async fn authorize(pool: &PgPool, peer: &str, own: &str) -> Result<(), Fault> {
    let mut db = pool.begin().await?;
    if settings::check(&mut db, peer).await? != own {
        return Err(Fault::Forbidden);
    }
    db.commit().await?;
    Ok(())
}

async fn post<T: DeserializeOwned>(
    pool: &PgPool,
    peer: &str,
    own: &str,
    bytes: Vec<u8>,
    timeout: Duration,
) -> Result<T, Fault> {
    time::timeout(timeout, async {
        // Callers checked the pair when preparing this delivery or challenge.
        let (client, url) = dial(pool, peer, own, EXCHANGE).await?;
        let mut response = client
            .post(url)
            .header(header::CONTENT_TYPE, "application/json")
            .body(bytes)
            .send()
            .await
            .map_err(|_| Fault::Unavailable)?;
        if response.status() != StatusCode::OK
            || response
                .content_length()
                .is_some_and(|n| n > MAX_REPLY as u64)
        {
            return Err(Fault::Unavailable);
        }
        let mut reply = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Fault::Unavailable)? {
            if reply.len() + chunk.len() > MAX_REPLY {
                return Err(Fault::Unavailable);
            }
            reply.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&reply).map_err(|_| Fault::Unavailable)
    })
    .await
    .map_err(|_| Fault::Unavailable)?
}

/// Share the budget across listeners, separately from device pairing and
/// old room invitations. Take the global row first; only its first request
/// in the new minute needs to prune old sources.
async fn admit(pool: &PgPool, client: ClientAddr) -> Result<(), Fault> {
    let mut tx = pool.begin().await?;
    if settings::domain(&mut tx).await?.is_none() {
        return Err(Fault::Forbidden);
    }
    let source = auth::source(client.ip());
    for (key, limit) in [(&[][..], 2400), (source.as_slice(), 900)] {
        let attempts: i32 = sqlx::query_scalar(
            "INSERT INTO croffle.federation_attempts AS a (source, minute, attempts) \
             VALUES ($1, date_trunc('minute', now()), 1) \
             ON CONFLICT (workspace_id, source) DO UPDATE SET minute = excluded.minute, \
             attempts = CASE WHEN a.minute < excluded.minute THEN 1 ELSE a.attempts + 1 END \
             WHERE a.minute < excluded.minute OR a.attempts < $2 RETURNING attempts",
        )
        .bind(key)
        .bind(limit)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Fault::Limited)?;
        if key.is_empty() && attempts == 1 {
            sqlx::query("DELETE FROM croffle.federation_attempts WHERE minute < date_trunc('minute', now())")
                .execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

/// The origin a peer addressed, over TLS except between loopback hosts and
/// never with a device credential.
fn arrival(headers: &HeaderMap, client: &ClientAddr) -> Result<Url, Fault> {
    if headers.contains_key(header::AUTHORIZATION)
        || (!client.https() && !client.ip().is_loopback())
    {
        return Err(Fault::Forbidden);
    }
    http::own_origin(headers, client).ok_or(Fault::Forbidden)
}

pub(crate) async fn exchange(State(state): State<AppState>, request: Request) -> Response {
    let Some(client) = request.extensions().get::<ClientAddr>().copied() else {
        return http::fault(Fault::Forbidden);
    };
    let origin = match arrival(request.headers(), &client) {
        Ok(origin) => origin,
        Err(fault) => return http::fault(fault),
    };
    let source = auth::source(client.ip());
    let Ok(_permit) = state.links.limits().exchanges.acquire(source) else {
        return http::fault(Fault::Limited);
    };
    let pool = state.accounts.control();
    if let Err(fault) = admit(pool, client).await {
        return http::fault(fault);
    }
    let bytes = match api::read_json_bytes(request, MAX_BYTES).await {
        Ok(bytes) => bytes,
        Err(response) => return response,
    };
    match handle(pool, &state.links, &origin, source, &bytes).await {
        Ok(response) => response,
        Err(fault) => http::fault(fault),
    }
}

async fn handle(
    pool: &PgPool,
    links: &link::Links,
    origin: &Url,
    source: [u8; 16],
    bytes: &[u8],
) -> Result<Response, Fault> {
    let exchange: Exchange = serde_json::from_slice(bytes).map_err(|_| Fault::Invalid)?;
    let (peer, own) = match &exchange {
        Exchange::Deliver(event) => (&event.from, &event.to),
        Exchange::Verify(query) => (&query.from, &query.to),
    };
    if endpoint(own, EXCHANGE)?.origin() != origin.origin() {
        return Err(Fault::Forbidden);
    }
    authorize(pool, peer, own).await?;
    match exchange {
        Exchange::Verify(query) => {
            let challenge = auth::decode(&query.challenge).ok_or(Fault::Invalid)?;
            let key = match links.key(&query.from, &query.to, &query.commitment) {
                Some(key) => key.to_vec(),
                None => sqlx::query_scalar(
                    "SELECT proof FROM croffle.federation_outbox WHERE domain = $1 \
                     AND proof IS NOT NULL AND due > clock_timestamp()",
                )
                .bind(&query.from)
                .fetch_optional(pool)
                .await?
                .filter(|key: &Vec<u8>| hex::encode(auth::digest(key)) == query.commitment)
                .ok_or(Fault::Unauthorized)?,
            };
            let proof = sign(&key, &challenge);
            Ok(api::respond(StatusCode::OK, &Proof { proof }))
        }
        Exchange::Deliver(event) => {
            event.check()?;
            // Hash the original bytes, not a reserialization of a JSONB value.
            let key = auth::digest(bytes);
            authenticate(pool, links, &event.from, &event.to, &key, source).await?;
            let accepted = receive(pool, event).await?;
            Ok(api::respond(StatusCode::OK, &Receipt::new(&key, accepted)))
        }
    }
}

/// Whether the server at `peer` really sent the bytes with the digest `key`.
async fn authenticate(
    pool: &PgPool,
    links: &link::Links,
    peer: &str,
    own: &str,
    key: &[u8],
    source: [u8; 16],
) -> Result<(), Fault> {
    let _permit = links.limits().callbacks.acquire(source)?;
    let challenge = auth::secret()?;
    let query = Exchange::Verify(Challenge {
        from: own.to_owned(),
        to: peer.to_owned(),
        commitment: hex::encode(auth::digest(key)),
        challenge: hex::encode(challenge),
    });
    let bytes = serde_json::to_vec(&query).map_err(|_| Fault::Invalid)?;
    let reply: Proof = post(pool, peer, own, bytes, CALLBACK_TIMEOUT).await?;
    verify(key, &auth::digest(&challenge), &reply.proof)
}

/// The decision and the application changes commit together. A permanent
/// refusal rolls back even a partially handled request. A transient error
/// leaves the cursor untouched so that the same delivery can be retried.
async fn receive(pool: &PgPool, event: Delivery) -> Result<bool, Fault> {
    let mut tx = pool.begin().await?;
    if settings::check(&mut tx, &event.from).await? != event.to {
        return Err(Fault::Forbidden);
    }
    // The peer numbers its deliveries separately for each name we have had.
    sqlx::query("INSERT INTO croffle.federation_received (own, domain, seq, accepted) VALUES ($1, $2, 0, false) ON CONFLICT DO NOTHING")
        .bind(&event.to).bind(&event.from).execute(&mut *tx).await?;
    let (seq, accepted): (i64, bool) = sqlx::query_as(
        "SELECT seq, accepted FROM croffle.federation_received WHERE own = $1 AND domain = $2 FOR UPDATE",
    )
    .bind(&event.to)
    .bind(&event.from)
    .fetch_one(&mut *tx)
    .await?;
    if event.seq <= seq {
        return Ok(event.seq == seq && accepted);
    }
    let mut work = tx.begin().await?;
    let room = event.body["room"].as_str().map(str::to_owned);
    let result = match event.kind.as_str() {
        "social" => social::receive(&mut work, &event.from, event.body).await,
        "room" => people::receive(&mut work, &event.from, event.body)
            .await
            .map(|()| Vec::new()),
        _ => return Err(Fault::Invalid),
    };
    match &result {
        Ok(_) => work.commit().await?,
        Err(fault @ (Fault::Limited | Fault::Unavailable)) => return Err(*fault),
        Err(_) => work.rollback().await?,
    }
    sqlx::query(
        "UPDATE croffle.federation_received SET seq = $3, accepted = $4 WHERE own = $1 AND domain = $2",
    )
    .bind(event.to)
    .bind(event.from)
    .bind(event.seq)
    .bind(result.is_ok())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if let Ok(recipients) = &result
        && let Some(accounts) = crate::accounts::for_pool(pool)
    {
        if let Some(room) = room {
            people::log::deliver(&accounts, &room);
        }
        for participant in recipients {
            accounts.changed(participant, croffle_proto::v1::RpcMethod::SocialGet);
        }
    }
    Ok(result.is_ok())
}

/// A post of someone here lost its way: tells their open pages, and brings
/// everyone up to date in case the room ended with it.
async fn changed(pool: &PgPool, room: &str) -> Result<(), Fault> {
    let Some(accounts) = crate::accounts::for_pool(pool) else {
        return Ok(());
    };
    let members: Vec<String> = sqlx::query_scalar(
        "SELECT u.id FROM croffle.local_members m JOIN croffle.users u ON u.id = m.user_id \
         WHERE m.room = $1",
    )
    .bind(room)
    .fetch_all(pool)
    .await?;
    for member in members {
        accounts.changed(&member, croffle_proto::v1::RpcMethod::PeopleChange);
    }
    people::log::deliver(&accounts, room);
    Ok(())
}

async fn send(pool: &PgPool, peer: &str, attempt: Attempt) -> Result<(), Fault> {
    let Attempt { own, bytes, lease } = attempt;
    let outcome = post(pool, peer, &own, bytes, DELIVERY_TIMEOUT)
        .await
        .and_then(|receipt: Receipt| receipt.outcome(&lease.key));
    let failure = outcome.as_ref().err().copied();
    let outcome = outcome.unwrap_or(Outcome::Deferred(BACK_OFF));
    outbox::settle(pool, peer, &lease, outcome).await?;
    failure.map_or(Ok(()), Err)
}

/// Over the exchange, which has no way to say what the other server supports:
/// only what every version knows goes out.
async fn flush(pool: &PgPool, links: &link::Links, peer: &str) -> Result<(), Fault> {
    for _ in 0..32 {
        let Some(attempt) = outbox::claim(pool, peer, outbox::Route::Exchange(links)).await? else {
            break;
        };
        if let Err(fault) = send(pool, peer, attempt).await {
            tracing::debug!(
                federation.fault = fault.code(),
                "federation delivery deferred"
            );
            break;
        }
    }
    Ok(())
}

pub(crate) async fn tick(state: &AppState) -> Result<(), Fault> {
    let Ok(_pass) = state.drain().automatic() else {
        return Ok(());
    };
    let pool = state.accounts.control();
    let mut tx = pool.begin().await?;
    if settings::domain(&mut tx).await?.is_none() {
        return Ok(());
    }
    social::profiles(&mut tx).await?;
    people::closures(&mut tx).await?;
    tx.commit().await?;
    let peers: Vec<String> = sqlx::query_scalar(
        "SELECT domain FROM (SELECT DISTINCT ON (domain) domain, due FROM croffle.federation_outbox \
         WHERE NOT held OR proof IS NOT NULL OR attempts > 0 ORDER BY domain, seq) heads \
         WHERE due <= now() ORDER BY due",
    ).fetch_all(pool).await?;
    let mut work = stream::iter(peers.into_iter().filter(|peer| !state.links.open(peer)))
        .map(|peer| async move { flush(pool, &state.links, &peer).await })
        .buffer_unordered(4);
    let mut result = Ok(());
    while let Some(update) = work.next().await {
        result = result.and(update);
    }
    result
}

/// One installation-wide worker, independent of account and bot polling.
/// Dropping this future on listener shutdown cancels all pending requests and
/// closes the links.
pub async fn worker(state: &AppState) -> Infallible {
    future::join3(poll(state), link::supervise(state), link::listen(state))
        .await
        .0
}

/// The exchange, for destinations without a link. A commit wakes it; it also
/// looks by itself, since a wake-up can be lost.
async fn poll(state: &AppState) -> Infallible {
    let mut poll = time::interval(Duration::from_secs(2));
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = poll.tick() => {}
            () = state.links.exchange() => {}
        }
        if let Err(fault) = tick(state).await {
            tracing::warn!(
                federation.fault = fault.code(),
                "federation delivery failed"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_slots_release_the_budget_and_remove_finished_sources() {
        let slots = Slots::new(3, 2);
        let one = slots.acquire([1; 16]).expect("first caller");
        let two = slots.acquire([1; 16]).expect("second caller");
        assert!(matches!(slots.acquire([1; 16]), Err(Fault::Limited)));
        let other = slots.acquire([2; 16]).expect("another source");
        assert!(matches!(slots.acquire([3; 16]), Err(Fault::Limited)));
        drop(one);
        let again = slots.acquire([1; 16]).expect("released source slot");
        drop((two, other, again));
        assert!(
            slots
                .sources
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty()
        );
        assert_eq!(slots.total.available_permits(), 3);
    }

    #[test]
    fn callbacks_bind_the_exact_attempt_and_cannot_authorize_other_messages() {
        let mut event = Delivery {
            from: "one.example.com".into(),
            to: "two.example.com".into(),
            seq: 1,
            nonce: "a".repeat(64),
            kind: "social".into(),
            body: serde_json::json!({"op":"request"}),
        };
        let key = |event: &Delivery| auth::digest(&serde_json::to_vec(event).expect("delivery"));
        let original = key(&event);
        let challenge = "b".repeat(32);
        let proof = sign(&original, challenge.as_bytes());
        let check = |key: &[u8], input| verify(key, input, &proof);
        assert_eq!(check(&original, challenge.as_bytes()), Ok(()));
        assert_eq!(check(&original, decision(true)), Err(Fault::Unauthorized));
        assert_eq!(check(&original, decision(false)), Err(Fault::Unauthorized));
        assert_eq!(check(&original, &[b'c'; 32]), Err(Fault::Unauthorized));
        event.to = "three.example.com".into();
        assert_eq!(
            check(&key(&event), challenge.as_bytes()),
            Err(Fault::Unauthorized)
        );
        event.to = "two.example.com".into();
        event.body["op"] = "accept".into();
        assert_eq!(
            check(&key(&event), challenge.as_bytes()),
            Err(Fault::Unauthorized)
        );
    }
}
