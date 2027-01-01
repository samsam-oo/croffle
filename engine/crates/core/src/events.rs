//! The engine's single shared, append-only event log.
//!
//! Every active device replays the same stream, so reads take no device:
//! callers authorize before they read or append. Each stored event carries
//! `actor_id`, the device that caused it, which is set here from the caller
//! and never taken from client input, and `created_at_ms`, the Unix
//! milliseconds the database stored it at. Only imported history keeps
//! the message's original time instead. Zero means unknown.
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
//! (`croffle.sessions.channel_only`) except approval requests and decisions
//! and question cards (`ask_requested`, `ask_resolved`). Those events have
//! `session_id` projected to zero so the internal channel session is not
//! exposed. [`Events::page`] and the log itself keep the full
//! events for the engine.
//!
//! Pictures the AI gets are not events: `Events::screenshot` hands them to
//! the connected pages only (see `screenshots.rs`) and stores nothing.
//! Images a user sends or the AI shows are stored next to the log (see
//! `images.rs`); their event carries only their number, `image_count`. Answer
//! photos use the `image_count` in an `ask_resolved` event's JSON text instead:
//! the protobuf field stays zero for older clients. Files a user sends are
//! stored alongside them (see `files.rs`), counted by `file_count`. A `user`
//! event names the message it answers, if any, in `reply_to`, and holds
//! nothing of its text (see `chat/quote.rs`).
//!
//! Calls of one AI turn may run at the same time, so the `result` or `error`
//! of one that needed no approval names its `ai_tool` event in `call_id`.
//!
//! The log is the table `croffle.event_records`; `croffle.events` is the part
//! of it that shows, without the messages a user took back (see
//! `chat/rewind.rs`). Everything here reads that view, so a reader that was
//! away while messages went learns of it only from the `chat_rewound` event.
//! It also leaves out the entries of friend and group chats (`people/log.rs`),
//! which only `croffle.chat_events` has. Of this module only what serves
//! devices reads that: `recent` and `visible` when the subscription asks for
//! rooms, `history` for the chat that shows one, and `latest`. They return a
//! post as it is now ([`posts::revise`]), and only the place of a deleted one
//! (`croffle.deleted_posts`). The entries that change posts are news for
//! `visible` alone.
//! The events a forked chat begins with (see `chat/fork.rs`) are no news to a
//! device: only `Events::history` returns them.
//!
//! No event text may carry a credential: [`append_in`] and the import of chats
//! refuse credential-shaped text ([`crate::guard::check`]), the latter
//! checking each whole message before splitting it into pieces.
//! Callers that must still record untrusted text pass it through
//! [`crate::guard::withhold`] first. An entry of a room is stored as it is:
//! its text was checked when it was posted, and every copy has the same.

use std::any::Any;
use std::sync::{Arc, Mutex, PoisonError};

use crate::db::PgPool;
use croffle_proto::MAX_CREATED_AT_MS;
use croffle_proto::v1::{self, Envelope, envelope::Payload};
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use sqlx::{Postgres, Transaction};
use tokio::sync::broadcast;

use crate::changes::Changes;
use crate::node_wire::Image;
use crate::{Fault, guard};
use posts::RoomFile;

pub mod chat_reactions;
pub mod posts;
pub mod reactions;
mod shot;

pub use shot::Shot;

/// Event kind of a changed document, with only its database ID as text.
pub const DOCUMENT_CHANGED: &str = "document_changed";

/// Advisory lock key shared by every writer of `croffle.events`.
const WRITE_LOCK: i64 = i64::from_be_bytes(*b"croflevt");

/// Most events one [`Events::page`] or [`Events::visible`] call returns.
const PAGE_LIMIT: i64 = 100;

/// Newest events [`Events::recent`] returns.
const RECENT_LIMIT: i64 = 100;

/// Most pending approval requests, and as many open questions,
/// [`Events::recent`] adds before its window.
const PENDING_LIMIT: i64 = 40;

/// Most events returned by one [`Events::history`] call.
const HISTORY_LIMIT: i64 = 40;

/// Pending wake-ups per subscriber; a lagging subscriber still wakes once.
const WAKE_CAPACITY: usize = 16;

