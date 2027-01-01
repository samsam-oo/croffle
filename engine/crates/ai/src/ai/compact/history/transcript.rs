//! The only source of live exchanges is the successful account/turn association.
//! In particular, never infer an account from the most recent AI session or
//! pair an unanswered queued message with a reply that happened to follow it.

use std::borrow::Cow;

use crate::chat::private_chat;
use crate::db::PgPool;

use super::super::json_line;
use crate::chat::quote;
use crate::{Fault, guard};

pub(super) const TAIL: usize = 6;
const EARLIER: usize = 32;

/// Stands for a reply without text or images: the bot chose to say nothing
/// ([`crate::ai::silence`]).
const SILENT: &str = "(chose to give no reply)";

/// Newest first, including within an exchange: the reply, any accepted
/// corrections in reverse order, then what the turn answered: the user's
/// question, or the event that started an automatic turn, whose role never
/// claims to be the user's words.
#[derive(sqlx::FromRow)]
pub(super) struct Message {
    pub turn: i64,
    pub event: i64,
    pub role: String,
    pub text: String,
    pub images: i64,
    pub files: i64,
    /// The `reply_to` of its `user` event, or zero.
    pub reply_to: i64,
    /// The message it answers, as JSON; empty for none that still shows.
    #[sqlx(default)]
    pub answers: String,
}

/// Imported messages have no account or pairing. Give each its own
/// rendering slot, newest first, up to the equivalent of six exchanges.
/// Import checked the whole message before splitting it; only fetch a
/// suffix as long as the largest possible prompt for each candidate.
pub(super) async fn imports(
    pool: &PgPool,
    bot: i64,
    session: i64,
    live: usize,
) -> Result<Vec<Message>, Fault> {
    Ok(sqlx::query_as(concat!(
        "SELECT id AS turn, id AS event, role, right(text, $3) AS text, images::bigint AS images, \
             0::bigint AS files, 0::bigint AS reply_to \
         FROM (",
        private_chat!(imports),
        ") imported ORDER BY id DESC LIMIT $4",
    ))
    .bind(std::slice::from_ref(&bot))
    .bind(session)
    .bind(super::super::REPLAY_BYTES as i32)
    .bind((2 * TAIL - live) as i64)
    .fetch_all(pool)
    .await?)
}

