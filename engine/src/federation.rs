//! Ordered delivery between independently configured installations.
//!
//! The receiver calls back the claimed sender, never an address in the
//! application data. The callback carries only a commitment and a fresh
//! challenge. Only the sender has the digest of the exact nonce-bearing
//! delivery needed to answer it. Responses from a generic echo endpoint,
//! proofs for other recipients and proofs from earlier attempts do not work.

pub(crate) mod settings;

use std::convert::Infallible;
use std::time::Duration;

use crate::db::PgPool;
use aws_lc_rs::hmac;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::Response;
use futures_util::{StreamExt, stream};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::types::Json;
use sqlx::{Acquire, PgConnection};
use tokio::sync::Semaphore;
use tokio::time::{self, MissedTickBehavior};
use url::Url;

use crate::accounts::social;
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::mcp::transport::{webhook_client, webhook_endpoint};
use crate::{Fault, api, auth, outbound, people};

pub(crate) const EXCHANGE: &str = "/api/federation/exchange";
const MAX_PAYLOAD: usize = 1024 * 1024;
pub(crate) const MAX_BYTES: usize = MAX_PAYLOAD + 1024;
const MAX_REPLY: usize = 1024;
const CALLBACK_TIMEOUT: Duration = Duration::from_secs(5);
const DELIVERY_TIMEOUT: Duration = Duration::from_secs(12);
static IN_FLIGHT: Semaphore = Semaphore::const_new(32);
// Leave room to serve proofs even if every active callback is waiting.
static CALLBACKS: Semaphore = Semaphore::const_new(8);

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