/// The rest of an entry of a room, the column `post`, with IDs of accounts and
/// posts. What is absent has no key.
#[derive(Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Post {
    pub id: String,
    /// The kind of the message in the room.
    pub step: String,
    /// The person whose bot is asked, and that bot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_bot: Option<i64>,
    /// The post this step continues.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<String>,
    /// The post a person replies to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<String>,
    /// As many as its event counts pictures and files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<RoomFile>,
    /// The post that an edit, deletion or reaction is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
    /// Whether that reaction is added or taken back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// Only where the post was, as `croffle.deleted_posts` has it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

impl Post {
    /// The wire form of entry `room_seq`, by `author` or their `author_bot`.
    pub fn wire(self, room_seq: i64, author: String, author_bot: i64) -> v1::Post {
        v1::Post {
            room_seq,
            author,
            author_bot,
            id: self.id,
            step: self.step,
            to: self.to.unwrap_or_default(),
            to_bot: self.to_bot.unwrap_or_default(),
            answers: self.answers.unwrap_or_default(),
            quote: self.quote.unwrap_or_default(),
            batch: self.batch.unwrap_or_default(),
            files: self.files.into_iter().map(RoomFile::wire).collect(),
            of: self.of.unwrap_or_default(),
            emoji: self.emoji.unwrap_or_default(),
            on: self.on.unwrap_or_default(),
            deleted: self.deleted,
            edited: false,
            changed: 0,
            reactions: Vec::new(),
        }
    }
}

/// A stored event, as [`columns`] reads it.
type Row = (
    i64,
    i64,
    String,
    i64,
    i64,
    i64,
    String,
    i64,
    i32,
    i64,
    i32,
    i64,
    i64,
    Option<String>,
    i64,
    Option<Json<Post>>,
);

/// The columns of event `e` for a [`Row`]. `$session` is the expression of its
/// `session_id`.
macro_rules! columns {
    ($session:literal) => {
        concat!(
            "e.cursor, e.actor_id, e.kind, e.bot_id, ",
            $session,
            " AS session_id, e.approval_id, e.text, e.created_at_ms, e.image_count, e.call_id, \
            e.file_count, e.reply_to, e.room_seq, e.author, e.author_bot, e.post"
        )
    };
    () => {
        columns!("e.session_id")
    };
    // The chat of a channel is not exposed.
    (shown) => {
        columns!("CASE WHEN s.channel_only THEN 0 ELSE e.session_id END")
    };
}

/// Whether devices may see event `e` of session `s`: all of a visible chat,
/// and what a hidden one needs a device for.
macro_rules! shown {
    () => {
        "(e.session_id = 0 OR NOT s.channel_only OR e.kind IN ( \
            'approval_requested', 'approval_approved', 'approval_denied', \
            'ask_requested', 'ask_resolved'))"
    };
}

/// Whether event `e` of session `s` is more than what devices get as history
/// only: the copy of another chat a fork begins with, and the entries of a room
/// from before the account joined it.
macro_rules! news {
    () => {
        "e.cursor > coalesce(s.fork_end, 0) AND (e.room_seq = 0 OR e.room_seq > s.history_end)"
    };
}

