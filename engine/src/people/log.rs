//! Friend and group chats in the chat log.
//!
//! The document of a room stays the truth: `local_rooms.timeline`, which the
//! ordering engine writes, and the copy of each participant in
//! `people_rooms.timeline`, each with the earlier messages of a long chat
//! beside it in `past` (`croffle.room_document` puts them together). This module copies its entries into the log, one
//! row each, numbered by their place in the document from 1 on. A row goes
//! into a chat that shows its room and has no bot (`session_records.room`):
//!
//! - one per participant, in their own workspace. The copy of a private
//!   exchange with a friend's bot that the bot's owner has is `channel_only`,
//!   so it is in no list, search or live stream of theirs;
//! - one of this engine, in the primary workspace, `channel_only` and marked
//!   `ordering`. It goes on when somebody leaves.
//!
//! [`project`] adds what comes after the last number, under the lock of the
//! copy's room row and in transactions of its own. So a crash, a repeat or two
//! callers at once lose and double nothing, and a gap cannot arise. Whoever
//! left has a document that no longer grows. Rooms of invitation codes have no
//! `local_version` and are never copied.
//!
//! Rows always name the exact bot, also where the document leaves out the
//! number of an only bot and `merge` writes it into old messages later.
//!
//! What changes a post names it by its number (`of_seq`). Deleting one marks its
//! row and those of its edits and reactions with the number of the deletion
//! (`deleted_by`) in the transaction that adds that, and all views leave them
//! out. A row whose document says already that it was deleted is never without
//! the mark. Nothing removes it.
//!
//! [`worker`] fills the chats of rooms from before this existed, compares every
//! copy with its document, and then turns on [`KEY`], which says that rooms may
//! be read from the log. Both are written either way, so turning it off
//! ([`set_in_log`]) loses nothing.

use std::collections::{BTreeMap, HashMap};
use std::convert::Infallible;
use std::time::Duration;

use croffle_proto::UNNUMBERED_BOT;
use croffle_proto::v1::RpcMethod;
use futures_util::{StreamExt, stream};
use sqlx::types::Json;
use sqlx::{Postgres, Transaction};
use tokio::sync::Semaphore;
use tokio::time;

use super::{Message, edits, files, policy, reads, transport};
use crate::accounts::{Accounts, Workspaces as _};
use crate::db::PgPool;
use crate::events::{self, Post};
use crate::http::AppState;
use crate::{Fault, settings};

pub use crate::events::posts::in_log;

/// Whether friend and group chats are read from the log: one setting for the
/// whole engine, in the control workspace. Absent means no, until [`worker`]
/// has verified every copy.
pub const KEY: &str = settings::ROOMS_IN_LOG;

/// Entries copied in one transaction, which holds the lock of the whole log.
const PAGE: i64 = 500;
/// Between two comparisons of all copies, and after one that did not succeed.
const VERIFY: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY: Duration = Duration::from_secs(10 * 60);
/// Accounts one delivery brings up to date at once.
const MAX_ACCOUNTS: usize = 4;
/// Deliveries of all rooms at once, so that a burst leaves database
/// connections to others. One that waited finds most of its work done.
static DELIVERING: Semaphore = Semaphore::const_new(4);

/// Whose copy of a room.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Replica {
    /// The participant's whose workspace it is.
    Member,
    /// This engine's own, which keeps the order.
    Ordering,
}

/// Statements on the document of a [`Replica`]; `$1` is the room.
struct Source {
    /// Holds the room until the transaction ends and returns the number of
    /// its last entry.
    lock: &'static str,
    /// The chat for the room, made on first use.
    open: &'static str,
    /// Title and end of the room for chat `$2`.
    follow: &'static str,
    /// Up to `$3` messages after number `$2`.
    read: &'static str,
    /// What was deleted after number `$2` and up to `$3`: the [`Deleted`] posts.
    deleted: &'static str,
}

macro_rules! follow {
    ($table:literal, $title:literal) => {
        concat!(
            "UPDATE croffle.session_records s SET title = ",
            $title,
            ", archived = s.archived OR r.status = 'closed', \
                 hidden = s.hidden AND r.status <> 'closed' \
             FROM croffle.",
            $table,
            " r WHERE r.id = $1 AND s.id = $2 AND (s.title <> ",
            $title,
            " OR (r.status = 'closed' AND NOT s.archived))"
        )
    };
}

macro_rules! read {
    ($table:literal) => {
        concat!(
            "SELECT m.n AS seq, m.msg AS message, r.sent_at[m.n] AS arrived, \
                 r.quotes->>(m.msg->>'id') AS quote \
             FROM croffle.",
            $table,
            " r CROSS JOIN LATERAL \
                 croffle.room_messages(r.timeline, r.past, r.past_count, $2) m \
             WHERE r.id = $1 ORDER BY m.n LIMIT $3"
        )
    };
}

