//! What waits for each destination, and in which order it goes.
//!
//! A row is sent under its number until a verified receipt. One that needs
//! more than the way out or the other server offers is *held*, with every
//! later delivery of its room, and the others pass it. The receiver ignores a
//! number at or below its last one, so held rows get new numbers before they
//! go. A row that may have arrived before it was held first asks for the fate
//! of its number with an empty delivery, which changes nothing.

use serde_json::Value;
use sqlx::PgConnection;
use sqlx::types::Json;

use super::{Delivery, Exchange, link, settings};
use crate::accounts::social;
use crate::db::PgPool;
use crate::{Fault, auth, people};

/// Commits that queue a delivery announce its destination here, and those that
/// want a file the server that has it.
pub(crate) const CHANNEL: &str = "croffle_federation";

/// Enqueue in the application transaction. A local revocation must work
/// even while delivery is disabled or the destination is denied.
pub(crate) async fn enqueue(
    db: &mut PgConnection,
    domain: &str,
    kind: &str,
    body: Value,
) -> Result<(), Fault> {
    enqueue_needing(db, domain, kind, body, &[]).await
}

/// [`enqueue`] for what only a server that supports all of `needs` may get.
pub(crate) async fn enqueue_needing(
    db: &mut PgConnection,
    domain: &str,
    kind: &str,
    body: Value,
    needs: &[&str],
) -> Result<(), Fault> {
    settings::validate(domain)?;
    let body = serde_json::to_string(&body).map_err(|_| Fault::Invalid)?;
    if body.len() > super::MAX_PAYLOAD {
        return Err(Fault::Invalid);
    }
    sqlx::query(
        "WITH next AS (INSERT INTO croffle.federation_sent AS s (domain, last_sent) VALUES ($1, 1) \
         ON CONFLICT (workspace_id, domain) DO UPDATE SET last_sent = s.last_sent + 1 RETURNING last_sent), \
         queued AS (INSERT INTO croffle.federation_outbox (domain, seq, kind, body, needs) \
             SELECT $1, last_sent, $2, $3::text::jsonb, $4 FROM next) \
         SELECT pg_notify($5, $1)",
    )
    .bind(domain)
    .bind(kind)
    .bind(body)
    .bind(needs)
    .bind(CHANNEL)
    .execute(db)
    .await?;
    Ok(())
}

/// Whether the server at `domain` last said that it supports `feature`.
pub(crate) async fn supports(
    db: &mut PgConnection,
    domain: &str,
    feature: &str,
) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM croffle.federation_sent WHERE domain = $1 AND $2 = ANY(features))",
    )
    .bind(domain)
    .bind(feature)
    .fetch_one(db)
    .await?)
}

