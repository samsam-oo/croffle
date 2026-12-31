//! What rooms show without storing it, between linked servers: who hears a
//! signal of ours, and which signals of a peer count. A signal that may not
//! be sent is dropped without a word; it never ends the link.

use std::collections::HashMap;

use serde_json::Value;
use tokio::time::{Duration, Instant};

use crate::db::PgPool;
use crate::people::live::{Live, Signal};
use crate::people::{MAX_TEXT, reads, valid_id};
use crate::{Fault, guard};

/// The feature a server announces that takes these signals.
pub(super) const FEATURE: &str = "live";
/// Signals one link may bring at once, and per second after that.
const BURST: f64 = 80.0;
const RATE: f64 = 40.0;
/// Most answers one link shows at the same time.
const MAX_ANSWERS: usize = 32;
/// An answer without a word for this long is no longer shown by any page.
const STALE: Duration = Duration::from_secs(60);

/// The servers that may hear `signal`: those with someone active in its open
/// room, if its author is an active member from here and they take signals.
/// Nobody else in a private chat with a friend's bot sees typing or marks.
pub(super) async fn audience(pool: &PgPool, signal: &Signal) -> Result<Vec<String>, Fault> {
    let (Signal::Typing { room, author }
    | Signal::Read { room, author, .. }
    | Signal::Part { room, author, .. }
    | Signal::Gone { room, author, .. }) = signal;
    let answer = matches!(signal, Signal::Part { .. } | Signal::Gone { .. });
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT p.domain FROM croffle.local_rooms r \
         JOIN croffle.local_members a ON a.room = r.id AND a.user_id = $2 AND NOT a.departed \
         JOIN croffle.users u ON u.id = a.user_id AND NOT u.suspended \
         JOIN croffle.local_members m ON m.room = r.id AND NOT m.departed \
         JOIN croffle.remote_people p ON p.id = m.user_id \
         JOIN croffle.federation_sent s ON s.domain = p.domain AND $4 = ANY(s.features) \
         WHERE r.id = $1 AND r.status = 'active' AND ($3 OR r.timeline->>'direct' IS NULL)",
    )
    .bind(room)
    .bind(author)
    .bind(answer)
    .bind(FEATURE)
    .fetch_all(pool)
    .await?)
}

/// The answers a link brings, and how much more it may bring now.
pub(super) struct Shown {
    answers: HashMap<(String, i64), Answer>,
    allowance: f64,
    counted: Instant,
}

struct Answer {
    room: String,
    author: String,
    /// The author's seat when the question was last found open. Any change of
    /// the room or its audience moves it.
    version: i64,
    /// Everything so far: a credential can be split between parts.
    text: String,
    /// It carried a credential; nothing more of it is shown.
    refused: bool,
    heard: Instant,
}

impl Default for Shown {
    fn default() -> Self {
        Self {
            answers: HashMap::new(),
            allowance: BURST,
            counted: Instant::now(),
        }
    }
}

impl Shown {
    fn allowed(&mut self) -> bool {
        let passed = self.counted.elapsed().as_secs_f64();
        self.counted = Instant::now();
        self.allowance = (self.allowance + passed * RATE).min(BURST);
        if self.allowance < 1.0 {
            return false;
        }
        self.allowance -= 1.0;
        true
    }

    /// Passes a signal of `peer` to the pages here if it may send it.
    pub(super) async fn take(
        &mut self,
        pool: &PgPool,
        live: &Live,
        peer: &str,
        signal: Value,
    ) -> Result<(), Fault> {
        // A newer peer may have kinds this version does not know.
        let Ok(signal) = serde_json::from_value::<Signal>(signal) else {
            return Ok(());
        };
        if !self.allowed() {
            return Ok(());
        }
        match &signal {
            Signal::Typing { room, author } => {
                if speaks(pool, peer, room, author).await? {
                    live.receive(signal);
                }
            }
            Signal::Read { room, author, seq } => {
                if *seq > 0 && speaks(pool, peer, room, author).await? {
                    reads::hear(pool, live, room.clone(), author.clone(), *seq).await?;
                }
            }
            Signal::Part { .. } => self.part(pool, live, peer, signal).await?,
            Signal::Gone {
                room,
                question,
                author,
                bot,
            } => {
                let key = (question.clone(), *bot);
                if self
                    .answers
                    .get(&key)
                    .is_some_and(|shown| shown.room == *room && shown.author == *author)
                {
                    self.answers.remove(&key);
                    live.receive(signal);
                }
            }
        }
        Ok(())
    }