/// The entries that go with each deletion: those of the post, which can be
/// several to several bots, and what changed it.
macro_rules! deleted {
    ($table:literal) => {
        concat!(
            "WITH m AS MATERIALIZED ( \
                 SELECT n, msg->>'id' AS id, msg->>'kind' AS kind, msg->>'of' AS of, \
                     msg->>'batch' AS batch \
                 FROM croffle.",
            $table,
            " r CROSS JOIN LATERAL jsonb_array_elements( \
                     croffle.room_document(r.timeline, r.past)->'messages') \
                     WITH ORDINALITY AS e (msg, n) \
                 WHERE r.id = $1 AND EXISTS (SELECT FROM \
                     croffle.room_messages(r.timeline, r.past, r.past_count, $2) c \
                     WHERE c.msg->>'kind' = 'delete') \
             ), d AS ( \
                 SELECT m.n AS by, m.of AS id, t.batch FROM m JOIN m t ON t.id = m.of \
                 WHERE m.kind = 'delete' AND m.n > $2 AND m.n <= $3 \
             ) SELECT m.n AS seq, d.by FROM m JOIN d ON m.id = d.id \
             UNION SELECT m.n, d.by FROM m JOIN d ON m.batch = d.batch \
             UNION SELECT m.n, d.by FROM m JOIN d ON m.of = d.id AND m.kind <> 'delete'"
        )
    };
}

impl Replica {
    /// The documents of a workspace.
    fn rooms(self) -> &'static str {
        match self {
            Self::Member => {
                "SELECT id FROM croffle.people_rooms WHERE local_version IS NOT NULL ORDER BY id"
            }
            Self::Ordering => "SELECT id FROM croffle.local_rooms ORDER BY id",
        }
    }

    fn source(self) -> Source {
        match self {
            Self::Member => Source {
                lock: "SELECT cardinality(sent_at)::bigint FROM croffle.people_rooms \
                       WHERE id = $1 AND local_version IS NOT NULL FOR UPDATE",
                open: "INSERT INTO croffle.session_records \
                           (is_primary, placed_by_hand, room, channel_only, title, folder_id, \
                            archived, created_at, history_end) \
                       SELECT false, true, r.id, r.direct_owner, \
                           CASE WHEN r.direct_owner OR r.timeline->>'direct' IS NULL THEN r.timeline->>'title' \
                                ELSE croffle.asked_title(croffle.room_document(r.timeline, r.past)) END, \
                           r.folder_id, r.status = 'closed', r.created_at, coalesce(( \
                               SELECT (m->>'joined_after')::bigint \
                               FROM jsonb_array_elements(r.timeline->'members') m \
                               WHERE m->>'id' = r.me), 0) \
                       FROM croffle.people_rooms r WHERE r.id = $1 RETURNING id",
                follow: follow!(
                    "people_rooms",
                    "CASE WHEN r.direct_owner OR r.timeline->>'direct' IS NULL THEN r.timeline->>'title' \
                          ELSE croffle.asked_title(croffle.room_document(r.timeline, r.past)) END"
                ),
                read: read!("people_rooms"),
                deleted: deleted!("people_rooms"),
            },
            Self::Ordering => Source {
                lock: "SELECT last_seq FROM croffle.local_rooms WHERE id = $1 FOR UPDATE",
                open: "INSERT INTO croffle.session_records \
                           (is_primary, room, ordering, channel_only, title, archived, created_at) \
                       SELECT false, r.id, true, true, r.timeline->>'title', \
                           r.status = 'closed', r.created_at \
                       FROM croffle.local_rooms r WHERE r.id = $1 RETURNING id",
                follow: follow!("local_rooms", "r.timeline->>'title'"),
                read: read!("local_rooms"),
                deleted: deleted!("local_rooms"),
            },
        }
    }

    /// Rooms of this workspace whose chat is missing, behind, or still open
    /// after the room has closed. Reads no document.
    fn behind(self) -> &'static str {
        macro_rules! behind {
            ($from:literal, $which:literal, $last:literal, $ordering:literal) => {
                concat!(
                    "SELECT r.id FROM croffle.",
                    $from,
                    " LEFT JOIN croffle.session_records s \
                         ON s.room = r.id AND s.deleted_at IS NULL AND s.ordering = ",
                    $ordering,
                    " WHERE ",
                    $which,
                    " AND (s.id IS NULL OR (r.status = 'closed' AND NOT s.archived) OR ",
                    $last,
                    " > coalesce((SELECT max(e.room_seq) FROM croffle.event_records e \
                                  WHERE e.session_id = s.id AND e.room_seq > 0), 0)) \
                      ORDER BY r.created_at DESC"
                )
            };
        }
        match self {
            Self::Member => behind!(
                "people_rooms r",
                "r.local_version IS NOT NULL",
                "cardinality(r.sent_at)",
                "false"
            ),
            Self::Ordering => behind!("local_rooms r", "true", "r.last_seq", "true"),
        }
    }
}

