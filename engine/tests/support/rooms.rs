//! A friend's words in the log, for tests that they stay out of everything
//! that is not the chat they were posted in.

use croffle_engine::db::PgPool;

/// Shows a room with one post by a friend, as `people/log.rs` stores it, and
/// returns its chat and the cursor of the post.
pub async fn friend_post(pool: &PgPool, text: &str) -> (i64, i64) {
    let session: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.session_records (is_primary, room, title) \
         VALUES (false, repeat('d', 32), 'Friends') RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("add a room's chat");
    sqlx::query("INSERT INTO croffle.actors (id) VALUES (0) ON CONFLICT DO NOTHING")
        .execute(pool)
        .await
        .expect("nobody's device");
    let cursor = sqlx::query_scalar(
        "INSERT INTO croffle.event_records \
             (actor_id, kind, bot_id, session_id, approval_id, text, room_seq, author, post) \
         VALUES (0, 'post', 0, $1, 0, $2, 1, repeat('a', 32), \
             jsonb_build_object('id', repeat('b', 32), 'step', 'message')) RETURNING cursor",
    )
    .bind(session)
    .bind(text)
    .fetch_one(pool)
    .await
    .expect("add a friend's post");
    (session, cursor)
}
