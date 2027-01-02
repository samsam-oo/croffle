//! The messages of a managed connection that are kept to be quoted later, in
//! `croffle.channel_history`: those of its conversations, its own posts
//! ([`sent`]), and background nobody is answered for ([`ambient`]).

use std::borrow::Cow;

use croffle_proto::{MAX_CHAT_TEXT_BYTES, v1};
use serde::Serialize;
use serde_json::json;
use sqlx::{Postgres, Transaction};

use super::commands::Operation;
use super::policy::{self, Incoming};
use super::registry::{self, Connection};
use super::{MAX_RECENT_TEXT_BYTES, UNTRUSTED, fit, valid_id};
use crate::db::PgPool;
use crate::text::{MAX_TOOL_ANSWER, chat_links};
use crate::{Fault, events, guard};

/// Sources of messages that are not a person's nor from a croffle bot:
/// another bot or app, and a webhook of the platform.
pub const BOT: &str = "bot";
pub const POSTER: &str = "webhook";
/// Seconds a conversation's messages and the connection's posts are quoted.
pub const KEEP: f64 = 30.0 * 86_400.0;
/// Messages kept per place and side, the most the rules can quote.
pub const MAX_KEPT: i64 = 40;

/// Eligible stored messages of room `$2`, before cursor `$6` and containing
/// literal substring `$7` when set. Authorization of authors is applied while
/// paging in bounded batches, never after a page-sized SQL limit.
const RECENT: &str = "\
    SELECT channel_history.id AS row_id, message_id AS \"id\", thread, author AS \"from\", \
        bot_id IS NOT NULL AS bot, \
        CASE WHEN webhook THEN 'webhook' WHEN external_bot THEN 'bot' END AS source, \
        changed_at IS NOT NULL AS edited, extract(epoch FROM created_at)::float8 AS at, text \
    FROM croffle.channel_history \
    WHERE connection_id = $1 AND room = $2 AND expires_at > now() \
        AND (conversation_id IS NOT NULL OR bot_id IS NOT NULL \
            OR created_at > now() - make_interval(secs => $3)) \
        AND ($4 OR NOT external_bot) AND ($5 OR NOT webhook) \
        AND ($6::bigint IS NULL OR channel_history.id < $6) \
        AND ($7::text IS NULL OR strpos( \
            lower(text COLLATE pg_catalog.\"und-x-icu\"), \
            lower($7 COLLATE pg_catalog.\"und-x-icu\")) > 0) \
    ORDER BY channel_history.id DESC LIMIT $8";

/// Whether room `$2` is a direct message, which on Discord its ID does not
/// tell. Every message kept from one has a conversation there ([`scope`]).
const DIRECT: &str = "\
    SELECT EXISTS (SELECT 1 FROM croffle.channel_conversations \
        WHERE connection_id = $1 AND starts_with(key, 'dm ' || $2 || ' '))";

/// Replaces the kept text of message `$3` of room `$2` by its author `$4`,
/// a bot if `$5` or webhook if `$6`. Its thread is not compared: an answered
/// message is kept in that of its answer. An unanswered one past the current
/// retention `$8` stays as it is.
const REVISE: &str = "\
    UPDATE croffle.channel_history SET text = $7, changed_at = clock_timestamp() \
    WHERE connection_id = $1 AND room = $2 AND message_id = $3 AND author = $4 \
        AND bot_id IS NULL AND external_bot = $5 AND webhook = $6 AND text <> $7 \
        AND expires_at > now() \
        AND (conversation_id IS NOT NULL OR created_at > now() - make_interval(secs => $8))";

/// Drops all but the newest `$6` messages like the one just stored.
const TRIM: &str = "\
    DELETE FROM croffle.channel_history WHERE id IN ( \
        SELECT id FROM croffle.channel_history \
        WHERE connection_id = $1 AND room = $2 AND thread IS NOT DISTINCT FROM $3 \
            AND conversation_id IS NOT DISTINCT FROM $4 AND (bot_id IS NOT NULL) = $5 \
        ORDER BY id DESC OFFSET $6)";

/// A conversation and its chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct Place {
    pub id: i64,
    pub session_id: i64,
}