/// One message of a document with what is kept beside it.
#[derive(sqlx::FromRow)]
struct Entry {
    seq: i64,
    #[sqlx(json)]
    message: Message,
    /// Arrival on this engine; zero is unknown.
    arrived: i64,
    quote: Option<String>,
}

/// A row of the log for one entry.
#[derive(Debug, PartialEq, sqlx::FromRow)]
struct Record {
    room_seq: i64,
    kind: String,
    author: String,
    author_bot: i64,
    text: String,
    created_at_ms: i64,
    image_count: i32,
    file_count: i32,
    /// The number of the entry that deleted it, or zero.
    deleted_by: i64,
    #[sqlx(json)]
    post: Post,
}

/// By the number of each entry that was deleted, that of its deletion.
type Deleted = HashMap<i64, i64>;

/// What was deleted in `room` by an entry after number `after` and up to
/// `through`.
async fn deleted(
    tx: &mut Transaction<'_, Postgres>,
    copy: Replica,
    room: &str,
    (after, through): (i64, i64),
) -> Result<Deleted, Fault> {
    let deleted: Vec<(i64, i64)> = sqlx::query_as(copy.source().deleted)
        .bind(room)
        .bind(after)
        .bind(through)
        .fetch_all(&mut **tx)
        .await?;
    Ok(deleted.into_iter().collect())
}

impl Record {
    /// Whether this is what was stored for `entry`. The number of a bot can
    /// become known only when its owner comes back.
    fn holds(&self, mut entry: Self) -> bool {
        if self.author_bot == UNNUMBERED_BOT {
            entry.author_bot = UNNUMBERED_BOT;
        }
        if self.post.to_bot == Some(UNNUMBERED_BOT) && entry.post.to_bot.is_some() {
            entry.post.to_bot = Some(UNNUMBERED_BOT);
        }
        *self == entry
    }
}

/// The [`Seats`] there are cannot tell a bot that the document leaves out.
struct Outdated;

/// The author's and the asked bot of a message.
type Bots = (Option<i64>, Option<i64>);

/// Exact numbers for what a document leaves out. The directory has whoever took
/// part in an entry before any copy has the entry, but not long before: seats
/// read earlier than the entry may lack its author or have a former bot.
#[derive(Default)]
struct Seats {
    /// The number of the last entry that was there when these were read.
    through: i64,
    /// Of everybody who took part while this server did, with the number of
    /// entries before their present membership.
    bots: HashMap<String, (Vec<i64>, i64)>,
    /// Those that messages of the ordered document state, by post ID; read
    /// only where the owner has several or another by now.
    known: Option<HashMap<String, Bots>>,
}

impl Seats {
    /// For a copy that has entries up to number `through`. Never call it with
    /// a transaction open, which already has a connection.
    async fn load(control: &PgPool, room: &str, through: i64, learn: bool) -> Result<Self, Fault> {
        let bots: Vec<(String, Vec<i64>, i64)> = sqlx::query_as(
            "SELECT m.user_id, m.bot_ids, coalesce((person->>'joined_after')::bigint, 0) \
             FROM croffle.local_members m JOIN croffle.local_rooms r ON r.id = m.room \
             JOIN jsonb_array_elements(r.timeline->'members') person ON person->>'id' = m.user_id \
             WHERE m.room = $1",
        )
        .bind(room)
        .fetch_all(control)
        .await?;
        let known = if learn {
            Some(Self::learn(control, room).await?)
        } else {
            None
        };
        Ok(Self {
            through,
            bots: bots
                .into_iter()
                .map(|(user, bots, before)| (user, (bots, before)))
                .collect(),
            known,
        })
    }

    async fn learn(control: &PgPool, room: &str) -> Result<HashMap<String, Bots>, Fault> {
        let known: Vec<(String, Option<i64>, Option<i64>)> = sqlx::query_as(
            "SELECT m->>'id', (m->>'author_bot')::bigint, (m->>'target_bot')::bigint \
             FROM croffle.local_rooms r, \
                 jsonb_array_elements(croffle.room_document(r.timeline, r.past)->'messages') m \
             WHERE r.id = $1 AND (m ? 'author_bot' OR m ? 'target_bot')",
        )
        .bind(room)
        .fetch_all(control)
        .await?;
        Ok(known
            .into_iter()
            .map(|(id, author, target)| (id, (author, target)))
            .collect())
    }

