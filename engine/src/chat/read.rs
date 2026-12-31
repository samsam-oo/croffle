//! What the account has seen of its chats and shared rooms, reported by the
//! device that shows them with typed RPC read marks.
//!
//! One mark per chat and room only moves forward, never past what exists.
//! Each move that covers something unread appends one `chat_read` event, so
//! the account's other devices clear their unread counts too. The event
//! belongs to no chat (`session_id` 0): reading is no activity in a chat and
//! never part of its history or of what an AI sees. The Inbox keeps its own
//! marks (see [`crate::inbox`]).

use crate::db::PgPool;
use croffle_proto::v1;
use sqlx::Postgres;
use sqlx::postgres::PgArguments;
use sqlx::query::Query;

use crate::auth::Kind;
use crate::http::AppState;
use crate::{Fault, events, people};

/// Largest number a JavaScript client holds exactly.
const MAX_NUMBER: i64 = (1 << 53) - 1;

/// The mark that chat `$1` seen up to cursor `$2` gets, and its newest
/// message up to there after the present mark, if any. No row for a chat no
/// device sees.
const CHAT: &str = "\
    SELECT least($2, (SELECT max(cursor) FROM croffle.events)), ( \
        SELECT e.cursor FROM croffle.events e \
        WHERE e.session_id = s.id AND e.cursor > coalesce(r.cursor, 0) AND e.cursor <= $2 \
            AND e.kind IN ('user', 'assistant', 'assistant_images') \
        ORDER BY e.cursor DESC LIMIT 1 \
    ) \
    FROM croffle.sessions s LEFT JOIN croffle.chat_reads r ON r.session_id = s.id \
    WHERE s.id = $1 AND NOT s.channel_only";

/// The mark that room `$1` with `$2` messages seen gets, and whether that is
/// more than its present one. No row for a room its owner does not see: the
/// copy that only a bot answers from is none.
const ROOM: &str = "\
    SELECT seen.count, seen.count > coalesce(r.count, 0) \
    FROM croffle.people_rooms p LEFT JOIN croffle.room_reads r ON r.room = p.id \
    CROSS JOIN LATERAL ( \
        SELECT least($2::bigint, jsonb_array_length(p.timeline->'messages')) AS count \
    ) seen \
    WHERE p.id = $1 AND NOT p.direct_owner";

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

/// A write that moves one mark, or no row when another device was faster,
/// and the text of its event.
type Move = (Query<'static, Postgres, PgArguments>, String);

async fn record(state: &AppState, device: i64, seen: Seen) -> Result<(), Fault> {
    // Most reports repeat what is known, so look before taking any lock.
    let moved = match seen {
        Seen::Chat(seen) => chat(&state.pool, seen).await?,
        Seen::Room(seen) => room(&state.pool, seen).await?,
    };
    let Some((write, text)) = moved else {
        return Ok(());
    };
    state.auth.check(device, Kind::Device).await?;
    let mut tx = state.pool.begin().await?;
    // Holding the mark until commit keeps its events in the order it moved.
    if write.execute(&mut *tx).await?.rows_affected() == 0 {
        return Ok(());
    }
    let event = v1::Event {
        kind: "chat_read".to_owned(),
        text,
        ..v1::Event::default()
    };
    let event = events::append_in(&mut tx, device, event).await?;
    tx.commit().await?;
    state.events.notify_of(&event.kind);
    Ok(())
}

async fn chat(pool: &PgPool, SeenChat { chat, cursor }: SeenChat) -> Result<Option<Move>, Fault> {
    if !(1..=MAX_NUMBER).contains(&chat) || !(1..=MAX_NUMBER).contains(&cursor) {
        return Err(Fault::Invalid);
    }
    let (mark, newest): (i64, Option<i64>) = sqlx::query_as(CHAT)
        .bind(chat)
        .bind(cursor)
        .fetch_optional(pool)
        .await?
        .ok_or(Fault::Invalid)?;
    Ok(newest.map(|newest| {
        let write = sqlx::query(
            "INSERT INTO croffle.chat_reads AS r (session_id, cursor) VALUES ($1, $2) \
             ON CONFLICT (workspace_id, session_id) DO UPDATE SET cursor = EXCLUDED.cursor WHERE r.cursor < $3",
        )
        .bind(chat)
        .bind(mark)
        .bind(newest);
        (write, format!("chat:{chat}:{mark}"))
    }))
}

async fn room(pool: &PgPool, SeenRoom { room, count }: SeenRoom) -> Result<Option<Move>, Fault> {
    if !people::valid_id(&room) || !(1..=MAX_NUMBER).contains(&count) {
        return Err(Fault::Invalid);
    }
    let (mark, news): (i64, bool) = sqlx::query_as(ROOM)
        .bind(&room)
        .bind(count)
        .fetch_optional(pool)
        .await?
        .ok_or(Fault::Invalid)?;
    Ok(news.then(|| {
        let text = format!("room:{room}:{mark}");
        let write = sqlx::query(
            "INSERT INTO croffle.room_reads AS r (room, count) VALUES ($1, $2) \
             ON CONFLICT (workspace_id, room) DO UPDATE SET count = EXCLUDED.count WHERE r.count < EXCLUDED.count",
        )
        .bind(room)
        .bind(mark);
        (write, text)
    }))
}