fn endpoint(domain: &str) -> Result<Url, Fault> {
    settings::validate(domain)?;
    if domain.starts_with("127.0.0.1:") {
        Url::parse(&format!("http://{domain}{EXCHANGE}")).map_err(|_| Fault::Invalid)
    } else {
        webhook_endpoint(&format!("https://{domain}{EXCHANGE}"))
    }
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
        let url = endpoint(peer)?;
        let client = if url.scheme() == "https" {
            webhook_client(&url).await?
        } else {
            outbound::client()?
        };
        authorize(pool, peer, own).await?;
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

pub(crate) async fn exchange(State(state): State<AppState>, request: Request) -> Response {
    let Some(client) = request.extensions().get::<ClientAddr>().copied() else {
        return http::fault(Fault::Forbidden);
    };
    let Some(origin) = http::own_origin(request.headers(), &client) else {
        return http::fault(Fault::Forbidden);
    };
    if request.headers().contains_key(header::AUTHORIZATION)
        || (!client.https() && !client.ip().is_loopback())
    {
        return http::fault(Fault::Forbidden);
    }
    let Ok(_permit) = IN_FLIGHT.try_acquire() else {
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
    match handle(pool, &origin, &bytes).await {
        Ok(response) => response,
        Err(fault) => http::fault(fault),
    }
}

async fn handle(pool: &PgPool, origin: &Url, bytes: &[u8]) -> Result<Response, Fault> {
    let exchange: Exchange = serde_json::from_slice(bytes).map_err(|_| Fault::Invalid)?;
    let (peer, own) = match &exchange {
        Exchange::Deliver(event) => (&event.from, &event.to),
        Exchange::Verify(query) => (&query.from, &query.to),
    };
    if endpoint(own)?.origin() != origin.origin() {
        return Err(Fault::Forbidden);
    }
    authorize(pool, peer, own).await?;
    match exchange {
        Exchange::Verify(query) => {
            let challenge = auth::decode(&query.challenge).ok_or(Fault::Invalid)?;
            let key: Vec<u8> = sqlx::query_scalar(
                "SELECT proof FROM croffle.federation_outbox WHERE domain = $1 \
                 AND proof IS NOT NULL AND due > clock_timestamp()",
            )
            .bind(&query.from)
            .fetch_optional(pool)
            .await?
            .ok_or(Fault::Unauthorized)?;
            if hex::encode(auth::digest(&key)) != query.commitment {
                return Err(Fault::Unauthorized);
            }
            let proof = sign(&key, &challenge);
            Ok(api::respond(StatusCode::OK, &Proof { proof }))
        }
        Exchange::Deliver(event) => {
            if event.seq <= 0
                || auth::decode(&event.nonce).is_none()
                || !matches!(event.kind.as_str(), "social" | "room")
            {
                return Err(Fault::Invalid);
            }
            // Hash the original bytes, not a reserialization of a JSONB value.
            let key = auth::digest(bytes);
            authenticate(pool, &event, &key).await?;
            let accepted = receive(pool, event).await?;
            let proof = sign(&key, decision(accepted));
            Ok(api::respond(StatusCode::OK, &Receipt { accepted, proof }))
        }
    }
}

async fn authenticate(pool: &PgPool, event: &Delivery, key: &[u8]) -> Result<(), Fault> {
    let _permit = CALLBACKS.try_acquire().map_err(|_| Fault::Limited)?;
    let challenge = auth::secret()?;
    let query = Exchange::Verify(Challenge {
        from: event.to.clone(),
        to: event.from.clone(),
        commitment: hex::encode(auth::digest(key)),
        challenge: hex::encode(challenge),
    });
    let bytes = serde_json::to_vec(&query).map_err(|_| Fault::Invalid)?;
    let reply: Proof = post(pool, &event.from, &event.to, bytes, CALLBACK_TIMEOUT).await?;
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
        for participant in recipients {
            accounts.changed(participant, croffle_proto::v1::RpcMethod::SocialGet);
        }
    }
    Ok(result.is_ok())
}

/// Enqueue in the application transaction. A local revocation must work
/// even while delivery is disabled or the destination is denied.
pub(crate) async fn enqueue(
    db: &mut PgConnection,
    domain: &str,
    kind: &str,
    body: Value,
) -> Result<(), Fault> {
    settings::validate(domain)?;
    let body = serde_json::to_string(&body).map_err(|_| Fault::Invalid)?;
    if body.len() > MAX_PAYLOAD {
        return Err(Fault::Invalid);
    }
    sqlx::query(
        "WITH next AS (INSERT INTO croffle.federation_sent AS s (domain, last_sent) VALUES ($1, 1) \
         ON CONFLICT (workspace_id, domain) DO UPDATE SET last_sent = s.last_sent + 1 RETURNING last_sent) \
         INSERT INTO croffle.federation_outbox (domain, seq, kind, body) \
         SELECT $1, last_sent, $2, $3::text::jsonb FROM next",
    )
    .bind(domain)
    .bind(kind)
    .bind(body)
    .execute(db)
    .await?;
    Ok(())
}

struct Attempt {
    own: String,
    key: [u8; 32],
    bytes: Vec<u8>,
}

/// Never skip a busy or backed-off head to lease a later message. A new
/// attempt changes both the nonce and the digest, fencing an old worker.
async fn claim(pool: &PgPool, peer: &str) -> Result<Option<Attempt>, Fault> {
    let mut tx = pool.begin().await?;
    let own = match settings::check(&mut tx, peer).await {
        Ok(own) => own,
        Err(Fault::Forbidden) => return Ok(None),
        Err(fault) => return Err(fault),
    };
    // A long offline period can leave a backlog of withdrawn messages.
    // Bound the number of locks held while pruning it.
    for _ in 0..32 {
        let head: Option<(i64, String, Json<Value>)> = sqlx::query_as(
            "SELECT seq, kind, body FROM croffle.federation_outbox WHERE domain = $1 \
             AND seq = (SELECT min(seq) FROM croffle.federation_outbox WHERE domain = $1) \
             AND due <= clock_timestamp() FOR UPDATE SKIP LOCKED",
        )
        .bind(peer)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((seq, kind, Json(body))) = head else {
            break;
        };
        let current = match kind.as_str() {
            "social" => social::deliverable(&mut tx, peer, &body).await?,
            "room" => people::deliverable(&mut tx, peer, &body).await?,
            _ => return Err(Fault::Invalid),
        };
        if current {
            let bytes = serde_json::to_vec(&Exchange::Deliver(Delivery {
                from: own.clone(),
                to: peer.to_owned(),
                seq,
                nonce: hex::encode(auth::secret()?),
                kind,
                body,
            }))
            .map_err(|_| Fault::Invalid)?;
            let key = auth::digest(&bytes);
            sqlx::query("UPDATE croffle.federation_outbox SET proof = $3, due = clock_timestamp() + interval '20 seconds' WHERE domain = $1 AND seq = $2")
                .bind(peer).bind(seq).bind(key.as_slice()).execute(&mut *tx).await?;
            tx.commit().await?;
            return Ok(Some(Attempt { own, key, bytes }));
        }
        sqlx::query("DELETE FROM croffle.federation_outbox WHERE domain = $1 AND seq = $2")
            .bind(peer)
            .bind(seq)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(None)
}

async fn send(pool: &PgPool, peer: &str, attempt: Attempt) -> Result<bool, Fault> {
    let receipt: Receipt = post(pool, peer, &attempt.own, attempt.bytes, DELIVERY_TIMEOUT).await?;
    verify(&attempt.key, decision(receipt.accepted), &receipt.proof)?;
    Ok(receipt.accepted)
}

async fn flush(pool: &PgPool, peer: &str) -> Result<(), Fault> {
    for _ in 0..32 {
        let Some(attempt) = claim(pool, peer).await? else {
            break;
        };
        let key = attempt.key;
        match send(pool, peer, attempt).await {
            Ok(true) => {
                sqlx::query(
                    "DELETE FROM croffle.federation_outbox WHERE domain = $1 AND proof = $2",
                )
                .bind(peer)
                .bind(key.as_slice())
                .execute(pool)
                .await?;
            }
            Ok(false) => {
                let mut tx = pool.begin().await?;
                let rejected: Option<(String, Json<Value>)> = sqlx::query_as(
                    "DELETE FROM croffle.federation_outbox WHERE domain = $1 AND proof = $2 RETURNING kind, body",
                ).bind(peer).bind(key.as_slice()).fetch_optional(&mut *tx).await?;
                if let Some((kind, Json(body))) = rejected
                    && kind == "room"
                {
                    people::rejected(&mut tx, peer, body).await?;
                }
                tx.commit().await?;
            }
            Err(fault) => {
                tracing::debug!(
                    federation.fault = fault.code(),
                    "federation delivery deferred"
                );
                // Only a verified receipt is terminal. Offline, refused,
                // timed out and malformed responses are all recoverable.
                sqlx::query(
                    "UPDATE croffle.federation_outbox SET proof = NULL, attempts = least(attempts + 1, 8), \
                     due = clock_timestamp() + make_interval(secs => (2 << least(attempts, 7))) \
                     WHERE domain = $1 AND proof = $2",
                ).bind(peer).bind(key.as_slice()).execute(pool).await?;
                break;
            }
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
         ORDER BY domain, seq) heads WHERE due <= now() ORDER BY due",
    ).fetch_all(pool).await?;
    let mut work = stream::iter(peers)
        .map(|peer| async move { flush(pool, &peer).await })
        .buffer_unordered(4);
    let mut result = Ok(());
    while let Some(update) = work.next().await {
        result = result.and(update);
    }
    result
}

/// One installation-wide worker, independent of account and bot polling.
/// Dropping this future on listener shutdown cancels all pending requests.
pub async fn worker(state: &AppState) -> Infallible {
    let mut poll = time::interval(Duration::from_secs(2));
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        poll.tick().await;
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
