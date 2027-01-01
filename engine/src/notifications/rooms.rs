//! Alerts for the posts of friend and group chats, once those are read from
//! the log. Every post by someone else gets one, also by a bot, whatever the
//! device chose for replies; only muting the chat silences it. In a private
//! chat with a friend's bot its answers follow that choice, as in a chat with
//! an own bot. Nothing alerts for what is no message (`chat/posts.rs`),
//! was there before the user joined, or repeats a message for another bot. An
//! offer whose card shows in the chat that asked alerts there, by its card. The
//! question to a bot's owner is an Inbox item of its own (`extras`), as only
//! that knows whether it still waits. Of what changes a post only the first
//! time that someone reacts to it with anything alerts, and only its author.
//!
//! A post counts from when it arrived here: another server's clock can be
//! wrong, and a link down. What arrived before rooms were read from the log had
//! its alert from the Inbox, so filling the log is no news.
//!
//! The text never tells who wrote or what. It opens the chat, where alone it
//! can be answered.

use crate::Fault;
use crate::accounts::Accounts;
use crate::db::PgPool;
use crate::events::posts;
use crate::people::log;

use super::content::Alert;
use super::language::Language;
use super::policy::{self, Category, Topic};
use super::{Logged, Position, extras};

/// `croffle.chat_events e` with its chat `s` and room `r` in this workspace.
macro_rules! from {
    () => {
        " croffle.chat_events e \
          JOIN croffle.chat_sessions s ON s.id = e.session_id AND NOT s.channel_only \
          JOIN croffle.people_rooms r ON r.id = s.room "
    };
}

/// When the entry `e` arrived, which was after `$since`, in Unix milliseconds.
macro_rules! arrived {
    () => {
        "r.sent_at[e.room_seq]"
    };
}

/// Whether the entry `e` is somebody's first reaction to a post of the user.
macro_rules! reacted {
    () => {
        "(e.kind = 'post_react' AND e.post->>'on' = 'true' \
          AND (e.author <> r.me OR e.author_bot <> 0) \
          AND EXISTS (SELECT 1 FROM croffle.chat_events p \
              WHERE p.session_id = e.session_id AND p.room_seq > 0 AND p.room_seq = e.of_seq \
                  AND p.author = r.me AND p.author_bot = 0) \
          AND NOT EXISTS (SELECT 1 FROM croffle.chat_events p \
              WHERE p.session_id = e.session_id AND p.of_seq > 0 AND p.of_seq = e.of_seq \
                  AND p.kind = 'post_react' AND p.author = e.author AND p.author_bot = e.author_bot \
                  AND p.room_seq < e.room_seq))"
    };
}

/// Whether the entry `e` is a post that anyone but its author is told of, or a
/// reaction that the user is. What an own bot asks others was sent by its owner;
/// what it answers was not.
macro_rules! news {
    ($since:literal) => {
        concat!(
            "(e.room_seq > s.history_end AND ",
            arrived!(),
            " >= ",
            $since,
            " AND (",
            reacted!(),
            " OR ",
            posts::shown!("e"),
            " AND (e.author <> r.me OR (e.author_bot <> 0 AND e.post->>'step' <> 'message')) \
             AND NOT ",
            posts::repeated!("e"),
            " AND NOT (e.post->>'step' = 'offer' AND EXISTS ( \
                SELECT 1 FROM croffle.asking c WHERE c.room = s.room \
                    AND c.offer = e.post->>'id' AND c.session_id <> s.id))))"
        )
    };
}

/// As `DUE` for the posts since `$8`. Those that only a policy or a hidden
/// chat keeps back are among them.
const DUE: &str = concat!(
    "SELECT n.device_id, n.web_push, n.generation, n.push_only, e.cursor \
     FROM croffle.notifications n CROSS JOIN",
    from!(),
    "WHERE n.scope = CASE WHEN n.web_push THEN $4::text ELSE $3::text END \
         AND e.cursor >= $1 AND (e.cursor, n.device_id, n.web_push) > ($1, $6, $7) \
         AND e.cursor <= $2 AND ",
    news!("$8"),
    " AND ",
    arrived!(),
    " >= n.enabled_at_ms \
     ORDER BY e.cursor, n.device_id, n.web_push LIMIT $5"
);