    /// The bot of `owner` in entry `seq`: as `message` says, else their only one.
    fn exact(
        &self,
        (seq, message): (i64, &Message),
        owner: &str,
        stated: Option<i64>,
        known: impl Fn(&Bots) -> Option<i64>,
    ) -> Result<i64, Outdated> {
        if let Some(bot) = stated {
            return Ok(bot);
        }
        if seq > self.through {
            return Err(Outdated);
        }
        // Another bot may have been theirs before they left and came back.
        let seat = self.bots.get(owner).map(
            |(bots, before)| {
                if seq > *before { bots.as_slice() } else { &[] }
            },
        );
        match (seat, &self.known) {
            (Some([]), None) => Err(Outdated),
            (Some([bot]), _) => Ok(*bot),
            (Some([_, _, ..]), None) => Err(Outdated),
            (_, Some(ordered)) => Ok(ordered
                .get(&message.id)
                .and_then(known)
                .unwrap_or(UNNUMBERED_BOT)),
            (_, None) => Ok(UNNUMBERED_BOT),
        }
    }
}

impl Entry {
    fn record(self, seats: &Seats, deleted: &Deleted) -> Result<Record, Outdated> {
        let Self {
            seq,
            message,
            arrived,
            quote,
        } = self;
        let author_bot = if message.via_bot {
            seats.exact(
                (seq, &message),
                &message.author,
                message.author_bot,
                |known| known.0,
            )?
        } else {
            0
        };
        let to_bot = match &message.target {
            Some(owner) => {
                Some(seats.exact((seq, &message), owner, message.target_bot, |known| known.1)?)
            }
            None => None,
        };
        let kind = match message.kind.as_str() {
            policy::NOTE => "post_note",
            edits::EDIT => "post_edit",
            edits::DELETE => "post_delete",
            edits::REACT => "post_react",
            _ => "post",
        };
        let files = message.files.unwrap_or_default();
        let images = files.iter().filter(|file| file.image).count() as i32;
        Ok(Record {
            room_seq: seq,
            kind: kind.to_owned(),
            author: message.author,
            author_bot,
            text: message.text,
            created_at_ms: message.sent_at.unwrap_or(arrived),
            image_count: images,
            file_count: files.len() as i32 - images,
            deleted_by: deleted.get(&seq).copied().unwrap_or_default(),
            post: Post {
                id: message.id,
                step: message.kind,
                to: message.target,
                to_bot,
                answers: message.reply_to,
                quote: message.quote.or(quote),
                batch: message.batch,
                files,
                of: message.of,
                emoji: message.emoji,
                on: message.on,
                deleted: false,
            },
        })
    }
}

/// The number of the post that each of `records` changes, or zero.
async fn targets(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    records: &[Record],
) -> Result<Vec<i64>, Fault> {
    let named: Vec<&str> = records
        .iter()
        .filter_map(|r| r.post.of.as_deref())
        .collect();
    if named.is_empty() {
        return Ok(vec![0; records.len()]);
    }
    let stored: Vec<(String, i64)> = sqlx::query_as(
        "SELECT post->>'id', room_seq FROM croffle.event_records \
         WHERE session_id = $1 AND kind = 'post' AND post->>'id' = ANY ($2)",
    )
    .bind(session)
    .bind(named)
    .fetch_all(&mut **tx)
    .await?;
    let mut numbers: HashMap<&str, i64> =
        stored.iter().map(|(id, seq)| (id.as_str(), *seq)).collect();
    numbers.extend(records.iter().map(|r| (r.post.id.as_str(), r.room_seq)));
    records
        .iter()
        .map(|record| match record.post.of.as_deref() {
            Some(of) => numbers.get(of).copied().ok_or(Fault::Conflict),
            None => Ok(0),
        })
        .collect()
}