/// One message as [`recent`] answers it.
#[derive(Serialize, sqlx::FromRow)]
struct Recent {
    #[serde(skip)]
    row_id: i64,
    id: String,
    thread: Option<String>,
    from: String,
    bot: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    edited: bool,
    text: String,
    /// Unix seconds at the stored source, not a new message's time.
    at: f64,
}

/// Options for a page of the stored messages in a channel.
#[derive(Default)]
pub struct RecentOptions<'a> {
    pub limit: Option<i64>,
    pub query: Option<&'a str>,
    pub cursor: Option<&'a str>,
    /// Caller-owned model framing outside `recent`, included in its cap.
    pub outer_bytes: usize,
}

/// A message to quote later. `conversation` is null outside one, `bot` for
/// a platform user's.
pub struct Quote<'a> {
    pub conversation: Option<i64>,
    pub room: &'a str,
    pub thread: Option<&'a str>,
    pub id: &'a str,
    pub author: &'a str,
    pub bot: Option<i64>,
    /// What else posted it, see [`origin`].
    pub source: Option<&'static str>,
    pub text: &'a str,
    /// Seconds until it expires.
    pub keep: f64,
}

/// Records what bot `bot` posted with `op` through `c`, `result` being the
/// provider's message ID, so that an answer to it is understood: in the
/// conversation of its thread, if there is one, else for its place alone.
/// Operations that post no chat message are ignored.
pub async fn sent(
    pool: &PgPool,
    c: &Connection,
    bot: i64,
    op: &Operation,
    result: &str,
) -> Result<(), Fault> {
    if op.channel.is_empty() || !matches!(op.op.as_str(), "send" | "reply") {
        return Ok(());
    }
    let author = bot_name(pool, bot).await?;
    let thread = op.thread.as_deref();
    let mut tx = registry::pin(pool, c).await?;
    let place = match thread {
        Some(thread) => find(&mut tx, c, &thread_key(&op.channel, thread)).await?,
        None => None,
    };
    let quote = Quote {
        conversation: place.map(|place| place.id),
        room: &op.channel,
        thread,
        id: result,
        author: &author,
        bot: Some(bot),
        source: None,
        text: &op.text,
        keep: KEEP,
    };
    let stored = store(&mut tx, c, &quote).await?;
    if let (Some(_), Some(place)) = (stored, place) {
        show(&mut tx, c, place, result, "out", &author, &op.text).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// The newest messages known of `room`, which `c` must allow: [`UNTRUSTED`]
/// on the first line, then one JSON object with `messages`, oldest first.
/// `Forbidden` for a direct message, whatever `c` allows.
pub async fn recent(
    pool: &PgPool,
    c: &Connection,
    room: &str,
    options: RecentOptions<'_>,
) -> Result<String, Fault> {
    let limit = options.limit.unwrap_or(20);
    if !(1..=40).contains(&limit)
        || options.query.is_some_and(|query| {
            query.trim().is_empty() || query.len() > 200 || query.chars().any(char::is_control)
        })
    {
        return Err(Fault::Invalid);
    }
    let cursor = options.cursor.map(parse_recent_cursor).transpose()?;
    if let Some(query) = options.query {
        guard::check(query)?;
    }
    if !c.config.allows_room(room) {
        return Err(Fault::Forbidden);
    }
    let direct: bool = sqlx::query_scalar(DIRECT)
        .bind(&c.id)
        .bind(room)
        .fetch_one(pool)
        .await?;
    if direct {
        return Err(Fault::Forbidden);
    }

    let rules = c.config.rules_for(room);
    const BATCH: i64 = 64;
    let envelope = json!({
        "platform": c.config.provider,
        "channel": room,
        "messages": [],
        "next_cursor": "9223372036854775807",
    });
    let base = serde_json::to_vec(&json!({
        "recent": format!("{UNTRUSTED}{}{envelope}", char::from(10)),
    }))
    .map_err(|_| Fault::Invalid)?
    .len();
    let mut used = base.saturating_add(options.outer_bytes);
    let mut messages = Vec::new();
    let mut scan_before = cursor;
    let mut oldest_row_id = None;
    let mut next_cursor = None;
    'pages: loop {
        let rows: Vec<Recent> = sqlx::query_as(RECENT)
            .bind(&c.id)
            .bind(room)
            .bind(f64::from(rules.retention))
            .bind(rules.read_bots)
            .bind(rules.read_webhooks)
            .bind(scan_before)
            .bind(options.query)
            .bind(BATCH)
            .fetch_all(pool)
            .await?;
        if rows.is_empty() {
            break;
        }
        let batch_len = rows.len();
        for mut message in rows {
            scan_before = Some(message.row_id);
            if !message.bot && !readable(c, &message.from) {
                continue;
            }
            if messages.len() == limit as usize {
                next_cursor = oldest_row_id;
                break 'pages;
            }
            // Stored channel text is bounded at ingest. Do not expose a token
            // whose closing bracket may have been outside that stored prefix.
            let shown = if message.text.len() + 3 >= MAX_RECENT_TEXT_BYTES {
                chat_links::prefix(&message.text)
            } else {
                chat_links::titles(&message.text)
            };
            match shown {
                Cow::Borrowed(shown) => {
                    let len = shown.len();
                    message.text.truncate(len);
                }
                Cow::Owned(shown) => message.text = guard::withhold(shown),
            }
            let encoded = serde_json::to_string(&message).map_err(|_| Fault::Invalid)?;
            let outer_escapes = encoded
                .bytes()
                .filter(|byte| matches!(byte, b'"' | b'\\'))
                .count();
            let cost = encoded.len() + outer_escapes + usize::from(!messages.is_empty());
            if used.saturating_add(cost) > MAX_TOOL_ANSWER {
                next_cursor = oldest_row_id;
                break 'pages;
            }
            used += cost;
            oldest_row_id = Some(message.row_id);
            messages.push(message);
        }
        if batch_len < BATCH as usize {
            break;
        }
    }

    messages.reverse();
    let next_cursor = next_cursor.map(|cursor| cursor.to_string());
    let answer = json!({
        "platform": c.config.provider,
        "channel": room,
        "messages": messages,
        "next_cursor": next_cursor,
    });
    Ok(format!("{UNTRUSTED}\n{answer}"))
}

/// A cursor must be a positive, plain decimal SQL row ID.
pub(super) fn parse_recent_cursor(cursor: &str) -> Result<i64, Fault> {
    if cursor.is_empty()
        || !cursor.bytes().all(|byte| byte.is_ascii_digit())
        || cursor.starts_with('0')
    {
        return Err(Fault::Invalid);
    }
    cursor
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or(Fault::Invalid)
}

/// Deletes the expired messages of every connection.
pub async fn expire(pool: &PgPool) -> Result<(), Fault> {
    sqlx::query("DELETE FROM croffle.channel_history WHERE expires_at <= now()")
        .execute(pool)
        .await?;
    Ok(())
}

/// Keeps `m`, which gets no answer, as background, for the retention only.
/// An edit instead replaces the text of its message, if that is still kept
/// and by the same author, and else does nothing. `tx` is one of
/// [`registry::pin`], and `c` must let `m` in ([`policy::refusal`]). A new
/// direct message is always one to answer, so it is never background.
pub async fn ambient(
    tx: &mut Transaction<'_, Postgres>,
    c: &Connection,
    m: &Incoming,
) -> Result<(), Fault> {
    let retention = policy::rules(c, m).retention;
    if m.edited {
        let source = origin(m);
        sqlx::query(REVISE)
            .bind(&c.id)
            .bind(&m.room)
            .bind(&m.id)
            .bind(&m.sender)
            .bind(source == Some(BOT))
            .bind(source == Some(POSTER))
            .bind(clean(&m.text, MAX_RECENT_TEXT_BYTES))
            .bind(f64::from(retention))
            .execute(&mut **tx)
            .await?;
        return Ok(());
    }
    if retention == 0 || m.dm {
        return Ok(());
    }
    let quote = Quote {
        conversation: None,
        room: &m.room,
        thread: m.thread.as_deref(),
        id: &m.id,
        author: &m.sender,
        bot: None,
        source: origin(m),
        text: &m.text,
        keep: f64::from(retention),
    };
    store(tx, c, &quote).await?;
    Ok(())
}

/// What posted `m`, if no person did, as it is quoted: [`BOT`] or [`POSTER`].
pub fn origin(m: &Incoming) -> Option<&'static str> {
    if m.webhook {
        Some(POSTER)
    } else {
        m.bot.then_some(BOT)
    }
}