/// [`Events::recent`] in one statement, so one snapshot: the newest
/// [`RECENT_LIMIT`] visible events (`$1`) by the primary key, plus, older
/// than all of them, the `ai_started` event of each running turn of every
/// visible session (its `ai_turn` and the concurrent `parallel_turns`; the
/// roster is small), its assignment or last gallery, if any, and the
/// `approval_requested` event of the newest `$2`
/// pending approvals (`approvals_pending`, then `events_approval_requests`)
/// and the `ask_requested` event of the newest `$2` open questions of those
/// sessions. It also includes the approval and question events of hidden
/// sessions in the tail, and their pending requests, with their session IDs
/// projected to zero. `chat_read` and
/// `schedules_changed` events are left out: they only tell a client that was
/// connected of a change, and must not take the place of messages. An ending
/// commits together with
/// taking its cursor out of `ai_turn` or `parallel_turns`, and a decision
/// with leaving `pending`, so no extra event belongs to a turn, approval or
/// question that the window shows closed.
const RECENT: &str = concat!(
    "WITH tail AS (SELECT * FROM ((SELECT ",
    columns!(shown),
    " FROM croffle.chat_events e \
        LEFT JOIN croffle.chat_sessions s ON s.id = e.session_id \
        WHERE e.kind NOT IN ('channel', 'chat_read', 'schedules_changed') \
            AND ($3 OR e.room_seq = 0) AND e.of_seq = 0 AND ",
    news!(),
    " AND ",
    shown!(),
    " ORDER BY e.cursor DESC LIMIT $1) UNION ALL (SELECT ",
    columns!(),
    " FROM croffle.deleted_posts e \
        JOIN croffle.chat_sessions s ON s.id = e.session_id AND NOT s.channel_only \
        WHERE $3 AND ",
    news!(),
    " ORDER BY e.cursor DESC LIMIT $1)) newest ORDER BY cursor DESC LIMIT $1 \
    ), edge AS ( \
        SELECT min(cursor) AS cursor FROM tail \
    ), running AS ( \
        SELECT t.cursor, t.session_id, t.bot_id, a.cursor AS assignment \
        FROM croffle.sessions s \
        CROSS JOIN LATERAL unnest(array_append(s.parallel_turns, s.ai_turn)) AS r (turn) \
        JOIN croffle.events t ON t.cursor = r.turn AND t.session_id = s.id \
        LEFT JOIN croffle.events a \
            ON a.cursor = CASE WHEN t.text ~ '^[0-9]{1,18}$' THEN t.text::bigint END \
            AND a.session_id = t.session_id AND a.bot_id = t.bot_id AND a.kind = 'assignment' \
        WHERE t.kind = 'ai_started' AND NOT s.channel_only \
    ), markers AS ( \
        SELECT cursor FROM running \
        UNION SELECT assignment FROM running WHERE assignment IS NOT NULL \
        UNION SELECT gallery.cursor FROM running t CROSS JOIN edge \
        CROSS JOIN LATERAL ( \
            SELECT i.cursor FROM croffle.events i \
            WHERE i.session_id = t.session_id AND i.bot_id = t.bot_id \
                AND i.cursor > t.cursor AND i.kind = 'assistant_images' \
            ORDER BY i.cursor DESC LIMIT 1 \
        ) gallery \
        WHERE t.cursor < edge.cursor AND t.assignment IS NULL \
    ) \
    SELECT * FROM tail \
    UNION ALL SELECT ",
    columns!(),
    " FROM markers m JOIN croffle.chat_events e ON e.cursor = m.cursor \
    CROSS JOIN edge WHERE e.cursor < edge.cursor \
    UNION ALL \
    SELECT * FROM (SELECT ",
    columns!(shown),
    " FROM croffle.approvals a \
        JOIN croffle.chat_events e \
            ON e.approval_id = a.id AND e.kind = 'approval_requested' \
        JOIN croffle.sessions s ON s.id = a.session_id \
        CROSS JOIN edge \
        WHERE a.state = 'pending' AND e.session_id = a.session_id \
            AND e.cursor < edge.cursor \
        ORDER BY a.id DESC LIMIT $2 \
    ) pending \
    UNION ALL \
    SELECT * FROM (SELECT ",
    columns!(shown),
    " FROM croffle.asking q \
        JOIN croffle.sessions s ON s.id = q.session_id \
        JOIN croffle.chat_events e ON e.session_id = q.session_id AND e.cursor > q.turn \
            AND e.kind = 'ask_requested' AND e.text = q.request_id \
        CROSS JOIN edge \
        WHERE q.status = 'pending' AND e.cursor < edge.cursor \
        ORDER BY e.cursor DESC LIMIT $2 \
    ) asked \
    ORDER BY cursor"
);

/// Visible events after `$1`, oldest first, by the primary key. Of the edits of
/// a post only the latest: nobody gets a text that was replaced.
const VISIBLE: &str = concat!(
    "SELECT * FROM ((SELECT ",
    columns!(shown),
    " FROM croffle.chat_events e \
    LEFT JOIN croffle.chat_sessions s ON s.id = e.session_id \
    WHERE e.cursor > $1 AND e.kind <> 'channel' AND ($3 OR e.room_seq = 0) AND ",
    news!(),
    " AND ",
    shown!(),
    " AND (e.kind <> 'post_edit' OR NOT ",
    posts::superseded!("e"),
    ") ORDER BY e.cursor LIMIT $2) UNION ALL (SELECT ",
    columns!(),
    " FROM croffle.deleted_posts e \
    JOIN croffle.chat_sessions s ON s.id = e.session_id AND NOT s.channel_only \
    WHERE $3 AND e.cursor > $1 AND ",
    news!(),
    " ORDER BY e.cursor LIMIT $2)) next ORDER BY cursor LIMIT $2"
);

