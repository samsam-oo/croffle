//! The engine's single shared, append-only event log.
//!
//! Every active device replays the same stream, so reads take no device:
//! callers authorize before they read or append. Each stored event carries
//! `actor_id`, the device that caused it, which is set here from the caller
//! and never taken from client input.
//!
//! Writers serialize on a transaction-scoped advisory lock taken before the
//! cursor is allocated. Cursors therefore commit in increasing order across
//! engine instances, and a reader that pages from the last cursor it saw
//! never skips an event that commits later with a smaller cursor. The lock is
//! held until the writing transaction ends.
//!
//! No event text may carry a credential: [`append_in`] refuses
//! credential-shaped text ([`crate::guard::check`]) for every kind, so this
//! is the one sink every chat, AI, approval, node, and channel text passes.
//! Callers that must still record untrusted text pass it through
//! [`crate::guard::withhold`] first.

use croffle_proto::v1::{self, Envelope, envelope::Payload};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::broadcast;

use crate::{Fault, guard};

/// Advisory lock key shared by every writer of `croffle.events`.
const WRITE_LOCK: i64 = i64::from_be_bytes(*b"croflevt");

/// Most events returned by one [`Events::page`] call.
const PAGE_LIMIT: i64 = 100;

/// Pending wake-ups per subscriber; a lagging subscriber still wakes once.
const WAKE_CAPACITY: usize = 16;

/// Handle to the event log plus the in-process wake signal.
#[derive(Clone)]
pub struct Events {
    pool: PgPool,
    wake: broadcast::Sender<()>,
}

impl Events {
    pub fn new(pool: PgPool) -> Self {
        let (wake, _) = broadcast::channel(WAKE_CAPACITY);
        Self { pool, wake }
    }

    /// Appends `event` on behalf of device `actor_id` in its own transaction
    /// and wakes subscribers after commit. Returns the stored event.
    pub async fn append(&self, actor_id: i64, event: v1::Event) -> Result<v1::Event, Fault> {
        let mut tx = self.pool.begin().await?;
        let event = append_in(&mut tx, actor_id, event).await?;
        tx.commit().await?;
        self.notify();
        Ok(event)
    }

    /// Up to 100 events with a cursor greater than `after`, in cursor order.
    pub async fn page(&self, after: i64) -> Result<Vec<v1::Event>, Fault> {
        if after < 0 {
            return Err(Fault::Invalid);
        }
        let rows: Vec<(i64, i64, String, i64, i64, i64, String)> = sqlx::query_as(
            "SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text \
             FROM croffle.events WHERE cursor > $1 ORDER BY cursor LIMIT $2",
        )
        .bind(after)
        .bind(PAGE_LIMIT)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(
                |(cursor, actor_id, kind, bot_id, session_id, approval_id, text)| v1::Event {
                    cursor,
                    kind,
                    bot_id,
                    session_id,
                    text,
                    approval_id,
                    actor_id,
                },
            )
            .collect())
    }

    /// Cursor of the newest committed event, or 0 when the log is empty.
    pub async fn latest(&self) -> Result<i64, Fault> {
        Ok(
            sqlx::query_scalar("SELECT COALESCE(max(cursor), 0) FROM croffle.events")
                .fetch_one(&self.pool)
                .await?,
        )
    }

    /// Wakes subscribers. Call after committing a transaction that used
    /// [`append_in`]. The signal carries no data.
    pub fn notify(&self) {
        // An error only means nobody is subscribed, so nobody needs waking.
        self.wake.send(()).ok();
    }

    /// Receiver woken after appends on this engine instance. Events from
    /// other instances arrive without a wake, so consumers also poll.
    pub fn subscribe(&self) -> broadcast::Receiver<()> {
        self.wake.subscribe()
    }
}

/// Appends `event` on behalf of device `actor_id` inside `tx`, so it commits
/// atomically with the caller's other writes. The caller's `cursor` and
/// `actor_id` are replaced. Takes the log's write lock until `tx` ends: take
/// other locks first, keep the rest of `tx` short, and call
/// [`Events::notify`] after commit. Credential-shaped text is `Invalid`.
pub async fn append_in(
    tx: &mut Transaction<'_, Postgres>,
    actor_id: i64,
    mut event: v1::Event,
) -> Result<v1::Event, Fault> {
    guard::check(&event.text)?;
    event.actor_id = actor_id;
    // The real cursor is not known before the insert. The largest one has the
    // longest encoding, so the check also bounds the stored event's size.
    event.cursor = i64::MAX;
    let mut event = checked(event)?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(WRITE_LOCK)
        .execute(&mut **tx)
        .await?;
    event.cursor = sqlx::query_scalar(
        "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING cursor",
    )
    .bind(event.actor_id)
    .bind(&event.kind)
    .bind(event.bot_id)
    .bind(event.session_id)
    .bind(event.approval_id)
    .bind(&event.text)
    .fetch_one(&mut **tx)
    .await?;
    Ok(event)
}

/// Applies the wire rules a client would, so no stored event can poison a
/// replay.
fn checked(event: v1::Event) -> Result<v1::Event, Fault> {
    let envelope = Envelope {
        payload: Some(Payload::Event(event)),
    };
    croffle_proto::validate(&envelope).map_err(|_| Fault::Invalid)?;
    match envelope.payload {
        Some(Payload::Event(event)) => Ok(event),
        _ => Err(Fault::Invalid),
    }
}