/// Limit *turns* before collecting their potentially large replies. The
/// first ending must belong to this start, even if another turn succeeded
/// later. A queued question is named by cursor, not by its place in the log,
/// and so is whatever started an automatic turn.
/// An accepted steer can itself have been queued before the turn started.
///
/// A single reply can reach 4 MiB. Read only its final parts: two adjacent
/// non-final chunks together exceed 16 KiB (chat::chunks), so nine cover
/// more than even a 64 KiB prompt. Bound corrections per turn by their
/// combined size, newest first. Images and files are counts, never bytes,
/// names or uploads. [`load`] adds the start of a message that one answers.
/// On a checkpoint, also sample the user's first request since the last one
/// if it would fall outside the bounded page. Use the same eligibility test in
/// both index directions; don't materialize the whole chat to find its start.
const TRANSCRIPT: &str = r#"
WITH eligible AS NOT MATERIALIZED (
    SELECT c.turn_id AS turn, t.bot_id, t.actor_id, u.cursor AS question,
           CASE u.kind WHEN 'user' THEN 'user' ELSE 'automatic' END AS opener, u.text AS request,
           u.image_count, u.file_count, u.reply_to, a.cursor AS answer, a.text AS reply
    FROM croffle.ai_context_turns c
    JOIN croffle.sessions s ON s.id = c.session_id
    JOIN croffle.events t ON t.cursor = c.turn_id AND t.session_id = s.id
        AND t.bot_id = s.bot_id AND t.kind = 'ai_started'
    JOIN croffle.events u ON u.session_id = s.id AND u.cursor = CASE WHEN t.text = '' THEN (
            SELECT max(e.cursor) FROM croffle.events e
            WHERE e.session_id = s.id AND e.bot_id = t.bot_id AND e.actor_id = t.actor_id
              AND e.kind = 'user' AND e.cursor < t.cursor)
        ELSE t.text::bigint END
    JOIN LATERAL (
        SELECT e.kind, e.cursor, e.text FROM croffle.events e
        WHERE e.session_id = s.id AND e.bot_id = t.bot_id AND e.cursor > t.cursor
          AND e.kind IN ('assistant', 'ai_failed', 'ai_cancelled', 'ai_started')
        ORDER BY e.cursor LIMIT 1
    ) a ON a.kind = 'assistant'
    WHERE c.session_id = $1 AND c.account_id = $2 AND c.turn_id > $3
      AND ($4::bigint IS NULL OR s.bot_id = $4)
), pairs AS (
    SELECT * FROM eligible ORDER BY turn DESC LIMIT $5 OFFSET $6
)
SELECT p.turn, m.position AS event, m.role, m.text, m.images, m.files, m.reply_to FROM pairs p
CROSS JOIN LATERAL (
    SELECT p.question AS position, p.opener AS role, p.request AS text, p.image_count::bigint AS images,
           p.file_count::bigint AS files, p.reply_to
    UNION ALL
    SELECT steer.cursor, 'steered', steer.text, steer.image_count::bigint, steer.file_count::bigint,
           steer.reply_to
    FROM (
        SELECT u.cursor, u.text, u.image_count, u.file_count, u.reply_to,
               sum(octet_length(u.text) + 32) OVER (ORDER BY e.cursor DESC) AS bytes
        FROM croffle.events e JOIN croffle.events u
          ON u.cursor = split_part(e.text, ':', 1)::bigint AND u.kind = 'user'
         AND u.session_id = $1 AND u.bot_id = p.bot_id AND u.actor_id = p.actor_id
         AND u.cursor > p.question AND u.cursor < e.cursor
        WHERE e.session_id = $1 AND e.bot_id = p.bot_id AND e.actor_id = p.actor_id
          AND e.kind = 'ai_steered' AND e.cursor > p.turn AND e.cursor < p.answer
    ) steer WHERE steer.bytes <= 65536
    UNION ALL
    SELECT p.answer, 'assistant', coalesce((
        SELECT string_agg(part.text, '' ORDER BY part.cursor) FROM (
            SELECT e.cursor, e.text FROM croffle.events e
            WHERE e.session_id = $1 AND e.bot_id = p.bot_id AND e.kind = 'assistant_part'
              AND e.cursor > p.turn AND e.cursor < p.answer
            ORDER BY e.cursor DESC LIMIT 9
        ) part
    ), '') || p.reply, coalesce((
        SELECT sum(e.image_count) FROM croffle.events e
        WHERE e.session_id = $1 AND e.bot_id = p.bot_id AND e.kind = 'assistant_images'
          AND e.cursor > p.turn AND e.cursor < p.answer
    ), 0), 0, 0
) m
UNION ALL
(SELECT turn, question, 'opening_user', request, image_count::bigint, file_count::bigint, reply_to
 FROM eligible WHERE $4 IS NULL AND opener = 'user' AND turn < (SELECT min(turn) FROM pairs)
 ORDER BY turn LIMIT 1)
ORDER BY turn DESC, event DESC
"#;

pub(super) async fn load(
    pool: &PgPool,
    session: i64,
    account: i64,
    through: i64,
    bot: Option<i64>,
) -> Result<Vec<Message>, Fault> {
    // A checkpoint doesn't need to fetch the six exchanges left verbatim.
    let (limit, skip) = match bot {
        None => (EARLIER, TAIL),
        Some(_) if through < 0 => (TAIL, 0),
        Some(_) => (EARLIER + TAIL, 0),
    };
    let mut messages: Vec<Message> = sqlx::query_as(TRANSCRIPT)
        .bind(session)
        .bind(account)
        .bind(through.max(0))
        .bind(bot)
        .bind(limit as i64)
        .bind(skip as i64)
        .fetch_all(pool)
        .await?;
    let answered = quote::answered(pool, session, messages.iter().map(|m| m.reply_to)).await?;
    for quote in &answered {
        let line = json_line(&quote.mark());
        for message in messages.iter_mut().filter(|m| m.reply_to == quote.cursor) {
            message.answers.clone_from(&line);
        }
    }
    Ok(messages)
}

pub(super) fn split(messages: &[Message]) -> (&[Message], &[Message]) {
    let recent = messages
        .chunk_by(|a, b| a.turn == b.turn)
        .take(TAIL)
        .map(<[Message]>::len)
        .sum();
    messages.split_at(recent)
}

/// Size inside a JSON string, including our escape of '<' so a message
/// cannot close a block or introduce another croffle tag.
fn cost(c: char) -> usize {
    match c {
        '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
        c if c == '<' || c < ' ' => 6,
        _ => c.len_utf8(),
    }
}