/// Takes the entries of `session` that `deleted` names away, but those of them
/// that already are.
async fn hide(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    deleted: &Deleted,
) -> Result<(), Fault> {
    if deleted.is_empty() {
        return Ok(());
    }
    let (entries, by): (Vec<i64>, Vec<i64>) = deleted.iter().unzip();
    sqlx::query(
        "UPDATE croffle.event_records e SET deleted_by = d.by \
         FROM unnest($2::bigint[], $3::bigint[]) AS d (seq, by) \
         WHERE e.session_id = $1 AND e.room_seq > 0 AND e.room_seq = d.seq \
             AND e.deleted_by = 0",
    )
    .bind(session)
    .bind(entries)
    .bind(by)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn append(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    records: &[Record],
) -> Result<(), Fault> {
    let targets = targets(tx, session, records).await?;
    let column = |of: fn(&Record) -> i64| records.iter().map(of).collect::<Vec<_>>();
    let texts = |of: fn(&Record) -> &str| records.iter().map(of).collect::<Vec<_>>();
    // Nobody's device, so that no entry carries the authority of one.
    sqlx::query("INSERT INTO croffle.actors (id) VALUES (0) ON CONFLICT DO NOTHING")
        .execute(&mut **tx)
        .await?;
    events::lock(tx).await?;
    sqlx::query(
        "INSERT INTO croffle.event_records (actor_id, bot_id, session_id, approval_id, \
             room_seq, kind, author, author_bot, text, created_at_ms, post, \
             image_count, file_count, of_seq, deleted_by) \
         SELECT 0, 0, $1, 0, seq, kind, author, author_bot, body, time_ms, post, images, files, \
             of_seq, deleted_by \
         FROM unnest($2::bigint[], $3::text[], $4::text[], $5::bigint[], $6::text[], \
                     $7::bigint[], $8::jsonb[], $9::integer[], $10::integer[], $11::bigint[], \
                     $12::bigint[]) \
             AS m (seq, kind, author, author_bot, body, time_ms, post, images, files, of_seq, \
                   deleted_by) \
         ORDER BY seq",
    )
    .bind(session)
    .bind(column(|r| r.room_seq))
    .bind(texts(|r| &r.kind))
    .bind(texts(|r| &r.author))
    .bind(column(|r| r.author_bot))
    .bind(texts(|r| &r.text))
    .bind(column(|r| r.created_at_ms))
    .bind(records.iter().map(|r| Json(&r.post)).collect::<Vec<_>>())
    .bind(records.iter().map(|r| r.image_count).collect::<Vec<_>>())
    .bind(records.iter().map(|r| r.file_count).collect::<Vec<_>>())
    .bind(targets)
    .bind(column(|r| r.deleted_by))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// What one transaction of [`fill`] did.
enum Step {
    /// No such room here.
    Nothing,
    /// The seats are not enough for the entries, of which this is the last.
    Outdated(i64),
    /// The chat, whether it changed, and whether entries are left.
    Filled {
        session: i64,
        changed: bool,
        more: bool,
    },
}

async fn fill(
    tx: &mut Transaction<'_, Postgres>,
    copy: Replica,
    room: &str,
    seats: &Seats,
) -> Result<Step, Fault> {
    let source = copy.source();
    let Some(last): Option<i64> = sqlx::query_scalar(source.lock)
        .bind(room)
        .fetch_optional(&mut **tx)
        .await?
    else {
        return Ok(Step::Nothing);
    };
    let known: Option<(i64, i64)> = sqlx::query_as(
        "SELECT s.id, coalesce((SELECT max(e.room_seq) FROM croffle.event_records e \
                                WHERE e.session_id = s.id AND e.room_seq > 0), 0) \
         FROM croffle.session_records s \
         WHERE s.room = $1 AND s.ordering = $2 AND s.deleted_at IS NULL",
    )
    .bind(room)
    .bind(copy == Replica::Ordering)
    .fetch_optional(&mut **tx)
    .await?;
    let (session, stored, mut changed) = match known {
        Some((session, stored)) => {
            let followed = sqlx::query(source.follow)
                .bind(room)
                .bind(session)
                .execute(&mut **tx)
                .await?;
            (session, stored, followed.rows_affected() > 0)
        }
        None => {
            let session: i64 = sqlx::query_scalar(source.open)
                .bind(room)
                .fetch_one(&mut **tx)
                .await?;
            // Nobody knows when an already closed room was closed.
            sqlx::query("UPDATE croffle.session_records SET archived_at_ms = NULL WHERE id = $1")
                .bind(session)
                .execute(&mut **tx)
                .await?;
            (session, 0, true)
        }
    };
    if stored < last {
        let entries: Vec<Entry> = sqlx::query_as(source.read)
            .bind(room)
            .bind(stored)
            .bind(PAGE)
            .fetch_all(&mut **tx)
            .await?;
        // Later pages can delete what is on this one.
        let more = stored + PAGE < last;
        let deletes = |entry: &Entry| entry.message.kind == edits::DELETE;
        let gone = if more || entries.iter().any(deletes) {
            deleted(tx, copy, room, (stored, last)).await?
        } else {
            Deleted::new()
        };
        let records: Result<Vec<Record>, Outdated> = entries
            .into_iter()
            .map(|entry| entry.record(seats, &gone))
            .collect();
        let Ok(records) = records else {
            return Ok(Step::Outdated(last));
        };
        append(tx, session, &records).await?;
        hide(tx, session, &gone).await?;
        if copy == Replica::Member {
            reads::carry(tx, room, session).await?;
        }
        changed = true;
    }
    Ok(Step::Filled {
        session,
        changed,
        more: stored + PAGE < last,
    })
}

/// Brings one copy up to its document and returns whether anything was
/// missing.
async fn project(
    pool: &PgPool,
    control: &PgPool,
    copy: Replica,
    room: &str,
) -> Result<bool, Fault> {
    let mut seats = Seats::default();
    let mut any = false;
    loop {
        let mut tx = pool.begin().await?;
        match fill(&mut tx, copy, room, &seats).await? {
            Step::Nothing => return Ok(any),
            Step::Outdated(last) => {
                tx.rollback().await?;
                let learn = seats.known.is_some() || seats.through >= last;
                seats = Seats::load(control, room, last, learn).await?;
            }
            Step::Filled { changed, more, .. } => {
                tx.commit().await?;
                any |= changed;
                if !more {
                    return Ok(any);
                }
            }
        }
    }
}

/// Copies what the account's document of `room` has more than its log, and
/// wakes its pages. A failure is no failure of the document: it is logged, and
/// [`catch_up`] repeats it.
pub(super) async fn follow(state: &AppState, room: &str) {
    let control = state.accounts.control();
    match project(&state.pool, control, Replica::Member, room).await {
        Ok(true) => {
            state.events.wake();
            // What is missing then is copied when it comes or is opened.
            if let Err(fault) = files::share(&state.pool, control, room).await {
                tracing::warn!(
                    people.fault = fault.code(),
                    "files of a room were not copied"
                );
            }
        }
        Ok(false) => {}
        Err(fault) => tracing::warn!(
            people.fault = fault.code(),
            people.room = room,
            "a room was not copied to the log"
        ),
    }
}

/// Copies whatever an earlier call left behind, also after a restart, and the
/// history of rooms from before the log had them.
pub(super) async fn catch_up(state: &AppState) -> Result<(), Fault> {
    for room in behind(&state.pool, Replica::Member).await? {
        follow(state, &room).await;
    }
    if state.accounts.is_primary() {
        for room in behind(&state.pool, Replica::Ordering).await? {
            order(&state.accounts, &room).await;
        }
    }
    Ok(())
}

async fn behind(pool: &PgPool, copy: Replica) -> Result<Vec<String>, Fault> {
    Ok(sqlx::query_scalar(copy.behind()).fetch_all(pool).await?)
}

async fn order(accounts: &Accounts, room: &str) {
    let control = accounts.control();
    if let Err(fault) = project(control, control, Replica::Ordering, room).await {
        tracing::warn!(
            people.fault = fault.code(),
            people.room = room,
            "the order of a room was not copied to the log"
        );
    }
}

/// Call after committing a change of `room` in the directory, whoever caused
/// it: brings every participant here up to date and wakes their pages, without
/// waiting for the pass of each account every two seconds. Returns at once.
pub(crate) fn deliver(accounts: &Accounts, room: &str) {
    let (accounts, room) = (accounts.clone(), room.to_owned());
    tokio::spawn(async move {
        let Ok(_permit) = DELIVERING.acquire().await else {
            return;
        };
        order(&accounts, &room).await;
        let due: Result<Vec<String>, sqlx::Error> = sqlx::query_scalar(
            "SELECT m.user_id FROM croffle.local_members m JOIN croffle.users u ON u.id = m.user_id \
             WHERE m.room = $1 AND m.delivered < m.version AND NOT u.suspended",
        )
        .bind(&room)
        .fetch_all(accounts.control())
        .await;
        // Failed or not, the pass of each account finds what is left.
        stream::iter(due.unwrap_or_default())
            .for_each_concurrent(MAX_ACCOUNTS, |user| {
                let state = accounts.opened(&user);
                async move {
                    let Some(state) = state else { return };
                    if let Err(fault) = transport::refresh(&state).await {
                        tracing::warn!(people.fault = fault.code(), "shared room delivery failed");
                    }
                }
            })
            .await;
    });
}

/// Since when they are, in Unix milliseconds, if they are.
pub(crate) async fn in_log_since(control: &PgPool) -> Result<Option<i64>, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT floor(extract(epoch FROM updated_at) * 1000)::bigint \
         FROM croffle.settings WHERE key = $1 AND value = 'true'",
    )
    .bind(KEY)
    .fetch_optional(control)
    .await?)
}

