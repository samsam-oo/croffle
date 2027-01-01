//! Friend and group chats among the chats of the account.
//!
//! Their entries are in the log (`people/log.rs`), in chats without a bot that
//! only `croffle.chat_sessions` and `croffle.chat_events` have. The list, the
//! archive and search take them when both hold ([`listed`]): rooms are read
//! from the log, and the page that asks knows them, which it said when it
//! subscribed. Everyone else gets what there was before.
//!
//! What a person sees as a message there is a post that is no answer to a
//! bot's offer to ask its owner and no bot's choice to say nothing ([`shown`]):
//! those are for the servers alone. Notes and what later changes a post are no messages either. One
//! message to several bots is an entry for each ([`repeated`]).
//!
//! An edit is an entry with the new text, and the post keeps its own. Everyone
//! who shows or searches a post takes the text of its latest edit ([`revise`],
//! [`edited`], [`superseded`]). What was deleted is in none of the views; only
//! `croffle.deleted_posts` tells where it was.

use std::collections::HashMap;

use axum::http::Extensions;
use croffle_proto::v1;
use serde::{Deserialize, Serialize};

use crate::db::PgPool;
use crate::settings::{self, ROOMS_IN_LOG};
use crate::state::Base;
use crate::{Fault, guard};

/// [`NO_REPLY`], for queries.
#[macro_export]
macro_rules! no_reply {
    () => {
        "(no reply)"
    };
}

/// The text of a `reply` by a bot that chose to say nothing. It is an ordinary
/// reply between engines: one from before it could be silent takes it, knows
/// that the question is done, and shows these words. Any other shows nothing.
pub const NO_REPLY: &str = no_reply!();

/// Whether event `$e` of `croffle.chat_events` is a post people see.
#[macro_export]
macro_rules! shown {
    ($e:literal) => {
        concat!(
            "(",
            $e,
            ".kind = 'post' AND ",
            $e,
            ".post->>'step' NOT IN ('confirm', 'cancel') AND NOT (",
            $e,
            ".post->>'step' = 'reply' AND ",
            $e,
            ".text = '",
            $crate::no_reply!(),
            "'))"
        )
    };
}
pub use crate::shown;

/// Whether the entry `$e` repeats the message of the one before it for another
/// bot. Reads that by `events_room_seq`: under row security an index takes no
/// condition with arithmetic, and `EXISTS` could become a scan of the log.
#[macro_export]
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
pub use crate::repeated;

/// The number of the first entry of the message that the post `$e` belongs to:
/// that which changes of it name.
#[macro_export]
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
pub use crate::first_entry;

/// The text of the latest edit of the post `$seq` in the chat `$session`; null
/// without any.
#[macro_export]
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
pub use crate::edited;

/// Whether the text of `$e`, a post or an edit, was replaced by a later edit.
#[macro_export]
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
pub use crate::superseded;

/// One edit of or reaction to the post `seq`.
#[derive(sqlx::FromRow)]
struct Change {
    session: i64,
    seq: i64,
    number: i64,
    author: String,
    author_bot: i64,
    text: String,
    /// Absent for an edit.
    emoji: Option<String>,
    added: bool,
}

impl Change {
    fn apply(self, event: &mut v1::Event) {
        let Some(post) = event.post.as_mut() else {
            return;
        };
        post.changed = self.number;
        let Some(emoji) = self.emoji else {
            post.edited = true;
            event.text = self.text;
            return;
        };
        let by = if self.author_bot > 0 {
            format!("{}:{}", self.author, self.author_bot)
        } else {
            self.author
        };
        super::reactions::apply(&mut post.reactions, emoji, by, self.added);
    }
}

const CHANGES: &str = concat!(
    "SELECT w.session, w.seq, c.room_seq AS number, c.author, c.author_bot, c.text, c.post->>'emoji' AS emoji, \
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
pub async fn revise(pool: &PgPool, events: &mut [v1::Event]) -> Result<(), Fault> {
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
        change.apply(event);
    }
    Ok(())
}