/// One session's visible events before `$2`, newest first, by
/// `events_session_cursor`.
const OLDER: &str = concat!(
    "SELECT * FROM ((SELECT ",
    columns!(),
    " FROM croffle.chat_events e \
    WHERE e.session_id = $1 AND e.cursor < $2 AND e.kind <> 'channel' AND e.of_seq = 0 \
    ORDER BY e.cursor DESC LIMIT $3) UNION ALL (SELECT ",
    columns!(),
    " FROM croffle.deleted_posts e WHERE e.session_id = $1 AND e.cursor < $2 \
    ORDER BY e.cursor DESC LIMIT $3)) older \
    WHERE EXISTS (SELECT 1 FROM croffle.chat_sessions WHERE id = $1 AND NOT channel_only) \
    ORDER BY cursor DESC LIMIT $3"
);

/// One session's visible events after `$2`, oldest first, by
/// `events_session_cursor`.
const NEWER: &str = concat!(
    "SELECT * FROM ((SELECT ",
    columns!(),
    " FROM croffle.chat_events e \
    WHERE e.session_id = $1 AND e.cursor > $2 AND e.kind <> 'channel' AND e.of_seq = 0 \
    ORDER BY e.cursor LIMIT $3) UNION ALL (SELECT ",
    columns!(),
    " FROM croffle.deleted_posts e WHERE e.session_id = $1 AND e.cursor > $2 \
    ORDER BY e.cursor LIMIT $3)) newer \
    WHERE EXISTS (SELECT 1 FROM croffle.chat_sessions WHERE id = $1 AND NOT channel_only) \
    ORDER BY cursor LIMIT $3"
);

/// Direction and exclusive cursor of an [`Events::history`] page.
#[derive(Clone, Copy, Debug)]
pub enum Bound {
    /// Events with a smaller cursor; positive.
    Before(i64),
    /// Events with a greater cursor; not negative.
    After(i64),
}

/// What waits in this process beside the event log and is never stored, such
/// as requests that wait for an approval. Its clones share one state.
pub trait Companion: Any + Send + Sync {
    /// The vault was locked or its key replaced.
    fn vault_closed(&self) {}
}

/// Handle to the event log plus the in-process wake signal, live
/// screenshots, and the [`Companion`]s of its requests, all shared by every
/// clone.
#[derive(Clone)]
pub struct Events {
    pool: PgPool,
    wake: broadcast::Sender<()>,
    shots: broadcast::Sender<Shot>,
    companions: Arc<Mutex<Vec<Arc<dyn Companion>>>>,
    changes: Changes,
}

impl Events {
    pub fn new(pool: PgPool) -> Self {
        Self::with_changes(pool, Changes::default())
    }

    pub fn with_changes(pool: PgPool, changes: Changes) -> Self {
        let (wake, _) = broadcast::channel(WAKE_CAPACITY);
        let (shots, _) = broadcast::channel(shot::CAPACITY);
        Self {
            pool,
            wake,
            shots,
            companions: Arc::default(),
            changes,
        }
    }

    /// Appends `event` on behalf of device `actor_id` in its own transaction
    /// and wakes subscribers after commit. Returns the stored event.
    pub async fn append(&self, actor_id: i64, event: v1::Event) -> Result<v1::Event, Fault> {
        let mut tx = self.pool.begin().await?;
        let event = append_in(&mut tx, actor_id, event).await?;
        tx.commit().await?;
        self.notify_of(&event.kind);
        Ok(event)
    }