/// The operator turns reading from the log on or, for good, off: the engine
/// never turns it on again by itself. `Invalid` for another pool than that of
/// the primary workspace, where nobody would look.
pub async fn set_in_log(control: &PgPool, on: bool) -> Result<(), Fault> {
    if control.member_id().is_some() {
        return Err(Fault::Invalid);
    }
    let mut tx = control.begin().await?;
    // Nobody's device tells the operator's choice from the engine's.
    sqlx::query("INSERT INTO croffle.actors (id) VALUES (0) ON CONFLICT DO NOTHING")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO croffle.settings (key, value, updated_by) VALUES ($1, $2, 0) \
         ON CONFLICT (workspace_id, key) DO UPDATE \
         SET value = excluded.value, updated_by = excluded.updated_by, updated_at = now()",
    )
    .bind(KEY)
    .bind(Json(on))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The switch and the copies as they are, for the operator. A room counts as
/// copied or verified when all of its copies are.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Survey {
    pub in_log: bool,
    /// Whether the operator set it, not the engine.
    pub by_operator: bool,
    pub rooms: usize,
    pub copied: usize,
    pub verified: usize,
    /// Rooms with a copy that says something else than its document.
    pub differing: Vec<String>,
}

/// Compares every copy as [`settle`] does and changes nothing.
pub async fn survey(control: &PgPool) -> Result<Survey, Fault> {
    let mut rooms: BTreeMap<String, Compared> = BTreeMap::new();
    let members = workspaces(control).await?;
    let copies = members
        .iter()
        .map(|(_, pool)| (pool, Replica::Member))
        .chain([(control, Replica::Ordering)]);
    for (pool, copy) in copies {
        let ids: Vec<String> = sqlx::query_scalar(copy.rooms()).fetch_all(pool).await?;
        for room in ids {
            let found = compare(pool, control, copy, &room).await?;
            let worst = rooms.entry(room).or_insert(Compared::Same);
            *worst = found.max(*worst);
        }
    }
    let set: Option<(bool, bool)> = sqlx::query_as(
        "SELECT value = 'true', updated_by IS NOT NULL FROM croffle.settings WHERE key = $1",
    )
    .bind(KEY)
    .fetch_optional(control)
    .await?;
    let (in_log, by_operator) = set.unwrap_or_default();
    let count = |least: Compared| rooms.values().filter(|found| **found == least).count();
    let verified = count(Compared::Same);
    Ok(Survey {
        in_log,
        by_operator,
        rooms: rooms.len(),
        copied: rooms.len() - count(Compared::Behind),
        verified,
        differing: rooms
            .into_iter()
            .filter(|(_, found)| *found == Compared::Different)
            .map(|(room, _)| room)
            .collect(),
    })
}