#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use sqlx::{AssertSqlSafe, Postgres, Transaction};

    use crate::db::PgPool;

    /// A room whose chat, which is returned, has `count` posts, one in a
    /// thousand of them with the word "marzipan".
    pub async fn fill(pool: &PgPool, count: i64) -> i64 {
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
    pub async fn guarded(pool: &PgPool) -> Transaction<'static, Postgres> {
        let mut tx = pool.begin().await.expect("transaction");
        sqlx::query("SET LOCAL ROLE croffle_runtime")
            .execute(&mut *tx)
            .await
            .expect("role");
        tx
    }

    /// `sql` so that its rows tell how PostgreSQL ran it.
    pub fn explain(sql: &str) -> AssertSqlSafe<String> {
        AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, COSTS OFF, TIMING OFF, SUMMARY OFF) {sql}"
        ))
    }

    /// Asserts that `plan` reads the log by `indexes`, never as a whole, and
    /// throws away at most `most` of the rows it reads in one place.
    pub fn assert_quick(plan: &[String], indexes: &[&str], most: u64) {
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

/// What stands for a name that only this server takes for a credential.
const WITHHELD: &str = "[withheld]";

/// A picture or file as its post names it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RoomFile {
    /// Once in a room.
    pub id: String,
    /// A picture has none, as in any other chat.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The media type of a picture, else as in `croffle.chat_files`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Bytes of the original.
    pub size: usize,
    /// Of the original and, after it, its `text`.
    pub sha256: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub image: bool,
    /// Bytes of the text that was taken from a workbook or PDF.
    #[serde(default, skip_serializing_if = "none")]
    pub text: usize,
    /// Whether that is only the start of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn none(bytes: &usize) -> bool {
    *bytes == 0
}

impl RoomFile {
    pub fn wire(self) -> v1::PostFile {
        v1::PostFile {
            id: self.id,
            name: self.name,
            r#type: self.kind,
            size: self.size as u32,
            image: self.image,
        }
    }

    /// Bytes of both.
    pub fn total(&self) -> usize {
        self.size + self.text
    }

    /// Hides a name that looks like a credential here.
    pub fn withhold(&mut self) {
        if self.exposed() {
            WITHHELD.clone_into(&mut self.name);
        }
    }

    /// Whether the name looks like a credential here.
    pub fn exposed(&self) -> bool {
        guard::check(&self.name).is_err()
    }
}

/// On a request of a connection that subscribed with `rooms`.
#[derive(Clone, Copy)]
pub struct Known;

/// Whether the answer to a request with these extensions has the chats with
/// friends.
pub async fn listed(state: &Base, request: &Extensions) -> Result<bool, Fault> {
    Ok(request.get::<Known>().is_some() && in_log(state.accounts.control()).await?)
}

/// Whether friend and group chats are read from the log. `control` is the pool
/// of the primary workspace.
pub async fn in_log(control: &PgPool) -> Result<bool, Fault> {
    Ok(settings::get(control, ROOMS_IN_LOG).await? == Some(true.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNER: &str = "0123456789abcdef0123456789abcdef";

    fn reaction(number: i64, author_bot: i64, added: bool) -> Change {
        Change {
            session: 1,
            seq: 1,
            number,
            author: OWNER.into(),
            author_bot,
            text: String::new(),
            emoji: Some("👍🏽".into()),
            added,
        }
    }

    #[test]
    fn room_reactions_keep_people_and_bots_distinct() {
        let mut event = v1::Event {
            post: Some(Box::default()),
            ..Default::default()
        };
        reaction(2, 0, true).apply(&mut event);
        reaction(3, 7, true).apply(&mut event);
        reaction(4, 8, true).apply(&mut event);
        reaction(5, 7, true).apply(&mut event);

        let post = event.post.as_ref().expect("post");
        assert_eq!(
            post.reactions,
            vec![v1::PostReaction {
                emoji: "👍🏽".into(),
                by: vec![OWNER.into(), format!("{OWNER}:7"), format!("{OWNER}:8")],
            }]
        );
        assert_eq!(post.changed, 5);

        reaction(6, 7, false).apply(&mut event);
        let post = event.post.as_ref().expect("post");
        assert_eq!(post.reactions[0].by, [OWNER, &format!("{OWNER}:8")]);
        assert_eq!(post.changed, 6);

        reaction(7, 0, false).apply(&mut event);
        reaction(8, 8, false).apply(&mut event);
        let post = event.post.expect("post");
        assert!(post.reactions.is_empty());
        assert_eq!(post.changed, 8);
    }

    #[test]
    fn room_edits_preserve_reactions_and_advance_changed() {
        let mut event = v1::Event {
            text: "Before".into(),
            post: Some(Box::default()),
            ..Default::default()
        };
        reaction(2, 7, true).apply(&mut event);
        Change {
            emoji: None,
            text: "After".into(),
            ..reaction(3, 0, false)
        }
        .apply(&mut event);

        assert_eq!(event.text, "After");
        let post = event.post.expect("post");
        assert!(post.edited);
        assert_eq!(post.changed, 3);
        assert_eq!(
            post.reactions,
            vec![v1::PostReaction {
                emoji: "👍🏽".into(),
                by: vec![format!("{OWNER}:7")],
            }]
        );
    }
}
