//! The other messages an answer may quote ([`Context`]), and what is new
//! among them while it is written ([`Source::news`]).
//!
//! Quoted are messages of the conversation, unanswered ones and the
//! connection's posts where the message was written and in the thread the
//! answer goes to, and the message a thread hangs from. An answer that
//! opens a thread thus knows the channel it came from. Nothing comes from
//! another room, and so nothing from a direct message to anywhere else.
//! What the rules or the lists of people leave out by now stays out, though
//! it was stored before.
//!
//! With `live_updates` also what came after the message counts, including
//! messages that still wait for their own turn: those of the same person or
//! thread, and those that would not get an answer as things are.

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use crate::db::PgPool;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json;
use tokio::time::sleep;

use super::{
    Connection, Incoming, MAX_KEPT, MAX_RECENT_TEXT_BYTES, Rules, Turn, message_excerpt, origin,
    policy, readable, registry,
};
use crate::channels::commands::NewThread;
use crate::text::chat_links;
use crate::{Fault, guard};

/// Between two looks for something new while an answer is written.
const POLL: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 2000 });
/// Most bytes of quoted messages, as JSON.
const MAX_QUOTED: usize = 16 * 1024;

/// The quotable messages of room `$2` around the answered one `$3`, newest
/// first, those after it only if `$8`: of conversation `$4`, and those
/// outside any conversation in the message's own place `$5` (a thread, or
/// null for the channel itself) or the answer's thread `$6`, and the message
/// that thread `$5` hangs from. Unanswered ones count only within the
/// current retention `$7`, those of bots only if `$9`, and those of webhooks
/// only if `$10`.
const HISTORY: &str = "\
    SELECT message_id AS id, \
        CASE WHEN id > $3 THEN extract(epoch FROM created_at)::float8 ELSE 0 END AS at, \
        author, bot_id AS bot, \
        CASE WHEN webhook THEN 'webhook' WHEN external_bot THEN 'bot' END AS source, \
        changed_at IS NOT NULL AS edited, text \
    FROM croffle.channel_history \
    WHERE connection_id = $1 AND room = $2 AND (id < $3 OR ($8 AND id > $3)) \
        AND expires_at > now() \
        AND (conversation_id = $4 OR message_id = $5::text \
            OR (conversation_id IS NULL \
                AND (thread IS NOT DISTINCT FROM $5::text OR thread = $6::text))) \
        AND (conversation_id IS NOT NULL OR bot_id IS NOT NULL \
            OR created_at > now() - make_interval(secs => $7)) \
        AND ($9 OR NOT external_bot) AND ($10 OR NOT webhook) \
    ORDER BY channel_history.id DESC LIMIT $11";

/// The text of the answered message `$1`, if it was edited since.
const EDITED: &str =
    "SELECT text FROM croffle.channel_history WHERE id = $1 AND changed_at IS NOT NULL";

/// The messages of room `$2` still waiting in thread `$3`, or outside
/// threads if null, or in the answer's thread `$4`, newest first.
const WAITING: &str = "\
    SELECT extract(epoch FROM accepted_at)::float8, message FROM croffle.channel_inbox \
    WHERE connection_id = $1 AND room = $2 AND message IS NOT NULL \
        AND (message ->> 'thread' IS NOT DISTINCT FROM $3::text \
            OR message ->> 'thread' = $4::text) \
    ORDER BY position DESC LIMIT $5";

/// Where the context of the answer to `m`, which goes to `thread`, is from.
pub(super) struct Source<'a> {
    pub(super) pool: &'a PgPool,
    pub(super) c: &'a Connection,
    pub(super) m: &'a Incoming,
    pub(super) rules: &'a Rules,
    pub(super) thread: Option<&'a str>,
    /// `thread`, if the answer has yet to open it.
    pub(super) opens: Option<Arc<NewThread>>,
    pub(super) turn: &'a Turn,
}

/// What an answer quotes besides its message, as of one moment.
pub(super) struct Context {
    /// Oldest first.
    entries: Vec<Entry>,
    /// The newer text of the message itself.
    edited: Option<String>,
}

#[derive(PartialEq, Serialize)]
struct Entry {
    #[serde(skip)]
    id: String,
    /// Seconds since the epoch of one that came after the answered message,
    /// else 0.
    #[serde(skip)]
    at: f64,
    from: String,
    bot: bool,
    you: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    edited: bool,
    text: String,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    at: f64,
    author: String,
    bot: Option<i64>,
    source: Option<String>,
    edited: bool,
    text: String,
}