/// Holds a copy of `room` until the transaction ends, with seats that tell
/// every bot in it. Nothing for a room that is not here.
async fn hold(
    pool: &PgPool,
    control: &PgPool,
    copy: Replica,
    room: &str,
) -> Result<Option<(Transaction<'static, Postgres>, Seats)>, Fault> {
    let mut seats = Seats::default();
    loop {
        let mut tx = pool.begin().await?;
        let last: Option<i64> = sqlx::query_scalar(copy.source().lock)
            .bind(room)
            .fetch_optional(&mut *tx)
            .await?;
        match last {
            None => return Ok(None),
            Some(last) if last <= seats.through => return Ok(Some((tx, seats))),
            Some(last) => {
                tx.rollback().await?;
                seats = Seats::load(control, room, last, true).await?;
            }
        }
    }
}

/// How a copy stands to its document, the worst last.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Compared {
    Same,
    /// It lacks the latest entries, or all.
    Behind,
    Different,
}

async fn compare(
    pool: &PgPool,
    control: &PgPool,
    copy: Replica,
    room: &str,
) -> Result<Compared, Fault> {
    // Dropped without a commit: it only holds the room.
    let Some((mut tx, seats)) = hold(pool, control, copy, room).await? else {
        return Ok(Compared::Behind);
    };
    let session: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM croffle.session_records \
         WHERE room = $1 AND ordering = $2 AND deleted_at IS NULL",
    )
    .bind(room)
    .bind(copy == Replica::Ordering)
    .fetch_optional(&mut *tx)
    .await?;
    match session {
        Some(session) => matches(&mut tx, copy, room, session, &seats).await,
        None => Ok(Compared::Behind),
    }
}

/// The workspace of every account, also of suspended ones, by account.
async fn workspaces(control: &PgPool) -> Result<Vec<(String, PgPool)>, Fault> {
    let users: Vec<(String, bool)> = sqlx::query_as(
        "SELECT id, is_primary FROM croffle.users WHERE provisioned AND workspace_imported ORDER BY id",
    )
    .fetch_all(control)
    .await?;
    Ok(users
        .into_iter()
        .map(|(user, primary)| {
            // The original account keeps its workspace when it is not the owner.
            let pool = if primary {
                control.clone()
            } else {
                control.workspace(&user)
            };
            (user, pool)
        })
        .collect())
}

