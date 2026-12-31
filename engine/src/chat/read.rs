//! What the account has seen of its chats and shared rooms, reported by the
//! device that shows them with typed RPC read marks.
//!
//! One mark per chat and room only moves forward, never past what exists.
//! Each move that covers something unread appends one `chat_read` event, so
//! the account's other devices clear their unread counts too. The event
//! belongs to no chat (`session_id` 0): reading is no activity in a chat and
//! never part of its history or of what an AI sees. The Inbox keeps its own
//! marks (see [`crate::inbox`]).
//!
//! A room has a chat in the log as well. Whichever of the two a page reports,
//! both marks move, each with its event, so that nothing is unread again when
//! rooms are read from the other form. The people in the room then learn how
//! far this one has read ([`crate::people`]).

use croffle_proto::v1;
use sqlx::{Postgres, Transaction};

use super::posts;
use crate::auth::Kind;
use crate::http::AppState;
use crate::people::{self, log, reads};
use crate::{Fault, events};

/// Largest number a JavaScript client holds exactly.
const MAX_NUMBER: i64 = (1 << 53) - 1;

/// Cursor of the newest message in chat `s` after its present mark `r` and up
/// to `$upto` that was there to be read, if any. In a chat with friends (`p`)
/// that is no post of the person themselves and none from before they joined.
macro_rules! newest {
    ($upto:literal) => {
        concat!(
            "(SELECT e.cursor FROM croffle.chat_events e \
              WHERE e.session_id = s.id AND e.cursor > coalesce(r.cursor, 0) AND e.cursor <= ",
            $upto,
            " AND (e.kind IN ('user', 'assistant', 'assistant_images') OR (",
            posts::shown!("e"),
            " AND e.room_seq > s.history_end AND (e.author <> p.me OR e.author_bot <> 0))) \
              ORDER BY e.cursor DESC LIMIT 1)"
        )
    };
}

/// A [`Reach`] for chat `$1` seen up to cursor `$2`. No row for a chat no
/// device sees.
const CHAT: &str = concat!(
    "SELECT s.id AS chat, least($2, (SELECT max(cursor) FROM croffle.chat_events)) AS cursor, ",
    newest!("$2"),
    " AS newest, s.room, seen.seq, coalesce(seen.seq > coalesce(c.count, 0), false) AS counted \
     FROM croffle.chat_sessions s \
     LEFT JOIN croffle.chat_reads r ON r.session_id = s.id \
     LEFT JOIN croffle.people_rooms p ON p.id = s.room \
     LEFT JOIN croffle.room_reads c ON c.room = s.room \
     LEFT JOIN LATERAL ( \
         SELECT e.room_seq AS seq FROM croffle.chat_events e \
         WHERE e.session_id = s.id AND e.cursor <= $2 AND e.room_seq > 0 \
         ORDER BY e.cursor DESC LIMIT 1 \
     ) seen ON s.room IS NOT NULL \
     WHERE s.id = $1 AND NOT s.channel_only"
);

/// A [`Reach`] for room `$1` with `$2` messages seen. No row for a room its
/// owner does not see: the copy that only a bot answers from is none.
const ROOM: &str = concat!(
    "SELECT s.id AS chat, entry.cursor, ",
    newest!("entry.cursor"),
    " AS newest, p.id AS room, seen.seq, seen.seq > coalesce(c.count, 0) AS counted \
     FROM croffle.people_rooms p \
     LEFT JOIN croffle.room_reads c ON c.room = p.id \
     CROSS JOIN LATERAL ( \
         SELECT least($2::bigint, jsonb_array_length(p.timeline->'messages')) AS seq \
     ) seen \
     LEFT JOIN croffle.chat_sessions s ON s.room = p.id AND NOT s.channel_only \
     LEFT JOIN LATERAL ( \
         SELECT e.cursor FROM croffle.chat_events e \
         WHERE e.session_id = s.id AND e.room_seq > 0 AND e.room_seq <= $2 \
         ORDER BY e.room_seq DESC LIMIT 1 \
     ) entry ON true \
     LEFT JOIN croffle.chat_reads r ON r.session_id = s.id \
     WHERE p.id = $1 AND NOT p.direct_owner"
);

/// How far a report goes. A room has two marks, the number of its messages for
/// when it is read from the document and that of its chat, and both move.
#[derive(sqlx::FromRow)]
struct Reach {
    /// Absent for a room that is not in the log.
    chat: Option<i64>,
    /// The mark the chat gets.
    cursor: Option<i64>,
    /// The newest message it covers that was not read before.
    newest: Option<i64>,
    room: Option<String>,
    /// The last entry of the room up to there.
    seq: Option<i64>,
    /// Whether that is after the present mark of the room.
    counted: bool,
}

/// A checked read mark: exactly one of a chat or a room.
enum Seen {
    Chat(SeenChat),
    Room(SeenRoom),
}