    /// Up to 100 events with a cursor greater than `after`, in cursor order,
    /// channel messages included and rooms left out: for the engine, never for
    /// a device.
    pub async fn page(&self, after: i64) -> Result<Vec<v1::Event>, Fault> {
        if after < 0 {
            return Err(Fault::Invalid);
        }
        let rows: Vec<Row> = sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM croffle.chat_events e \
             WHERE e.cursor > $1 AND e.room_seq = 0 ORDER BY e.cursor LIMIT $2"
        ))
        .bind(after)
        .bind(PAGE_LIMIT)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(event).collect())
    }

    /// The start of a device's fresh replay, in cursor order: the newest 100
    /// visible events (the window), preceded, when older than all of them,
    /// by each running AI turn's start and the newest 40 pending approval
    /// requests and as many open questions, so a client can stop a turn,
    /// decide an approval or answer. A turn's
    /// assignment or most recent gallery also lets it distinguish internal
    /// work and image-only replies when the turn finishes live. Read from
    /// one snapshot, without any `chat_read` or `schedules_changed`. When the
    /// log holds more than 100
    /// visible events, the last 100 returned are the window and anything
    /// before them is such an extra event; older history comes from
    /// [`Events::history`]. Continue with [`Events::visible`] from the
    /// cursor returned, which is past any events left out at the end. `rooms`
    /// is whether the device takes the entries of friend and group chats.
    pub async fn recent(&self, rooms: bool) -> Result<(Vec<v1::Event>, i64), Fault> {
        // Read first: cursors commit in order, so the later snapshot holds
        // every event up to it.
        let latest = self.latest().await?;
        let rows: Vec<Row> = sqlx::query_as(RECENT)
            .bind(RECENT_LIMIT)
            .bind(PENDING_LIMIT)
            .bind(rooms)
            .fetch_all(&self.pool)
            .await?;
        let through = rows.last().map_or(latest, |last| latest.max(last.0));
        Ok((self.shown_now(rows).await?, through))
    }

    /// Up to 100 events for a device with a cursor greater than `after`, in
    /// cursor order, and the cursor to continue from. That cursor also
    /// passes hidden events, so it can move on without any event returned;
    /// it equals `after` only when nothing newer is stored. `rooms` is as in
    /// [`Events::recent`].
    pub async fn visible(&self, after: i64, rooms: bool) -> Result<(Vec<v1::Event>, i64), Fault> {
        // Read first, as in `recent`.
        let latest = self.latest().await?;
        if latest <= after {
            return Ok((Vec::new(), after));
        }
        let rows: Vec<Row> = sqlx::query_as(VISIBLE)
            .bind(after)
            .bind(PAGE_LIMIT)
            .bind(rooms)
            .fetch_all(&self.pool)
            .await?;
        let through = match rows.last() {
            // More may follow a full page.
            Some(last) if rows.len() == PAGE_LIMIT as usize => last.0,
            Some(last) => latest.max(last.0),
            None => latest,
        };
        Ok((self.shown_now(rows).await?, through))
    }

    /// Up to 40 visible events of session `session_id` beyond the exclusive
    /// `bound`, the ones closest to it, oldest first, and whether the
    /// session has more of them in that direction. `Invalid` for a session
    /// ID or bound out of range or a session that does not exist or that
    /// only a channel uses.
    pub async fn history(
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
        if rows.is_empty() && !self.shows(session_id).await? {
            return Err(Fault::Invalid);
        }
        let more = rows.len() > HISTORY_LIMIT as usize;
        rows.truncate(HISTORY_LIMIT as usize);
        if let Bound::Before(_) = bound {
            rows.reverse();
        }
        Ok((self.shown_now(rows).await?, more))
    }

    /// The events `rows` for a device, posts as they are by now.
    async fn shown_now(&self, rows: Vec<Row>) -> Result<Vec<v1::Event>, Fault> {
        let mut events: Vec<v1::Event> = rows.into_iter().map(event).collect();
        posts::revise(&self.pool, &mut events).await?;
        chat_reactions::revise(&self.pool, &mut events).await?;
        Ok(events)
    }

    /// Whether session `session_id` exists and devices may see it: not one
    /// that only a channel uses.
    pub async fn shows(&self, session_id: i64) -> Result<bool, Fault> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS ( \
                 SELECT 1 FROM croffle.chat_sessions WHERE id = $1 AND NOT channel_only \
             )",
        )
        .bind(session_id)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Whether `cursor` is an AI action of session `session_id` that devices
    /// may see: an `ai_tool` or `approval_requested` event.
    pub async fn shows_action(&self, session_id: i64, cursor: i64) -> Result<bool, Fault> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS ( \
                 SELECT 1 FROM croffle.events e \
                 JOIN croffle.sessions s ON s.id = e.session_id AND NOT s.channel_only \
                 WHERE e.cursor = $1 AND e.session_id = $2 \
                     AND e.kind IN ('ai_tool', 'approval_requested') \
             )",
        )
        .bind(cursor)
        .bind(session_id)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Cursor of the newest committed event, also of a room, or 0 when the log
    /// is empty.
    pub async fn latest(&self) -> Result<i64, Fault> {
        Ok(
            sqlx::query_scalar("SELECT COALESCE(max(cursor), 0) FROM croffle.chat_events")
                .fetch_one(&self.pool)
                .await?,
        )
    }

    /// Wakes subscribers. Call after committing a transaction that used
    /// [`append_in`]. The signal carries no data.
    pub fn notify(&self) {
        self.wake();
        self.changes.committed();
    }

    /// As [`Events::notify`], when all that was committed is an event of
    /// `kind` and what it tells: only what depends on that is read again.
    pub fn notify_of(&self, kind: &str) {
        self.wake();
        self.changes.event(kind);
    }

    /// A streaming log append needs no resource refresh: the subscription
    /// already carries its delta. Never use this for resource mutations.
    pub fn wake(&self) {
        // An error only means nobody is subscribed, so nobody needs waking.
        self.wake.send(()).ok();
    }

    /// Shows `image`, which the AI got from its action in session `session`,
    /// on the pages connected to that chat. `cursor` is the action's
    /// committed `ai_tool` or `approval_requested` event; `browser` tells a
    /// browser from a computer. Never waits, stores nothing, and does no
    /// work while no page is connected.
    pub fn screenshot(&self, session: i64, cursor: i64, browser: bool, image: &Image) {
        if self.shots.receiver_count() == 0 {
            return;
        }
        if let Some(shot) = Shot::new(session, cursor, browser, image) {
            // An error only means the last page has just left.
            self.shots.send(shot).ok();
        }
    }

    /// Receiver of the pictures of every session from now on. Its reader
    /// checks what a device may see.
    pub fn screenshots(&self) -> broadcast::Receiver<Shot> {
        self.shots.subscribe()
    }

    /// The [`Companion`] of type `T` that every clone of this handle shares,
    /// made from the handle's [`Changes`] the first time it is asked for.
    pub fn companion<T: Companion + Clone>(&self, make: impl FnOnce(&Changes) -> T) -> T {
        let mut companions = self
            .companions
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for companion in &*companions {
            let companion: &(dyn Any + Send + Sync) = &**companion;
            if let Some(found) = companion.downcast_ref::<T>() {
                return found.clone();
            }
        }
        let made = make(&self.changes);
        companions.push(Arc::new(made.clone()));
        made
    }

    /// Tells every [`Companion`] that what the vault had allowed ended.
    pub fn vault_closed(&self) {
        let companions = self
            .companions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        for companion in companions {
            companion.vault_closed();
        }
    }

    /// Receiver woken after appends on this engine instance. Events from
    /// other instances arrive without a wake, so consumers also poll.
    pub fn subscribe(&self) -> broadcast::Receiver<()> {
        self.wake.subscribe()
    }
}

