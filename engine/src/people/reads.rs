//! How far each person has read a room. The number of the last entry is kept
//! with their seat in the directory and copied to the room of every participant
//! here, and only goes up. It is no log entry: that would add one per person
//! and post. The others hear of it at once through [`Signal::Read`]; servers
//! that take such signals pass on what their people read ([`hear`]).
//!
//! A private chat with a friend's bot has no such numbers, since the friend has
//! no such chat, and neither has anyone who left.

use sqlx::{Postgres, Transaction};

use super::live::{Live, Signal};
use crate::Fault;
use crate::db::PgPool;
use crate::http::AppState;

/// Largest number a JavaScript client holds exactly.
const MAX_SEQ: i64 = (1 << 53) - 1;

/// The account of `state` has read `room` up to entry `seq`: tells the others.
pub(crate) async fn share(state: &AppState, room: &str, seq: i64) -> Result<(), Fault> {
    let author = state.accounts.id().await?;
    if record(state.accounts.control(), room, &author, seq).await? {
        state.live.publish(Signal::Read {
            room: room.to_owned(),
            author,
            seq,
        });
    }
    Ok(())
}

/// The same from the server of `author`, which was checked to speak for them.
pub(crate) async fn hear(
    control: &PgPool,
    live: &Live,
    room: String,
    author: String,
    seq: i64,
) -> Result<(), Fault> {
    if (1..=MAX_SEQ).contains(&seq) && record(control, &room, &author, seq).await? {
        live.receive(Signal::Read { room, author, seq });
    }
    Ok(())
}

/// Stores the number unless it is no news, and returns whether it was. A copy
/// that is missed here gets it with the next post (`transport::refresh`).
async fn record(control: &PgPool, room: &str, author: &str, seq: i64) -> Result<bool, Fault> {
    let moved = sqlx::query(
        "UPDATE croffle.local_members m SET read_seq = $3 \
         WHERE m.room = $1 AND m.user_id = $2 AND NOT m.departed AND m.read_seq < $3 \
             AND EXISTS (SELECT 1 FROM croffle.local_rooms r WHERE r.id = $1 \
                 AND r.status = 'active' AND r.timeline->>'direct' IS NULL)",
    )
    .bind(room)
    .bind(author)
    .bind(seq)
    .execute(control)
    .await?;
    if moved.rows_affected() == 0 {
        return Ok(false);
    }
    let participants: Vec<(String, bool)> = sqlx::query_as(
        "SELECT u.id, u.is_primary FROM croffle.local_members m \
         JOIN croffle.users u ON u.id = m.user_id AND u.provisioned AND u.workspace_imported \
         WHERE m.room = $1 AND NOT m.departed",
    )
    .bind(room)
    .fetch_all(control)
    .await?;
    for (user, primary) in participants {
        let pool = if primary {
            control.clone()
        } else {
            control.workspace(&user)
        };
        sqlx::query(
            "UPDATE croffle.people_rooms \
             SET reads = reads || jsonb_build_object($2::text, $3::bigint) \
             WHERE id = $1 AND coalesce((reads->>$2)::bigint, 0) < $3",
        )
        .bind(room)
        .bind(author)
        .bind(seq)
        .execute(&pool)
        .await?;
    }
    Ok(true)
}

/// Turns what the account has read of a room, a number of messages, into the
/// mark of its chat `session`, as far as that is filled. So nothing is unread
/// again because a room is read from the log.
pub(super) async fn carry(
    tx: &mut Transaction<'_, Postgres>,
    room: &str,
    session: i64,
) -> Result<(), Fault> {
    sqlx::query(
        "INSERT INTO croffle.chat_reads AS r (session_id, cursor) \
         SELECT $2, seen.cursor FROM croffle.room_reads c CROSS JOIN LATERAL ( \
             SELECT e.cursor FROM croffle.chat_events e \
             WHERE e.session_id = $2 AND e.room_seq > 0 AND e.room_seq <= c.count \
             ORDER BY e.room_seq DESC LIMIT 1) seen \
         WHERE c.room = $1 \
         ON CONFLICT (workspace_id, session_id) DO UPDATE SET cursor = EXCLUDED.cursor \
         WHERE r.cursor < EXCLUDED.cursor",
    )
    .bind(room)
    .bind(session)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Takes over what `user`, whose workspace `pool` is, had read before the
/// others were told of it, and what a stopped engine did not get to.
pub(super) async fn adopt(pool: &PgPool, control: &PgPool, user: &str) -> Result<(), Fault> {
    let rooms: Vec<(String, i64)> = sqlx::query_as("SELECT room, count FROM croffle.room_reads")
        .fetch_all(pool)
        .await?;
    for (room, seq) in rooms {
        record(control, &room, user, seq).await?;
    }
    Ok(())
}