struct SeenChat {
    chat: i64,
    cursor: i64,
}

struct SeenRoom {
    room: String,
    count: i64,
}

/// Typed read marks share the monotone write and event transaction.
/// Future positions are refused: retrying an accepted mark must never mark
/// messages that arrived after that mark.
pub(crate) async fn rpc(state: &AppState, device: i64, mark: v1::RpcMarkRead) -> Result<(), Fault> {
    state.auth.check(device, Kind::Device).await?;
    let seen = match mark {
        v1::RpcMarkRead {
            chat,
            cursor,
            room,
            count,
        } if chat > 0 && cursor > 0 && room.is_empty() && count == 0 => {
            if chat > MAX_NUMBER || cursor > MAX_NUMBER {
                return Err(Fault::Invalid);
            }
            if cursor > state.events.latest().await? {
                return Err(Fault::Conflict);
            }
            Seen::Chat(SeenChat { chat, cursor })
        }
        v1::RpcMarkRead {
            chat: 0,
            cursor: 0,
            room,
            count,
        } if !room.is_empty() && count > 0 => {
            if !people::valid_id(&room) || count > MAX_NUMBER {
                return Err(Fault::Invalid);
            }
            let messages: Option<i64> = sqlx::query_scalar(
                "SELECT jsonb_array_length(timeline->'messages')::bigint \
                 FROM croffle.people_rooms WHERE id = $1 AND NOT direct_owner",
            )
            .bind(&room)
            .fetch_optional(&state.pool)
            .await?;
            if count > messages.ok_or(Fault::Invalid)? {
                return Err(Fault::Conflict);
            }
            Seen::Room(SeenRoom { room, count })
        }
        _ => return Err(Fault::Invalid),
    };
    record(state, device, seen).await
}

async fn record(state: &AppState, device: i64, seen: Seen) -> Result<(), Fault> {
    let pool = &state.pool;
    let shared = matches!(&seen, Seen::Room(_));
    let query = match seen {
        Seen::Chat(SeenChat { chat, cursor }) => sqlx::query_as(CHAT).bind(chat).bind(cursor),
        Seen::Room(SeenRoom { room, count }) => sqlx::query_as(ROOM).bind(room).bind(count),
    };
    let reach: Reach = query.fetch_optional(pool).await?.ok_or(Fault::Invalid)?;
    let in_log = reach.room.is_some() && log::in_log(state.accounts.control()).await?;
    // A page that reads rooms from the document knows no chat for one.
    if reach.room.is_some() && !shared && !in_log {
        return Err(Fault::Invalid);
    }
    // Most reports repeat what is known, so look before taking any lock.
    if reach.newest.is_some() || reach.counted {
        state.auth.check(device, Kind::Device).await?;
        let mut tx = pool.begin().await?;
        // Holding the marks until commit keeps their events in the order they
        // moved.
        for text in advance(&mut tx, &reach).await? {
            let event = v1::Event {
                kind: "chat_read".to_owned(),
                text,
                ..v1::Event::default()
            };
            events::append_in(&mut tx, device, event).await?;
        }
        tx.commit().await?;
        state.events.notify();
    }
    if let (true, Some(room), Some(seq)) = (in_log, &reach.room, reach.seq) {
        reads::share(state, room, seq).await?;
    }
    Ok(())
}

/// Moves the marks of `reach` unless another device was faster, and returns
/// the texts of the events that tell of it.
async fn advance(tx: &mut Transaction<'_, Postgres>, reach: &Reach) -> Result<Vec<String>, Fault> {
    let mut told = Vec::new();
    if let (Some(chat), Some(cursor)) = (reach.chat, reach.cursor) {
        let moved = sqlx::query(
            "INSERT INTO croffle.chat_reads AS r (session_id, cursor) VALUES ($1, $2) \
             ON CONFLICT (workspace_id, session_id) DO UPDATE SET cursor = EXCLUDED.cursor \
             WHERE r.cursor < $3 AND r.cursor < EXCLUDED.cursor",
        )
        .bind(chat)
        .bind(cursor)
        .bind(reach.newest.unwrap_or(cursor))
        .execute(&mut **tx)
        .await?;
        if moved.rows_affected() > 0 && reach.newest.is_some() {
            told.push(format!("chat:{chat}:{cursor}"));
        }
    }
    if let (Some(room), Some(seq), true) = (&reach.room, reach.seq, reach.counted) {
        let moved = sqlx::query(
            "INSERT INTO croffle.room_reads AS r (room, count) VALUES ($1, $2) \
             ON CONFLICT (workspace_id, room) DO UPDATE SET count = EXCLUDED.count \
             WHERE r.count < EXCLUDED.count",
        )
        .bind(room)
        .bind(seq)
        .execute(&mut **tx)
        .await?;
        if moved.rows_affected() > 0 {
            told.push(format!("room:{room}:{seq}"));
        }
    }
    Ok(told)
}
