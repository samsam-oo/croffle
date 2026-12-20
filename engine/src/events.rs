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

/// Newest events [`Events::recent`] returns.
const RECENT_LIMIT: i64 = 100;

/// Most pending approval requests [`Events::recent`] adds before its window.
const PENDING_LIMIT: i64 = 40;

/// Most events returned by one [`Events::history`] call.
const HISTORY_LIMIT: i64 = 40;

/// Pending wake-ups per subscriber; a lagging subscriber still wakes once.
const WAKE_CAPACITY: usize = 16;

/// A stored event: `cursor, actor_id, kind, bot_id, session_id,
/// approval_id, text`.
type Row = (i64, i64, String, i64, i64, i64, String);

/// [`Events::recent`] in one statement, so one snapshot: the newest
/// [`RECENT_LIMIT`] events (`$1`) by the primary key, plus, older than all
/// of them, the `ai_started` event of each session's running turn (the
/// roster is small) and the `approval_requested` event of the newest
/// `$2` pending approvals (`approvals_pending`, then
/// `events_approval_requests`). An ending commits together with clearing
/// `ai_turn`, and a decision with leaving `pending`, so no extra event
/// belongs to a turn or approval that the window shows closed.
const RECENT: &str = "\
    WITH tail AS ( \
        SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text \
        FROM croffle.events ORDER BY cursor DESC LIMIT $1 \
    ), edge AS ( \
        SELECT min(cursor) AS cursor FROM tail \
    ) \
    SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text FROM tail \
    UNION ALL \
    SELECT e.cursor, e.actor_id, e.kind, e.bot_id, e.session_id, e.approval_id, e.text \
    FROM croffle.sessions s \
    JOIN croffle.events e ON e.cursor = s.ai_turn \
    CROSS JOIN edge \
    WHERE e.kind = 'ai_started' AND e.session_id = s.id \
        AND e.cursor < edge.cursor \
    UNION ALL \
    SELECT * FROM ( \
        SELECT e.cursor, e.actor_id, e.kind, e.bot_id, e.session_id, e.approval_id, e.text \
        FROM croffle.approvals a \
        JOIN croffle.events e \
            ON e.approval_id = a.id AND e.kind = 'approval_requested' \
        CROSS JOIN edge \
        WHERE a.state = 'pending' AND e.session_id = a.session_id \
            AND e.cursor < edge.cursor \
        ORDER BY a.id DESC LIMIT $2 \
    ) pending \
    ORDER BY cursor";

/// One session's events before `$2`, newest first, by `events_session_cursor`.
const OLDER: &str = "\
    SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text \
    FROM croffle.events WHERE session_id = $1 AND cursor < $2 \
    ORDER BY cursor DESC LIMIT $3";

/// One session's events after `$2`, oldest first, by `events_session_cursor`.
const NEWER: &str = "\
    SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text \
    FROM croffle.events WHERE session_id = $1 AND cursor > $2 \
    ORDER BY cursor LIMIT $3";

/// Direction and exclusive cursor of an [`Events::history`] page.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Bound {
    /// Events with a smaller cursor; positive.
    Before(i64),
    /// Events with a greater cursor; not negative.
    After(i64),
}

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
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text \
             FROM croffle.events WHERE cursor > $1 ORDER BY cursor LIMIT $2",
        )
        .bind(after)
        .bind(PAGE_LIMIT)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(event).collect())
    }

    /// The start of a fresh replay, in cursor order: the newest 100 events
    /// (the window), preceded, when older than all of them, by the
    /// `ai_started` event of every running AI turn and the
    /// `approval_requested` event of each of the newest 40 pending
    /// approvals, so a client can still stop the turn or decide the
    /// approval. Read from one snapshot. When the log holds more than 100
    /// events, the last 100 returned are the window and anything before
    /// them is such an extra event; older history comes from
    /// [`Events::history`]. Continue with [`Events::page`] from the last
    /// cursor returned.
    pub(crate) async fn recent(&self) -> Result<Vec<v1::Event>, Fault> {
        let rows: Vec<Row> = sqlx::query_as(RECENT)
            .bind(RECENT_LIMIT)
            .bind(PENDING_LIMIT)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(event).collect())
    }

    /// Up to 40 events of session `session_id` beyond the exclusive
    /// `bound`, the ones closest to it, oldest first, and whether the
    /// session has more events in that direction. `Invalid` for a session
    /// ID or bound out of range or a session that does not exist.
    pub(crate) async fn history(
        &self,
        session_id: i64,
        bound: Bound,
    ) -> Result<(Vec<v1::Event>, bool), Fault> {
        let (query, cursor) = match bound {
            Bound::Before(cursor) if cursor > 0 => (OLDER, cursor),
            Bound::After(cursor) if cursor >= 0 => (NEWER, cursor),
            _ => return Err(Fault::Invalid),
        };
        if session_id <= 0 {
            return Err(Fault::Invalid);
        }
        let mut rows: Vec<Row> = sqlx::query_as(query)
            .bind(session_id)
            .bind(cursor)
            .bind(HISTORY_LIMIT + 1)
            .fetch_all(&self.pool)
            .await?;
        if rows.is_empty() {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.sessions WHERE id = $1)")
                    .bind(session_id)
                    .fetch_one(&self.pool)
                    .await?;
            if !exists {
                return Err(Fault::Invalid);
            }
        }
        let more = rows.len() > HISTORY_LIMIT as usize;
        rows.truncate(HISTORY_LIMIT as usize);
        if let Bound::Before(_) = bound {
            rows.reverse();
        }
        Ok((rows.into_iter().map(event).collect(), more))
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

/// The wire form of a stored event.
fn event((cursor, actor_id, kind, bot_id, session_id, approval_id, text): Row) -> v1::Event {
    v1::Event {
        cursor,
        kind,
        bot_id,
        session_id,
        text,
        approval_id,
        actor_id,
    }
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