/// Serialize every allocation of an event cursor until commit.
pub async fn lock(tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(WRITE_LOCK)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Announce a batch of new notes, each with only its database ID as text.
pub async fn imported_notes(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    bot: i64,
    ids: &[i64],
) -> Result<(), Fault> {
    if ids.is_empty() {
        return Ok(());
    }
    lock(tx).await?;
    sqlx::query(
        "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
         SELECT $1, $2, $3, 0, 0, id::text FROM unnest($4::bigint[]) WITH ORDINALITY AS d(id, n) \
         ORDER BY n",
    )
    .bind(device)
    .bind(DOCUMENT_CHANGED)
    .bind(bot)
    .bind(ids)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The event that tells devices to read `GET /api/schedules` again: everything
/// but its kind empty, so it shows in no chat and names no schedule.
pub fn schedules_changed() -> v1::Event {
    v1::Event {
        kind: "schedules_changed".to_owned(),
        ..v1::Event::default()
    }
}

/// Appends `event` on behalf of device `actor_id` inside `tx`, so it commits
/// atomically with the caller's other writes. The caller's `cursor`,
/// `actor_id`, and `created_at_ms` are replaced: the time is the database
/// clock at the insert, never the caller's. Takes the log's write lock until
/// `tx` ends: take other locks first, keep the rest of `tx` short, and call
/// [`Events::notify`] after commit. Credential-shaped text is `Invalid`. An
/// event with an `image_count` or `file_count` gets exactly that many images
/// and files inside `tx` (see `images.rs` and `files.rs`), and one with a
/// `reply_to` names a message that shows in its session (see
/// `chat/quote.rs`), which the caller checked. For `ask_resolved` only, the
/// caller's `image_count` is an internal storage count, at most six: the wire
/// field is cleared before validation and return. Its JSON text names the
/// number of answer photos instead.
pub async fn append_in(
    tx: &mut Transaction<'_, Postgres>,
    actor_id: i64,
    mut event: v1::Event,
) -> Result<v1::Event, Fault> {
    guard::check(&event.text)?;
    let image_count = event.image_count;
    if event.kind == "ask_resolved" {
        if image_count as usize > croffle_proto::MAX_CHAT_IMAGES {
            return Err(Fault::Invalid);
        }
        event.image_count = 0;
    }
    event.actor_id = actor_id;
    // The real cursor and time are not known before the insert. The largest
    // ones have the longest encodings, so the check also bounds the stored
    // event's size.
    event.cursor = i64::MAX;
    event.created_at_ms = MAX_CREATED_AT_MS;
    let mut event = checked(event)?;
    lock(tx).await?;
    // `created_at_ms` takes the column default (migration 0027), the clock
    // at the insert.
    (event.cursor, event.created_at_ms) = sqlx::query_as::<_, (i64, i64)>(
        "INSERT INTO croffle.events \
             (actor_id, kind, bot_id, session_id, approval_id, text, image_count, call_id, \
              file_count, reply_to) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING cursor, created_at_ms",
    )
    .bind(event.actor_id)
    .bind(&event.kind)
    .bind(event.bot_id)
    .bind(event.session_id)
    .bind(event.approval_id)
    .bind(&event.text)
    .bind(image_count.cast_signed())
    .bind(event.call_id)
    .bind(event.file_count.cast_signed())
    .bind(event.reply_to)
    .fetch_one(&mut **tx)
    .await?;
    Ok(event)
}

/// The wire form of a stored event.
fn event(
    (
        cursor,
        actor_id,
        kind,
        bot_id,
        session_id,
        approval_id,
        text,
        created_at_ms,
        image_count,
        call_id,
        file_count,
        reply_to,
        room_seq,
        author,
        author_bot,
        post,
    ): Row,
) -> v1::Event {
    v1::Event {
        cursor,
        image_count: if kind == "ask_resolved" {
            0
        } else {
            image_count.cast_unsigned()
        },
        kind,
        bot_id,
        session_id,
        text,
        approval_id,
        actor_id,
        created_at_ms,
        call_id,
        file_count: file_count.cast_unsigned(),
        reply_to,
        post: post.map(|Json(post)| {
            Box::new(post.wire(room_seq, author.unwrap_or_default(), author_bot))
        }),
        chat_reactions: None,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answer_photos_keep_their_json_count_but_not_the_legacy_wire_count() {
        for count in 0..=croffle_proto::MAX_CHAT_IMAGES as i32 {
            let text = if count == 0 {
                r#"{"request_id":"card","status":"answered","title":"","summary":""}"#.to_owned()
            } else {
                format!(
                    r#"{{"request_id":"card","status":"answered","title":"","summary":"","image_count":{count}}}"#
                )
            };
            let stored = event((
                1,
                1,
                "ask_resolved".to_owned(),
                1,
                0,
                0,
                text.clone(),
                0,
                count,
                0,
                0,
                0,
                0,
                None,
                0,
                None,
            ));
            assert_eq!(stored.image_count, 0);
            assert_eq!(stored.text, text);
            assert_eq!(checked(stored.clone()), Ok(stored));
        }
    }
}