/// [`Compared::Same`] when the chat holds exactly the entries of the document:
/// every number once, and with it ID, author, bots, step, target, text and time,
/// and what was deleted by which.
async fn matches(
    tx: &mut Transaction<'_, Postgres>,
    copy: Replica,
    room: &str,
    session: i64,
    seats: &Seats,
) -> Result<Compared, Fault> {
    // From the table: the views leave out what was deleted.
    let last: i64 = sqlx::query_scalar(
        "SELECT coalesce(max(room_seq), 0) FROM croffle.event_records \
         WHERE session_id = $1 AND room_seq > 0",
    )
    .bind(session)
    .fetch_one(&mut **tx)
    .await?;
    let deleted = deleted(tx, copy, room, (0, i64::MAX)).await?;
    let mut after = 0;
    loop {
        let entries: Vec<Entry> = sqlx::query_as(copy.source().read)
            .bind(room)
            .bind(after)
            .bind(PAGE)
            .fetch_all(&mut **tx)
            .await?;
        let stored: Vec<Record> = sqlx::query_as(
            "SELECT room_seq, kind, author, author_bot, text, created_at_ms, post, \
                 image_count, file_count, deleted_by \
             FROM croffle.event_records WHERE session_id = $1 AND room_seq > $2 \
             ORDER BY room_seq LIMIT $3",
        )
        .bind(session)
        .bind(after)
        .bind(PAGE)
        .fetch_all(&mut **tx)
        .await?;
        let wanted = entries.len();
        if wanted < stored.len()
            || !entries.into_iter().zip(&stored).all(|(entry, stored)| {
                entry.record(seats, &deleted).is_ok_and(|mut entry| {
                    // By an entry that this copy still lacks.
                    if stored.deleted_by == 0 && entry.deleted_by > last {
                        entry.deleted_by = 0;
                    }
                    stored.holds(entry)
                })
            })
        {
            return Ok(Compared::Different);
        }
        if stored.len() < wanted {
            return Ok(Compared::Behind);
        }
        match stored.last() {
            Some(last) if stored.len() == PAGE as usize => after = last.room_seq,
            _ => return Ok(Compared::Same),
        }
    }
}

/// Fills one copy and compares it. A chat that differs is marked deleted, as
/// the log deletes nothing, and a new one is filled.
async fn verify(pool: &PgPool, control: &PgPool, copy: Replica, room: &str) -> Result<bool, Fault> {
    project(pool, control, copy, room).await?;
    // No entry arrives between the two readings, so a copy that merely lags is
    // no difference. One that came since the copy above is added now.
    let Some((mut tx, seats)) = hold(pool, control, copy, room).await? else {
        return Ok(true);
    };
    let session = loop {
        match fill(&mut tx, copy, room, &seats).await? {
            Step::Nothing => return Ok(true),
            // Impossible with all the numbers there are.
            Step::Outdated(_) => return Err(Fault::Conflict),
            Step::Filled { more: true, .. } => {}
            Step::Filled { session, .. } => break session,
        }
    };
    if matches(&mut tx, copy, room, session, &seats).await? == Compared::Same {
        tx.commit().await?;
        if copy == Replica::Member {
            files::share(pool, control, room).await?;
        }
        return Ok(true);
    }
    sqlx::query(
        "UPDATE croffle.session_records SET deleted_at = now(), folder_id = NULL WHERE id = $1",
    )
    .bind(session)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    tracing::error!(
        people.room = room,
        "a room in the log differs from its document"
    );
    project(pool, control, copy, room).await?;
    Ok(false)
}

/// Copies and compares every room of every account, also of suspended ones,
/// and the engine's own copies. When all agree, turns on [`KEY`] unless it is
/// set; a difference turns it off until a later pass finds none. Returns
/// whether all agreed.
pub async fn settle(state: &AppState) -> Result<bool, Fault> {
    let accounts = &state.accounts;
    let control = accounts.control();
    let users = workspaces(control).await?;
    let mut agree = true;
    for (user, pool) in &users {
        agree &= settle_all(pool, control, Replica::Member).await?;
        reads::adopt(pool, control, user).await?;
        if let Some(open) = accounts.opened(user) {
            open.events.wake();
        }
    }
    agree &= settle_all(control, control, Replica::Ordering).await?;
    let statement = if agree {
        "INSERT INTO croffle.settings (key, value) VALUES ($1, 'true') \
         ON CONFLICT (workspace_id, key) DO NOTHING"
    } else {
        "DELETE FROM croffle.settings WHERE key = $1 AND value = 'true'"
    };
    let switched = sqlx::query(statement).bind(KEY).execute(control).await?;
    if switched.rows_affected() > 0 {
        tracing::info!(people.in_log = agree, "where rooms are read from changed");
        for (user, _) in &users {
            accounts.changed(user, RpcMethod::ChatTreeGet);
            accounts.changed(user, RpcMethod::PeopleGet);
        }
    }
    Ok(agree)
}

async fn settle_all(pool: &PgPool, control: &PgPool, copy: Replica) -> Result<bool, Fault> {
    let rooms: Vec<String> = sqlx::query_scalar(copy.rooms()).fetch_all(pool).await?;
    let mut agree = true;
    for room in rooms {
        agree &= verify(pool, control, copy, &room).await?;
    }
    Ok(agree)
}

/// Runs [`settle`] at startup and once a day, for as long as the engine runs.
pub async fn worker(state: &AppState) -> Infallible {
    loop {
        let wait = match settle(state).await {
            Ok(true) => VERIFY,
            Ok(false) => RETRY,
            Err(fault) => {
                tracing::warn!(people.fault = fault.code(), "rooms were not verified");
                RETRY
            }
        };
        time::sleep(wait).await;
    }
}