    async fn part(
        &mut self,
        pool: &PgPool,
        live: &Live,
        peer: &str,
        signal: Signal,
    ) -> Result<(), Fault> {
        let Signal::Part {
            room,
            question,
            author,
            bot,
            at,
            text,
        } = &signal
        else {
            return Ok(());
        };
        if ![room, question, author].into_iter().all(|id| valid_id(id))
            || text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Ok(());
        }
        let Some(version) = seat(pool, peer, room, author).await? else {
            return Ok(());
        };
        let key = (question.clone(), *bot);
        let known = self
            .answers
            .get(&key)
            .is_some_and(|a| a.room == *room && a.author == *author && a.version == version);
        if !known && !open(pool, room, question, author, *bot).await? {
            self.answers.remove(&key);
            return Ok(());
        }
        if !self.answers.contains_key(&key) {
            self.answers
                .retain(|_, answer| answer.heard.elapsed() < STALE);
            if self.answers.len() >= MAX_ANSWERS {
                return Ok(());
            }
        }
        let answer = self.answers.entry(key).or_insert_with(|| Answer {
            room: room.clone(),
            author: author.clone(),
            version,
            text: String::new(),
            refused: false,
            heard: Instant::now(),
        });
        answer.version = version;
        answer.heard = Instant::now();
        if *at == 0 {
            answer.text.clear();
        }
        // After a lost part the rest makes no sense and cannot be checked.
        if answer.refused
            || usize::try_from(*at) != Ok(answer.text.len())
            || answer.text.len() + text.len() > MAX_TEXT
        {
            return Ok(());
        }
        answer.text.push_str(text);
        if guard::check_shown(&answer.text).is_err() {
            answer.refused = true;
            answer.text.clear();
            live.receive(Signal::Gone {
                room: room.clone(),
                question: question.clone(),
                author: author.clone(),
                bot: *bot,
            });
            return Ok(());
        }
        live.receive(signal);
        Ok(())
    }

    /// The link is gone, and with it the rest of what it was showing.
    pub(super) fn end(self, live: &Live) {
        for ((question, bot), answer) in self.answers {
            if !answer.refused {
                live.receive(Signal::Gone {
                    room: answer.room,
                    question,
                    author: answer.author,
                    bot,
                });
            }
        }
    }
}

/// The state of the seat of `author` in an open room, if `peer` is the server
/// that speaks for that person.
async fn seat(pool: &PgPool, peer: &str, room: &str, author: &str) -> Result<Option<i64>, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT m.version FROM croffle.local_rooms r \
         JOIN croffle.local_members m ON m.room = r.id AND m.user_id = $2 AND NOT m.departed \
         JOIN croffle.remote_people p ON p.id = m.user_id AND p.domain = $3 \
         WHERE r.id = $1 AND r.status = 'active'",
    )
    .bind(room)
    .bind(author)
    .bind(peer)
    .fetch_optional(pool)
    .await?)
}

/// Whether typing and marks of `author` count: not in a private chat with a
/// friend's bot.
async fn speaks(pool: &PgPool, peer: &str, room: &str, author: &str) -> Result<bool, Fault> {
    if !valid_id(room) || !valid_id(author) || seat(pool, peer, room, author).await?.is_none() {
        return Ok(false);
    }
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM croffle.local_rooms WHERE id = $1 AND timeline->>'direct' IS NULL)",
    )
    .bind(room)
    .fetch_one(pool)
    .await?)
}

/// Whether `question` still waits for exactly this bot of `author`, and whoever
/// asked is still there.
async fn open(
    pool: &PgPool,
    room: &str,
    question: &str,
    author: &str,
    bot: i64,
) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM croffle.local_rooms r \
         JOIN croffle.local_members m ON m.room = r.id AND m.user_id = $3 AND $4 = ANY(m.bot_ids) \
         CROSS JOIN LATERAL jsonb_array_elements(croffle.room_document(r.timeline, r.past)->'messages') q(msg) \
         JOIN croffle.local_members a ON a.room = r.id AND a.user_id = q.msg->>'author' AND NOT a.departed \
         WHERE r.id = $1 AND q.msg->>'id' = $2 AND q.msg->>'kind' = 'message' AND q.msg->>'target' = $3 \
           AND CASE WHEN q.msg ? 'target_bot' THEN (q.msg->>'target_bot')::bigint = $4 \
                    ELSE cardinality(m.bot_ids) = 1 END \
           AND NOT EXISTS (SELECT FROM jsonb_array_elements(croffle.room_document(r.timeline, r.past)->'messages') o(msg) \
                           WHERE o.msg->>'reply_to' = $2))",
    )
    .bind(room)
    .bind(question)
    .bind(author)
    .bind(bot)
    .fetch_one(pool)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_link_brings_a_bounded_number_of_signals() {
        let mut shown = Shown::default();
        let taken = (0..1000).filter(|_| shown.allowed()).count();
        assert!((80..120).contains(&taken), "{taken}");
    }
}