fn suffix(text: &str, budget: usize) -> Cow<'_, str> {
    let mut available = budget.saturating_sub('…'.len_utf8());
    for (index, c) in text.char_indices().rev() {
        let Some(left) = available.checked_sub(cost(c)) else {
            return Cow::Owned(format!("…{}", &text[index + c.len_utf8()..]));
        };
        available = left;
    }
    Cow::Borrowed(text)
}

/// One JSON line. Role names are constants from the query or the engine, and
/// the message it answers is JSON already.
struct Line<'a> {
    prefix: String,
    text: &'a str,
    bytes: usize,
}

impl<'a> Line<'a> {
    fn of(message: &'a Message) -> Self {
        let mut prefix = "{".to_owned();
        let Message { images, files, .. } = *message;
        for (what, count) in [("images", images), ("files", files)] {
            if count > 0 {
                prefix.push_str(&format!("\"{what}\":{count},"));
            }
        }
        if !message.answers.is_empty() {
            prefix.push_str(&format!("\"reply_to\":{},", message.answers));
        }
        let silent = message.role == "assistant" && images == 0 && message.text.trim().is_empty();
        let text = if silent { SILENT } else { &message.text };
        Self::new(prefix, &message.role, text)
    }

    fn new(mut prefix: String, role: &str, text: &'a str) -> Self {
        prefix.push_str(&format!("\"{role}\":"));
        // Check before cutting. Also covers credentials spanning reply parts.
        let text = if guard::check(text).is_ok() {
            text
        } else {
            guard::WITHHELD
        };
        Self {
            prefix,
            text,
            bytes: text.chars().map(cost).sum(),
        }
    }

    fn overhead(&self) -> usize {
        self.prefix.len() + "\"\"}\n".len()
    }

    fn minimum(&self) -> usize {
        self.overhead() + self.bytes.min(32)
    }

    fn push(self, out: &mut String, share: usize) {
        let text = if self.bytes <= share {
            Cow::Borrowed(self.text)
        } else {
            suffix(self.text, share)
        };
        out.push_str(&self.prefix);
        let quoted = serde_json::to_string(&text).expect("a JSON string");
        if quoted.contains('<') {
            out.push_str(&quoted.replace('<', "\\u003c"));
        } else {
            out.push_str(&quoted);
        }
        out.push_str("}\n");
    }
}

pub(super) fn summary(text: &str, budget: usize) -> String {
    let mut out = String::new();
    if !text.is_empty() {
        let line = Line::new("{".to_owned(), "summary", text);
        let share = budget.saturating_sub(line.overhead());
        if share >= '…'.len_utf8() {
            line.push(&mut out, share);
        }
    }
    out
}

/// Keep the newest whole exchanges, not just the last N event rows. Give
/// short messages their full text first, then split remaining space among
/// long ones, retaining their ends (especially the latest corrections).
pub(super) fn render(messages: &[Message], budget: usize) -> String {
    let mut lines = Vec::new();
    let mut remaining = budget;
    for turn in messages.chunk_by(|a, b| a.turn == b.turn) {
        // Reserve the question first; the rest starts with the answer and
        // the latest correction, if any. Never leave out that correction
        // while showing the answer it changed.
        let (question, rest) = turn.split_last().expect("nonempty turn");
        let question = Line::of(question);
        let Some(left) = remaining.checked_sub(question.minimum()) else {
            break;
        };
        remaining = left;
        let start = lines.len();
        for msg in rest {
            let line = Line::of(msg);
            let Some(left) = remaining.checked_sub(line.minimum()) else {
                break;
            };
            remaining = left;
            lines.push(line);
        }
        let kept = lines.len() - start;
        if kept < rest.len().min(2) {
            lines.truncate(start);
            break;
        }
        lines.push(question);
        if kept < rest.len() {
            break;
        }
    }
    let mut room = budget - lines.iter().map(Line::overhead).sum::<usize>();
    let mut sizes: Vec<_> = lines.iter().map(|line| line.bytes).collect();
    sizes.sort_unstable();
    let mut share = room;
    for (index, size) in sizes.iter().enumerate() {
        share = room / (sizes.len() - index);
        if *size > share {
            break;
        }
        room -= size;
    }
    let mut out = String::new();
    for line in lines.into_iter().rev() {
        line.push(&mut out, share);
    }
    out
}
