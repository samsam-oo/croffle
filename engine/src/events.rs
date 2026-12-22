//! The engine's single shared, append-only event log.
//!
//! Every active device replays the same stream, so reads take no device:
//! callers authorize before they read or append. Each stored event carries
//! `actor_id`, the device that caused it, which is set here from the caller
//! and never taken from client input, and `created_at_ms`, the Unix
//! milliseconds the database stored it at, or 0 for events stored before
//! the time was kept.
//!
//! Writers serialize on a transaction-scoped advisory lock taken before the
//! cursor is allocated. Cursors therefore commit in increasing order across
//! engine instances, and a reader that pages from the last cursor it saw
//! never skips an event that commits later with a smaller cursor. The lock is
//! held until the writing transaction ends.
//!
//! What people write in linked channels stays off the web: the reads that
//! serve devices (`Events::recent`, `Events::visible`, and
//! `Events::history`) leave out every `channel` event, however old, and
//! every event of a session that only a channel uses
//! (`croffle.sessions.channel_only`). [`Events::page`] and the log itself
//! keep them for the engine.
//!
//! No event text may carry a credential: [`append_in`] refuses
//! credential-shaped text ([`crate::guard::check`]) for every kind, so this
//! is the one sink every chat, AI, approval, node, and channel text passes.
//! Callers that must still record untrusted text pass it through
//! [`crate::guard::withhold`] first.

use croffle_proto::MAX_CREATED_AT_MS;
use croffle_proto::v1::{self, Envelope, envelope::Payload};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::broadcast;

use crate::{Fault, guard};

/// Advisory lock key shared by every writer of `croffle.events`.
const WRITE_LOCK: i64 = i64::from_be_bytes(*b"croflevt");

/// Most events one [`Events::page`] or [`Events::visible`] call returns.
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
/// approval_id, text, created_at_ms`.
type Row = (i64, i64, String, i64, i64, i64, String, i64);

/// [`Events::recent`] in one statement, so one snapshot: the newest
/// [`RECENT_LIMIT`] visible events (`$1`) by the primary key, plus, older
/// than all of them, the `ai_started` event of each running turn of every
/// visible session (its `ai_turn` and the concurrent `parallel_turns`; the
/// roster is small) and the `approval_requested` event of the newest `$2`
/// pending approvals (`approvals_pending`, then `events_approval_requests`)
/// of those sessions. An ending
/// commits together with taking its cursor out of `ai_turn` or
/// `parallel_turns`, and a decision with leaving `pending`, so no extra
/// event belongs to a turn or approval that the window shows closed.
const RECENT: &str = "\
    WITH tail AS ( \
        SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms \
        FROM croffle.events e \
        WHERE kind <> 'channel' AND NOT EXISTS ( \
            SELECT 1 FROM croffle.sessions s WHERE s.id = e.session_id AND s.channel_only \
        ) \
        ORDER BY cursor DESC LIMIT $1 \
    ), edge AS ( \
        SELECT min(cursor) AS cursor FROM tail \
    ) \
    SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms \
    FROM tail \
    UNION ALL \
    SELECT e.cursor, e.actor_id, e.kind, e.bot_id, e.session_id, e.approval_id, e.text, \
        e.created_at_ms \
    FROM croffle.sessions s \
    CROSS JOIN LATERAL unnest(array_append(s.parallel_turns, s.ai_turn)) AS r (turn) \
    JOIN croffle.events e ON e.cursor = r.turn \
    CROSS JOIN edge \
    WHERE e.kind = 'ai_started' AND e.session_id = s.id AND NOT s.channel_only \
        AND e.cursor < edge.cursor \
    UNION ALL \
    SELECT * FROM ( \
        SELECT e.cursor, e.actor_id, e.kind, e.bot_id, e.session_id, e.approval_id, e.text, \
            e.created_at_ms \
        FROM croffle.approvals a \
        JOIN croffle.events e \
            ON e.approval_id = a.id AND e.kind = 'approval_requested' \
        JOIN croffle.sessions s ON s.id = a.session_id AND NOT s.channel_only \
        CROSS JOIN edge \
        WHERE a.state = 'pending' AND e.session_id = a.session_id \
            AND e.cursor < edge.cursor \
        ORDER BY a.id DESC LIMIT $2 \
    ) pending \
    ORDER BY cursor";

/// Visible events after `$1`, oldest first, by the primary key.
const VISIBLE: &str = "\
    SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms \
    FROM croffle.events e \
    WHERE cursor > $1 AND kind <> 'channel' AND NOT EXISTS ( \
        SELECT 1 FROM croffle.sessions s WHERE s.id = e.session_id AND s.channel_only \
    ) \
    ORDER BY cursor LIMIT $2";

/// One session's visible events before `$2`, newest first, by
/// `events_session_cursor`.
const OLDER: &str = "\
    SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms \
    FROM croffle.events \
    WHERE session_id = $1 AND cursor < $2 AND kind <> 'channel' AND NOT EXISTS ( \
        SELECT 1 FROM croffle.sessions WHERE id = $1 AND channel_only \
    ) \
    ORDER BY cursor DESC LIMIT $3";

