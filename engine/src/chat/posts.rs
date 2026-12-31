//! Friend and group chats among the chats of the account.
//!
//! Their entries are in the log (`people/log.rs`), in chats without a bot that
//! only `croffle.chat_sessions` and `croffle.chat_events` have. The list, the
//! archive and search take them when both hold ([`listed`]): rooms are read
//! from the log, and the page that asks knows them, which it said when it
//! subscribed. Everyone else gets what there was before.
//!
//! What a person sees as a message there is a post that is no answer to a
//! bot's offer to ask its owner ([`shown`]): such an answer is for the servers
//! alone. Notes and what later changes a post are no messages either. One
//! message to several bots is an entry for each ([`repeated`]).

use axum::http::Extensions;

use crate::Fault;
use crate::http::AppState;
use crate::people::log;

/// Whether event `$e` of `croffle.chat_events` is a post people see.
macro_rules! shown {
    ($e:literal) => {
        concat!(
            "(",
            $e,
            ".kind = 'post' AND ",
            $e,
            ".post->>'step' NOT IN ('confirm', 'cancel'))"
        )
    };
}
pub(crate) use shown;

/// Whether the entry `$e` repeats the message of the one before it for another
/// bot. Reads that by `events_room_seq`: under row security an index takes no
/// condition with arithmetic, and `EXISTS` could become a scan of the log.
macro_rules! repeated {
    ($e:literal) => {
        concat!(
            "(coalesce(",
            $e,
            ".post ? 'batch', false) AND coalesce(( \
                SELECT b.post->>'batch' = ",
            $e,
            ".post->>'batch' FROM croffle.chat_events b \
                WHERE b.session_id = ",
            $e,
            ".session_id AND b.room_seq > 0 AND b.room_seq < ",
            $e,
            ".room_seq ORDER BY b.room_seq DESC LIMIT 1), false))"
        )
    };
}
pub(crate) use repeated;

#[cfg(test)]
pub(crate) mod testing {
    use sqlx::{AssertSqlSafe, Postgres, Transaction};

    use crate::db::PgPool;

    /// A room whose chat, which is returned, has `count` posts, one in a
    /// thousand of them with the word "marzipan".
    pub(crate) async fn fill(pool: &PgPool, count: i64) -> i64 {
        let me: String = sqlx::query_scalar("SELECT id FROM croffle.users WHERE is_primary")
            .fetch_one(pool)
            .await
            .expect("owner");
        let room = "a".repeat(32);
        let timeline = serde_json::json!({"id":room, "title":"Lunch", "status":"active",
            "host":me, "members":[], "messages":[]});
        sqlx::query(
            "INSERT INTO croffle.people_rooms (id, me, timeline, local_version, local_policy) \
             VALUES ($1, $2, $3, 1, 0)",
        )
        .bind(&room)
        .bind(&me)
        .bind(timeline)
        .execute(pool)
        .await
        .expect("room");
        let session: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.chat_sessions (is_primary, placed_by_hand, room, title) \
             VALUES (false, true, $1, 'Lunch') RETURNING id",
        )
        .bind(&room)
        .fetch_one(pool)
        .await
        .expect("chat");
        sqlx::query("INSERT INTO croffle.actors (id) VALUES (0) ON CONFLICT DO NOTHING")
            .execute(pool)
            .await
            .expect("nobody's device");
        sqlx::query(
            "INSERT INTO croffle.chat_events (actor_id, bot_id, approval_id, session_id, kind, text, created_at_ms, \
                 room_seq, author, author_bot, post) \
             SELECT 0, 0, 0, $1, 'post', 'Post number ' || n || \
                     CASE WHEN n % 1000 = 7 THEN ' with marzipan' ELSE '' END, n, n, $2, 0, \
                 jsonb_build_object('id', md5(n::text), 'step', 'message') \
             FROM generate_series(1, $3) n ORDER BY n",
        )
        .bind(session)
        .bind(&me)
        .bind(count)
        .execute(pool)
        .await
        .expect("posts");
        sqlx::query("ANALYZE croffle.event_records")
            .execute(pool)
            .await
            .expect("statistics");
        session
    }

    /// A transaction under row security, as every query of the engine.
    pub(crate) async fn guarded(pool: &PgPool) -> Transaction<'static, Postgres> {
        let mut tx = pool.begin().await.expect("transaction");
        sqlx::query("SET LOCAL ROLE croffle_runtime")
            .execute(&mut *tx)
            .await
            .expect("role");
        tx
    }

    /// `sql` so that its rows tell how PostgreSQL ran it.
    pub(crate) fn explain(sql: &str) -> AssertSqlSafe<String> {
        AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, COSTS OFF, TIMING OFF, SUMMARY OFF) {sql}"
        ))
    }

    /// Asserts that `plan` reads the log by `indexes`, never as a whole, and
    /// throws away at most `most` of the rows it reads in one place.
    pub(crate) fn assert_quick(plan: &[String], indexes: &[&str], most: u64) {
        let plan = plan.join("\n");
        assert!(!plan.contains("Seq Scan on event_records"), "{plan}");
        for index in indexes {
            assert!(plan.contains(index), "no {index}: {plan}");
        }
        for line in plan.lines() {
            if let Some((_, count)) = line.split_once("Rows Removed by Filter: ") {
                assert!(
                    count.parse::<u64>().is_ok_and(|count| count <= most),
                    "{plan}"
                );
            }
        }
    }
}

/// On a request of a connection that subscribed with `rooms`.
#[derive(Clone, Copy)]
pub(crate) struct Known;

/// Whether the answer to a request with these extensions has the chats with
/// friends.
pub(crate) async fn listed(state: &AppState, request: &Extensions) -> Result<bool, Fault> {
    Ok(request.get::<Known>().is_some() && log::in_log(state.accounts.control()).await?)
}