/// Whether what `author` wrote may still be quoted. Roles are not kept, so
/// where `c` lists some, anyone may have been let in by one.
pub fn readable(c: &Connection, author: &str) -> bool {
    c.config.allows_user(author, &[], false) || !(c.config.all_users || c.config.roles.is_empty())
}

/// The conversation `key` of `c`.
pub async fn find(
    tx: &mut Transaction<'_, Postgres>,
    c: &Connection,
    key: &str,
) -> Result<Option<Place>, Fault> {
    Ok(sqlx::query_as(
        "SELECT id, session_id FROM croffle.channel_conversations \
         WHERE connection_id = $1 AND bot_id = $2 AND key = $3",
    )
    .bind(&c.id)
    .bind(c.config.owner)
    .bind(key)
    .fetch_optional(&mut **tx)
    .await?)
}

/// Stores a message to quote and returns its row, or `None` when the room
/// already has one of that ID.
pub async fn store(
    tx: &mut Transaction<'_, Postgres>,
    c: &Connection,
    quote: &Quote<'_>,
) -> Result<Option<i64>, Fault> {
    if !valid_id(quote.id) {
        return Err(Fault::Invalid);
    }
    let stored: Option<i64> = sqlx::query_scalar(
        "INSERT INTO croffle.channel_history \
             (connection_id, conversation_id, room, thread, message_id, author, bot_id, text, \
              expires_at, external_bot, webhook) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now() + make_interval(secs => $9), $10, $11) \
         ON CONFLICT (workspace_id, connection_id, room, message_id) DO NOTHING RETURNING id",
    )
    .bind(&c.id)
    .bind(quote.conversation)
    .bind(quote.room)
    .bind(quote.thread)
    .bind(quote.id)
    .bind(quote.author)
    .bind(quote.bot)
    .bind(clean(quote.text, MAX_RECENT_TEXT_BYTES))
    .bind(quote.keep)
    .bind(quote.source == Some(BOT))
    .bind(quote.source == Some(POSTER))
    .fetch_optional(&mut **tx)
    .await?;
    if stored.is_some() {
        sqlx::query(TRIM)
            .bind(&c.id)
            .bind(quote.room)
            .bind(quote.thread)
            .bind(quote.conversation)
            .bind(quote.bot.is_some())
            .bind(MAX_KEPT)
            .execute(&mut **tx)
            .await?;
    }
    Ok(stored)
}