/// One session's visible events after `$2`, oldest first, by
/// `events_session_cursor`.
const NEWER: &str = "\
    SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms \
    FROM croffle.events \
    WHERE session_id = $1 AND cursor > $2 AND kind <> 'channel' AND NOT EXISTS ( \
        SELECT 1 FROM croffle.sessions WHERE id = $1 AND channel_only \
    ) \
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

    /// Up to 100 events with a cursor greater than `after`, in cursor order,
    /// channel messages included: for the engine, never for a device.
    pub async fn page(&self, after: i64) -> Result<Vec<v1::Event>, Fault> {
        if after < 0 {
            return Err(Fault::Invalid);
        }
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms \
             FROM croffle.events WHERE cursor > $1 ORDER BY cursor LIMIT $2",
        )
        .bind(after)
        .bind(PAGE_LIMIT)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(event).collect())
    }

    /// The start of a device's fresh replay, in cursor order: the newest 100
    /// visible events (the window), preceded, when older than all of them,
    /// by the `ai_started` event of every running AI turn and the
    /// `approval_requested` event of each of the newest 40 pending
    /// approvals, so a client can still stop the turn or decide the
    /// approval. Read from one snapshot. When the log holds more than 100
    /// visible events, the last 100 returned are the window and anything
    /// before them is such an extra event; older history comes from
    /// [`Events::history`]. Continue with [`Events::visible`] from the
    /// cursor returned, which is past any hidden events at the end.
    pub(crate) async fn recent(&self) -> Result<(Vec<v1::Event>, i64), Fault> {
        // Read first: cursors commit in order, so the later snapshot holds
        // every event up to it.
        let latest = self.latest().await?;
        let rows: Vec<Row> = sqlx::query_as(RECENT)
            .bind(RECENT_LIMIT)
            .bind(PENDING_LIMIT)
            .fetch_all(&self.pool)
            .await?;
        let through = rows.last().map_or(latest, |last| latest.max(last.0));
        Ok((rows.into_iter().map(event).collect(), through))
    }

    /// Up to 100 events for a device with a cursor greater than `after`, in
    /// cursor order, and the cursor to continue from. That cursor also
    /// passes hidden events, so it can move on without any event returned;
    /// it equals `after` only when nothing newer is stored.
    pub(crate) async fn visible(&self, after: i64) -> Result<(Vec<v1::Event>, i64), Fault> {
        // Read first, as in `recent`.
        let latest = self.latest().await?;
        if latest <= after {
            return Ok((Vec::new(), after));
        }
        let rows: Vec<Row> = sqlx::query_as(VISIBLE)
            .bind(after)
            .bind(PAGE_LIMIT)
            .fetch_all(&self.pool)
            .await?;
        let through = match rows.last() {
            // More may follow a full page.
            Some(last) if rows.len() == PAGE_LIMIT as usize => last.0,
            Some(last) => latest.max(last.0),
            None => latest,
        };
        Ok((rows.into_iter().map(event).collect(), through))
    }

    /// Up to 40 visible events of session `session_id` beyond the exclusive
    /// `bound`, the ones closest to it, oldest first, and whether the
    /// session has more of them in that direction. `Invalid` for a session
    /// ID or bound out of range or a session that does not exist or that
    /// only a channel uses.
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
            let shown: bool = sqlx::query_scalar(
                "SELECT EXISTS ( \
                     SELECT 1 FROM croffle.sessions WHERE id = $1 AND NOT channel_only \
                 )",
            )
            .bind(session_id)
            .fetch_one(&self.pool)
            .await?;
            if !shown {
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
/// atomically with the caller's other writes. The caller's `cursor`,
/// `actor_id`, and `created_at_ms` are replaced: the time is the database
/// clock at the insert, never the caller's. Takes the log's write lock until
/// `tx` ends: take other locks first, keep the rest of `tx` short, and call
/// [`Events::notify`] after commit. Credential-shaped text is `Invalid`.
pub async fn append_in(
    tx: &mut Transaction<'_, Postgres>,
    actor_id: i64,
    mut event: v1::Event,
) -> Result<v1::Event, Fault> {
    guard::check(&event.text)?;
    event.actor_id = actor_id;
    // The real cursor and time are not known before the insert. The largest
    // ones have the longest encodings, so the check also bounds the stored
    // event's size.
    event.cursor = i64::MAX;
    event.created_at_ms = MAX_CREATED_AT_MS;
    let mut event = checked(event)?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(WRITE_LOCK)
        .execute(&mut **tx)
        .await?;
    // `created_at_ms` takes the column default (migration 0027), the clock
    // at the insert.
    (event.cursor, event.created_at_ms) = sqlx::query_as::<_, (i64, i64)>(
        "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING cursor, created_at_ms",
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
fn event(
    (cursor, actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms): Row,
) -> v1::Event {
    v1::Event {
        cursor,
        kind,
        bot_id,
        session_id,
        text,
        approval_id,
        actor_id,
        created_at_ms,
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