impl Source<'_> {
    /// The context as it is now, the newest messages within the rules'
    /// `context` and [`MAX_QUOTED`]. Fails as [`registry::current`] does.
    pub(super) async fn read(&self) -> Result<Context, Fault> {
        let Self { pool, c, m, .. } = *self;
        registry::current(pool, c).await?;
        let mut found = if self.rules.live_updates {
            self.waiting().await?
        } else {
            Vec::new()
        };
        let most = i64::from(self.rules.context).min(MAX_KEPT);
        let rows: Vec<Row> = sqlx::query_as(HISTORY)
            .bind(&c.id)
            .bind(&m.room)
            .bind(self.turn.stored)
            .bind(self.turn.place.id)
            .bind(&m.thread)
            .bind(self.thread)
            .bind(f64::from(self.rules.retention))
            .bind(self.rules.live_updates)
            .bind(self.rules.read_bots)
            .bind(self.rules.read_webhooks)
            .bind(most)
            .fetch_all(pool)
            .await?;
        found.extend(
            rows.into_iter()
                .filter(|row| row.bot.is_some() || readable(c, &row.author))
                .map(|row| Entry {
                    id: row.id,
                    at: row.at,
                    from: row.author,
                    bot: row.bot.is_some(),
                    you: row.bot == Some(c.config.owner),
                    source: row.source,
                    edited: row.edited,
                    text: displayed(row.text),
                }),
        );
        // Those before the message all have the same time and keep their order.
        found.sort_by(|a, b| b.at.total_cmp(&a.at));

        let mut left = MAX_QUOTED;
        let mut entries = Vec::with_capacity(found.len());
        for entry in found.into_iter().take(self.rules.context as usize) {
            let size = serde_json::to_vec(&entry)
                .map_err(|_| Fault::Invalid)?
                .len();
            let Some(rest) = left.checked_sub(size) else {
                break;
            };
            left = rest;
            entries.push(entry);
        }
        entries.reverse();
        let edited: Option<String> = sqlx::query_scalar(EDITED)
            .bind(self.turn.stored)
            .fetch_optional(pool)
            .await?;
        let edited = edited.map(displayed);
        Ok(Context { entries, edited })
    }

    /// Waits until there is something `known` lacks and returns the context
    /// with it; fails once the connection changed or was turned off.
    pub(super) async fn news(&self, known: &Context) -> Result<Context, Fault> {
        loop {
            sleep(POLL).await;
            match self.read().await {
                Ok(later) if known.outdated(&later) => return Ok(later),
                // The answer goes on without this look.
                Ok(_) | Err(Fault::Unavailable) => {}
                Err(fault) => return Err(fault),
            }
        }
    }

    /// Messages that wait for their turn, newest first. What someone else
    /// asks in another conversation stays out, as it does afterwards.
    async fn waiting(&self) -> Result<Vec<Entry>, Fault> {
        let Self { pool, c, m, .. } = *self;
        let rows: Vec<(f64, Json<Value>)> = sqlx::query_as(WAITING)
            .bind(&c.id)
            .bind(&m.room)
            .bind(&m.thread)
            .bind(self.thread)
            .bind(MAX_KEPT)
            .fetch_all(pool)
            .await?;
        let mut entries = Vec::with_capacity(rows.len());
        for (at, Json(message)) in rows {
            let Ok(other) = Incoming::deserialize(message) else {
                continue;
            };
            if policy::refusal(c, &other).is_some() {
                continue;
            }
            let shared = other.sender == m.sender
                || (self.thread.is_some() && other.thread.as_deref() == self.thread);
            if !shared && policy::decide(pool, c, &other, true).await?.action != "store" {
                continue;
            }
            entries.push(Entry {
                at,
                bot: false,
                you: false,
                source: origin(&other).map(str::to_owned),
                edited: false,
                text: message_excerpt(&other.text, MAX_RECENT_TEXT_BYTES),
                id: other.id,
                from: other.sender,
            });
        }
        Ok(entries)
    }
}

/// A kept source may have been cut at ingest; shorter literal incomplete
/// forms are not cut previews and stay as written.
fn displayed(mut text: String) -> String {
    let shown = if text.len() + 3 >= MAX_RECENT_TEXT_BYTES {
        chat_links::prefix(&text)
    } else {
        chat_links::titles(&text)
    };
    match shown {
        Cow::Borrowed(shown) => {
            let len = shown.len();
            text.truncate(len);
            text
        }
        Cow::Owned(shown) => guard::withhold(shown),
    }
}

impl Context {
    /// Whether `later` has a message or an edit that this lacks. Older
    /// messages that only moved into view are not new.
    pub(super) fn outdated(&self, later: &Self) -> bool {
        later.edited != self.edited
            || later
                .entries
                .iter()
                .any(|entry| (entry.edited || entry.at > 0.0) && !self.entries.contains(entry))
    }

    /// Adds the context to `data`, whose `message` is the answered one:
    /// `history` before it, `updates` after it, and `message.edited`, the
    /// last two only where there are any.
    pub(super) fn fill(&self, data: &mut Value) {
        let (before, after): (Vec<_>, Vec<_>) =
            self.entries.iter().partition(|entry| entry.at == 0.0);
        data["history"] = json!(before);
        if !after.is_empty() {
            data["updates"] = json!(after);
        }
        if let Some(text) = &self.edited {
            data["message"]["edited"] = json!(text);
        }
    }
}
