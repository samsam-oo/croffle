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
//!
//! An edit is an entry with the new text, and the post keeps its own. Everyone
//! who shows or searches a post takes the text of its latest edit ([`revise`],
//! [`edited`], [`superseded`]). What was deleted is in none of the views; only
//! `croffle.deleted_posts` tells where it was.

use std::collections::HashMap;

use axum::http::Extensions;
use croffle_proto::v1;

use crate::Fault;
use crate::db::PgPool;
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

/// The number of the first entry of the message that the post `$e` belongs to:
/// that which changes of it name.
macro_rules! first_entry {
    ($e:literal) => {
        concat!(
            "(CASE WHEN ",
            $e,
            ".post ? 'batch' THEN (SELECT min(b.room_seq) FROM ( \
                SELECT b.room_seq, b.post FROM croffle.chat_events b \
                WHERE b.session_id = ",
            $e,
            ".session_id AND b.room_seq > 0 AND b.room_seq <= ",
            $e,
            ".room_seq ORDER BY b.room_seq DESC LIMIT 8) b WHERE b.post->>'batch' = ",
            $e,
            ".post->>'batch') ELSE ",
            $e,
            ".room_seq END)"
        )
    };
}
pub(crate) use first_entry;

/// The text of the latest edit of the post `$seq` in the chat `$session`; null
/// without any.
macro_rules! edited {
    ($session:literal, $seq:expr) => {
        concat!(
            "(SELECT c.text FROM croffle.chat_events c WHERE c.session_id = ",
            $session,
            " AND c.of_seq > 0 AND c.of_seq = ",
            $seq,
            " AND c.kind = 'post_edit' ORDER BY c.room_seq DESC LIMIT 1)"
        )
    };
}
pub(crate) use edited;

/// Whether the text of `$e`, a post or an edit, was replaced by a later edit.
macro_rules! superseded {
    ($e:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM croffle.chat_events c WHERE c.session_id = ",
            $e,
            ".session_id AND c.of_seq > 0 AND c.of_seq = CASE WHEN ",
            $e,
            ".of_seq > 0 THEN ",
            $e,
            ".of_seq ELSE ",
            $e,
            ".room_seq END AND c.room_seq > ",
            $e,
            ".room_seq AND c.kind = 'post_edit')"
        )
    };
}
pub(crate) use superseded;

/// One edit of or reaction to the post `seq`.
#[derive(sqlx::FromRow)]
struct Change {
    session: i64,
    seq: i64,
    number: i64,
    author: String,
    text: String,
    /// Absent for an edit.
    emoji: Option<String>,
    added: bool,
}

const CHANGES: &str = concat!(
    "SELECT w.session, w.seq, c.room_seq AS number, c.author, c.text, c.post->>'emoji' AS emoji, \
         coalesce((c.post->>'on')::boolean, false) AS added \
     FROM unnest($1::bigint[], $2::bigint[]) AS w (session, seq) \
     JOIN croffle.chat_events e ON e.session_id = w.session AND e.room_seq > 0 \
         AND e.room_seq = w.seq \
     CROSS JOIN LATERAL (SELECT ",
    first_entry!("e"),
    " AS seq) f \
     JOIN croffle.chat_events c ON c.session_id = w.session AND c.of_seq > 0 \
         AND c.of_seq = f.seq AND c.kind IN ('post_edit', 'post_react') \
     ORDER BY c.room_seq"
);

/// Makes the posts among `events` what they are now: with the text of their
/// latest edit and the reactions to them.
pub(crate) async fn revise(pool: &PgPool, events: &mut [v1::Event]) -> Result<(), Fault> {
    let mut posts: HashMap<(i64, i64), &mut v1::Event> = events
        .iter_mut()
        .filter(|event| event.kind == croffle_proto::POST)
        .filter_map(|event| {
            let post = event.post.as_ref().filter(|post| !post.deleted)?;
            Some(((event.session_id, post.room_seq), event))
        })
        .collect();
    if posts.is_empty() {
        return Ok(());
    }
    let (sessions, numbers): (Vec<i64>, Vec<i64>) = posts.keys().copied().unzip();
    let changes: Vec<Change> = sqlx::query_as(CHANGES)
        .bind(sessions)
        .bind(numbers)
        .fetch_all(pool)
        .await?;
    for change in changes {
        let Some(event) = posts.get_mut(&(change.session, change.seq)) else {
            continue;
        };
        let Some(post) = event.post.as_mut() else {
            continue;
        };
        post.changed = change.number;
        let Some(emoji) = change.emoji else {
            post.edited = true;
            event.text = change.text;
            continue;
        };
        let reactions = &mut post.reactions;
        let known = reactions.iter_mut().find(|known| known.emoji == emoji);
        match (known, change.added) {
            (Some(known), true) => known.by.push(change.author),
            (Some(known), false) => known.by.retain(|user| *user != change.author),
            (None, true) => reactions.push(v1::PostReaction {
                emoji,
                by: vec![change.author],
            }),
            (None, false) => {}
        }
        reactions.retain(|reaction| !reaction.by.is_empty());
    }
    Ok(())
}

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