/// Whether every other server that takes part in `room` supports `feature`.
/// A room on this server alone has everything this version has.
pub(crate) async fn room_supports(
    db: &mut PgConnection,
    room: &str,
    feature: &str,
) -> Result<bool, Fault> {
    let domains: Vec<String> = sqlx::query_scalar(
        "SELECT p.domain FROM croffle.local_members m JOIN croffle.remote_people p ON p.id = m.user_id \
         WHERE m.room = $1 AND NOT m.departed \
         UNION SELECT origin FROM croffle.local_rooms WHERE id = $1 AND origin IS NOT NULL",
    )
    .bind(room)
    .fetch_all(&mut *db)
    .await?;
    for domain in domains {
        if !supports(db, &domain, feature).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Keeps the answer of `domain`, or that it knows no links.
pub(super) async fn record(
    pool: &PgPool,
    domain: &str,
    features: Option<&[String]>,
) -> Result<(), Fault> {
    sqlx::query(
        "INSERT INTO croffle.federation_sent (domain, last_sent, features, asked_at) \
         VALUES ($1, 0, $2, clock_timestamp()) ON CONFLICT (workspace_id, domain) \
         DO UPDATE SET features = excluded.features, asked_at = excluded.asked_at",
    )
    .bind(domain)
    .bind(features)
    .execute(pool)
    .await?;
    Ok(())
}

/// One delivery on its way.
pub(super) struct Attempt {
    pub(super) own: String,
    pub(super) bytes: Vec<u8>,
    pub(super) lease: Lease,
}

/// Only a receipt for exactly the bytes with this digest ends the attempt.
pub(super) struct Lease {
    pub(super) key: [u8; 32],
    /// Asks for the fate of the number and carries nothing.
    probe: bool,
}

pub(super) enum Outcome {
    Accepted,
    Rejected,
    /// No verified receipt. Try again after a wait that starts at this many
    /// seconds and doubles.
    Deferred(f64),
}

#[derive(sqlx::FromRow)]
struct Head {
    seq: i64,
    kind: String,
    #[sqlx(json)]
    body: Value,
    /// The way out takes everything this delivery needs.
    fits: bool,
    held: bool,
    /// It may have arrived already.
    tried: bool,
}

pub(super) enum Route<'a> {
    Exchange(&'a link::Links),
    Link(&'a [String]),
}

/// Never skip a busy or backed-off head to lease a later message. A new
/// attempt changes both the nonce and the digest, fencing an old worker.
pub(super) async fn claim(
    pool: &PgPool,
    peer: &str,
    route: Route<'_>,
) -> Result<Option<Attempt>, Fault> {
    let mut tx = pool.begin().await?;
    let own = match settings::check(&mut tx, peer).await {
        Ok(own) => own,
        Err(Fault::Forbidden) => return Ok(None),
        Err(fault) => return Err(fault),
    };
    let features = match route {
        Route::Exchange(links) => {
            // Serialize the handoff with release before checking again: a
            // flush selected before the link opened must not hold its rows.
            sqlx::query("SELECT FROM croffle.federation_sent WHERE domain = $1 FOR KEY SHARE")
                .bind(peer)
                .execute(&mut *tx)
                .await?;
            if links.open(peer) {
                return Ok(None);
            }
            &[][..]
        }
        Route::Link(features) => features,
    };
    let mut attempt = None;
    let mut stranded = Vec::new();
    // A long offline period can leave a backlog of withdrawn messages.
    // Bound the number of locks held while pruning it.
    for _ in 0..32 {
        let head: Option<Head> = sqlx::query_as(
            "SELECT seq, kind, body, needs <@ $2 AS fits, held, (proof IS NOT NULL OR attempts > 0) AS tried \
             FROM croffle.federation_outbox WHERE domain = $1 \
             AND seq = (SELECT min(seq) FROM croffle.federation_outbox WHERE domain = $1 \
                        AND (NOT held OR proof IS NOT NULL OR attempts > 0)) \
             AND due <= clock_timestamp() FOR UPDATE SKIP LOCKED",
        )
        .bind(peer)
        .bind(features)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(Head {
            seq,
            kind,
            mut body,
            fits,
            held,
            tried,
        }) = head
        else {
            break;
        };
        let current = match kind.as_str() {
            "social" => social::deliverable(&mut tx, peer, &body).await?,
            "room" => people::deliverable(&mut tx, peer, &body).await?,
            _ => return Err(Fault::Invalid),
        };
        if !current {
            sqlx::query("DELETE FROM croffle.federation_outbox WHERE domain = $1 AND seq = $2")
                .bind(peer)
                .bind(seq)
                .execute(&mut *tx)
                .await?;
            if kind == "room" {
                stranded.extend(people::withdrawn(&mut tx, &body).await?);
            }
            continue;
        }
        let fits = fits || (kind == "room" && people::simplify(&mut tx, &mut body).await?);
        let hold = held || !fits || waits(&mut tx, peer, seq, &kind, &body).await?;
        if hold {
            sqlx::query(
                "UPDATE croffle.federation_outbox SET held = true WHERE domain = $1 AND seq = $2",
            )
            .bind(peer)
            .bind(seq)
            .execute(&mut *tx)
            .await?;
            if !tried {
                continue;
            }
            // No version takes this body: a number that did not arrive is
            // refused and used up, one that did keeps its answer.
            body = Value::Null;
        }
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
        attempt = Some(Attempt {
            own,
            bytes,
            lease: Lease { key, probe: hold },
        });
        break;
    }
    tx.commit().await?;
    for room in stranded {
        super::changed(pool, &room).await?;
    }
    Ok(attempt)
}

/// The entries of a room only make sense in their order, so one that waits
/// keeps back those after it. Only its end does not wait.
async fn waits(
    db: &mut PgConnection,
    peer: &str,
    seq: i64,
    kind: &str,
    body: &Value,
) -> Result<bool, Fault> {
    if kind != "room" || body["action"]["op"] == "end" {
        return Ok(false);
    }
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM croffle.federation_outbox WHERE domain = $1 AND seq <> $2 \
         AND held AND body->'room' = $3)",
    )
    .bind(peer)
    .bind(seq)
    .bind(&body["room"])
    .fetch_one(db)
    .await?)
}