/// Appends a `channel` event to the conversation's chat, as the sponsor, and
/// returns its cursor.
pub async fn show(
    tx: &mut Transaction<'_, Postgres>,
    c: &Connection,
    place: Place,
    id: &str,
    way: &str,
    author: &str,
    body: &str,
) -> Result<i64, Fault> {
    let event = v1::Event {
        kind: "channel".to_owned(),
        bot_id: c.config.owner,
        session_id: place.session_id,
        text: line(&c.config.provider, id, way, author, body),
        ..v1::Event::default()
    };
    Ok(events::append_in(tx, c.sponsor, event).await?.cursor)
}

pub async fn bot_name(pool: &PgPool, bot: i64) -> Result<String, Fault> {
    sqlx::query_scalar("SELECT name FROM croffle.bots WHERE id = $1")
        .bind(bot)
        .fetch_optional(pool)
        .await?
        .ok_or(Fault::Invalid)
}

/// The text of a `channel` event, within [`MAX_CHAT_TEXT_BYTES`].
pub fn line(provider: &str, id: &str, way: &str, author: &str, body: &str) -> String {
    let mut text = format!("{provider} {id} {way} {author}\n");
    text.push_str(&clean(body, MAX_CHAT_TEXT_BYTES - text.len()));
    text
}

/// `text` as it may be stored and quoted: withheld when credential-shaped,
/// without NUL, and at most `budget` bytes.
pub fn clean(text: &str, budget: usize) -> String {
    let text = guard::withhold(text.replace('\0', "\u{FFFD}"));
    let kept = fit(&text, budget);
    if kept.len() == text.len() {
        text
    } else {
        kept.to_owned()
    }
}

pub fn thread_key(room: &str, thread: &str) -> String {
    format!("thread {room} {thread}")
}