/// The post at `$1`, if it is news since `$2` to the user called `$3`. The
/// Inbox knows which posts mention them or offer them something that they have
/// not decided. In a hidden chat only those count, as elsewhere, and in a
/// private one with a friend's bot they are more than its replies.
const SOURCE: &str = concat!(
    "SELECT p.session_id, p.room, p.at_ms, \
         CASE WHEN p.reaction THEN 'replies' WHEN NOT p.private THEN 'posts' \
              WHEN p.important THEN 'important' ELSE 'replies' END AS category \
     FROM (SELECT s.id AS session_id, s.room, s.hidden, e.kind = 'post_react' AS reaction, \
             r.timeline->'direct' IS NOT DISTINCT FROM 'true' AS private, ",
    arrived!(),
    " AS at_ms, EXISTS (SELECT 1 FROM croffle.inbox_posts i \
                 WHERE i.room = s.room AND i.target = e.post->>'id' \
                     AND (i.kind = 'offer' OR $3 = ANY (i.mentions))) \
             AS important \
         FROM",
    from!(),
    "WHERE e.cursor = $1 AND ",
    news!("$2"),
    " ) p WHERE p.important OR NOT p.hidden"
);

/// What to send for the posts between `after` and `through`, as many as
/// `limit`, in the order of the log and its registrations.
pub(super) async fn due(
    pool: &PgPool,
    accounts: &Accounts,
    after: &Position,
    through: i64,
    (gateway, web): (Option<&str>, &str),
    limit: usize,
) -> Result<Vec<Logged>, Fault> {
    let Some(since) = log::in_log_since(accounts.control()).await? else {
        return Ok(Vec::new());
    };
    Ok(sqlx::query_as(DUE)
        .bind(after.cursor)
        .bind(through)
        .bind(gateway)
        .bind(web)
        .bind(i64::try_from(limit).map_err(|_| Fault::Invalid)?)
        .bind(after.device)
        .bind(after.web_push)
        .bind(since)
        .fetch_all(pool)
        .await?)
}

#[derive(sqlx::FromRow)]
pub(super) struct Post {
    session_id: i64,
    room: String,
    at_ms: i64,
    category: Category,
}

/// The post at `cursor` if `device` wants an alert for it.
pub(super) async fn source(
    pool: &PgPool,
    accounts: &Accounts,
    cursor: i64,
    device: i64,
) -> Result<Option<Post>, Fault> {
    let control = accounts.control();
    let Some(since) = log::in_log_since(control).await? else {
        return Ok(None);
    };
    let username: Option<String> =
        sqlx::query_scalar("SELECT username FROM croffle.users WHERE id = $1")
            .bind(accounts.id().await?)
            .fetch_optional(control)
            .await?;
    let post: Option<Post> = sqlx::query_as(SOURCE)
        .bind(cursor)
        .bind(since)
        .bind(username)
        .fetch_optional(pool)
        .await?;
    match post {
        Some(post) if policy::allows(pool, device, &post.topic()).await? => Ok(Some(post)),
        _ => Ok(None),
    }
}

impl Post {
    pub(super) fn topic(&self) -> Topic {
        Topic {
            chat: Some(format!("room:{}", self.room)),
            category: self.category,
            at_ms: self.at_ms,
        }
    }

    pub(super) fn alert(&self, binding: String, language: Language) -> Alert {
        Alert {
            session_id: self.session_id.to_string(),
            body: language.texts().open_chat.into(),
            ..extras::alert(binding, language)
        }
    }
}