/// Applies the answer to an attempt, unless a later one has replaced it.
pub(super) async fn settle(
    pool: &PgPool,
    peer: &str,
    lease: &Lease,
    outcome: Outcome,
) -> Result<(), Fault> {
    let key = lease.key.as_slice();
    match outcome {
        Outcome::Accepted => {
            sqlx::query("DELETE FROM croffle.federation_outbox WHERE domain = $1 AND proof = $2")
                .bind(peer)
                .bind(key)
                .execute(pool)
                .await?;
        }
        Outcome::Rejected if lease.probe => {
            sqlx::query(
                "UPDATE croffle.federation_outbox SET proof = NULL, attempts = 0, due = clock_timestamp() \
                 WHERE domain = $1 AND proof = $2",
            )
            .bind(peer)
            .bind(key)
            .execute(pool)
            .await?;
        }
        Outcome::Rejected => {
            let mut tx = pool.begin().await?;
            let rejected: Option<(String, Json<Value>)> = sqlx::query_as(
                "DELETE FROM croffle.federation_outbox WHERE domain = $1 AND proof = $2 RETURNING kind, body",
            ).bind(peer).bind(key).fetch_optional(&mut *tx).await?;
            let room = match rejected {
                Some((kind, Json(body))) if kind == "room" => {
                    people::rejected(&mut tx, peer, &body).await?
                }
                _ => return Ok(tx.commit().await?),
            };
            tx.commit().await?;
            super::changed(pool, &room).await?;
        }
        Outcome::Deferred(first) => {
            // Only a verified receipt is terminal. Offline, refused,
            // timed out and malformed responses are all recoverable.
            sqlx::query(
                "UPDATE croffle.federation_outbox SET proof = NULL, attempts = least(attempts + 1, 8), \
                 due = clock_timestamp() + make_interval(secs => $3::float8 * (1 << least(attempts, 7))) \
                 WHERE domain = $1 AND proof = $2",
            ).bind(peer).bind(key).bind(first).execute(pool).await?;
        }
    }
    Ok(())
}

/// After the handoff barrier in release, a new link fences old attempts and
/// skips their back-off. Keep uncertain held numbers eligible for a probe.
pub(super) async fn hurry(pool: &PgPool, peer: &str) -> Result<(), Fault> {
    sqlx::query(
        "UPDATE croffle.federation_outbox SET due = clock_timestamp(), proof = NULL, \
         attempts = CASE WHEN proof IS NOT NULL THEN greatest(attempts, 1) ELSE attempts END WHERE domain = $1 \
         AND seq = (SELECT min(seq) FROM croffle.federation_outbox WHERE domain = $1 \
                    AND (NOT held OR proof IS NOT NULL OR attempts > 0))",
    )
    .bind(peer)
    .execute(pool)
    .await?;
    Ok(())
}

/// Puts what was held back in the queue, everything in its order, once per
/// link. [`claim`] holds again what this link does not take either. False
/// while the fate of a held number is still open.
pub(super) async fn release(pool: &PgPool, peer: &str) -> Result<bool, Fault> {
    let mut tx = pool.begin().await?;
    // Also waits for queued deliveries that have a number but no commit yet.
    sqlx::query("SELECT FROM croffle.federation_sent WHERE domain = $1 FOR UPDATE")
        .bind(peer)
        .execute(&mut *tx)
        .await?;
    let (held, open): (bool, bool) = sqlx::query_as(
        "SELECT coalesce(bool_or(held), false), \
                coalesce(bool_or(held AND (proof IS NOT NULL OR attempts > 0)), false) \
         FROM croffle.federation_outbox WHERE domain = $1",
    )
    .bind(peer)
    .fetch_one(&mut *tx)
    .await?;
    if held && !open {
        // A row that may have arrived keeps its number, which is the lowest
        // of all that are not held, and stays in front.
        sqlx::query(
            "WITH sent AS (SELECT last_sent FROM croffle.federation_sent WHERE domain = $1), \
             moved AS (SELECT seq, row_number() OVER (ORDER BY seq) AS place \
                 FROM croffle.federation_outbox WHERE domain = $1 AND proof IS NULL AND attempts = 0), \
             counted AS (UPDATE croffle.federation_sent SET last_sent = last_sent + (SELECT count(*) FROM moved) \
                 WHERE domain = $1) \
             UPDATE croffle.federation_outbox o SET seq = sent.last_sent + moved.place, held = false \
             FROM sent, moved WHERE o.domain = $1 AND o.seq = moved.seq",
        )
        .bind(peer)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(!open)
}

/// Seconds until the next delivery may go out; `None` when nothing waits.
pub(super) async fn next_due(pool: &PgPool, peer: &str) -> Result<Option<f64>, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT greatest(extract(epoch FROM due - clock_timestamp())::float8, 0) \
         FROM croffle.federation_outbox WHERE domain = $1 AND (NOT held OR proof IS NOT NULL OR attempts > 0) \
         ORDER BY seq LIMIT 1",
    )
    .bind(peer)
    .fetch_optional(pool)
    .await?)
}
