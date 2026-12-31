//! Which events of a chat belong to its messages up to one of them: what a
//! rewind (module `rewind`) keeps and a fork (module `fork`) copies.
//!
//! The order of the log alone does not tell. A message sent while a reply
//! runs is stored between the events of that reply, and one that waits comes
//! before the replies to those before it. So a turn goes with the message or
//! event it answers: it belongs to what comes before a message exactly when
//! it answers something before it, wherever its own events stand. A message
//! that a running reply took in ([`super`], `ai_steered`) splits that reply:
//! what the bot said and did up to there belongs to the time before.
//!
//! What a background command tells of itself (`job_state`) goes with the turn
//! that began it, also long after that ended.

use std::collections::HashMap;

use crate::db::PgPool;
use serde::Deserialize;
use sqlx::{Postgres, Transaction};

use super::{chunks, quote};
use crate::Fault;

/// Events of a session, oldest first, as far as [`Log::kept`] needs them.
#[derive(Clone, sqlx::FromRow)]
pub(super) struct Entry {
    pub(super) cursor: i64,
    pub(super) kind: String,
    pub(super) bot_id: i64,
    /// Of an `ai_started`, `ai_steered` and `job_state`; empty for any other.
    pub(super) text: String,
    /// Whether its text has a word.
    pub(super) worded: bool,
}

/// What a turn leaves in the log between its start and its ending. Anything
/// else that is stored meanwhile is not part of it.
const TURN: [&str; 20] = [
    "ai_delta",
    "ai_boundary",
    "ai_steered",
    "ai_fallback",
    "context_compacted",
    "ai_screen",
    "ai_tool",
    "result",
    "error",
    "approval_requested",
    "approval_approved",
    "approval_denied",
    "ask_requested",
    "ask_resolved",
    "assistant_images",
    "notice_sent",
    "friend_question",
    "assistant_part",
    "assistant",
    "ai_failed",
];
const CANCELLED: &str = "ai_cancelled";

fn ends(kind: &str) -> bool {
    matches!(kind, "assistant" | "ai_failed" | CANCELLED)
}

/// One AI turn of the session.
#[derive(Debug)]
pub(super) struct Turn {
    /// Cursor of its `ai_started`.
    pub(super) start: i64,
    bot: i64,
    /// Cursor of the event it answers, 0 when that is not in the log.
    question: i64,
    /// Cursor and kind of its ending, `None` while it runs.
    pub(super) ending: Option<(i64, String)>,
    /// The messages it took in: each `user` cursor, that of its `ai_steered`,
    /// and the offset in the reply, in UTF-16 code units.
    steered: Vec<(i64, i64, i64)>,
}

/// Up to where a chat is kept.
#[derive(Clone, Copy, Debug)]
pub(super) enum Until {
    /// All of it but turns that still run.
    End,
    /// What comes before the message at this cursor.
    Before(i64),
    /// The same and the message itself.
    Message(i64),
    /// The turn that began at this cursor, the last one kept.
    Turn(i64),
}

/// A reply that ends where it took in the first message that is not kept.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Cut {
    /// Cursor of its `ai_started`.
    pub(super) turn: i64,
    /// Cursor of its ending, which is not kept.
    pub(super) ending: i64,
    /// Where its text ends, in UTF-16 code units.
    pub(super) offset: i64,
}

/// What [`Log::kept`] finds.
pub(super) struct Kept {
    /// For each entry whether it is kept.
    pub(super) entries: Vec<bool>,
    pub(super) cuts: Vec<Cut>,
}

/// The events of a session with their turns.
pub(super) struct Log {
    pub(super) entries: Vec<Entry>,
    /// For each entry the place of its turn, if it is part of one.
    turn_of: Vec<Option<usize>>,
    pub(super) turns: Vec<Turn>,
    /// For each command the place of the turn that began it, `None` for one
    /// from before the first entry, and its first event.
    jobs: HashMap<i64, (Option<usize>, i64)>,
}

/// What [`Log`] reads of a `job_state` event.
#[derive(Deserialize)]
struct JobState {
    id: i64,
    state: String,
}

impl Entry {
    fn job(&self) -> Option<JobState> {
        if self.kind != "job_state" {
            return None;
        }
        serde_json::from_str(&self.text).ok()
    }

    /// Whether it tells that a background command still runs.
    pub(super) fn runs(&self) -> bool {
        self.kind == "job_state"
            && self
                .job()
                .is_none_or(|job| matches!(job.state.as_str(), "running" | "stopping"))
    }
}

/// The visible events of session `$1` from `$2` on.
const ENTRIES: &str = "\
    SELECT cursor, kind, bot_id, \
           CASE WHEN kind IN ('ai_started', 'ai_steered', 'job_state') \
               THEN text ELSE '' END AS text, \
           text ~ '\\S' AS worded \
    FROM croffle.events WHERE session_id = $1 AND cursor >= $2 ORDER BY cursor";

impl Log {
    /// All of `session`.
    pub(super) async fn whole(
        tx: &mut Transaction<'_, Postgres>,
        session: i64,
    ) -> Result<Self, Fault> {
        Self::from(tx, session, 0).await
    }

    /// As much of `session` as [`Until::Before`] the message at `cursor`
    /// needs: from the oldest turn on that may still have run then.
    pub(super) async fn around(
        tx: &mut Transaction<'_, Postgres>,
        session: i64,
        cursor: i64,
    ) -> Result<Self, Fault> {
        let from: Option<i64> = sqlx::query_scalar(
            "SELECT min(last) FROM ( \
                 SELECT max(cursor) AS last FROM croffle.events \
                 WHERE session_id = $1 AND kind = 'ai_started' AND cursor < $2 GROUP BY bot_id \
             ) t",
        )
        .bind(session)
        .bind(cursor)
        .fetch_one(&mut **tx)
        .await?;
        Self::from(tx, session, from.unwrap_or(cursor)).await
    }

    async fn from(
        tx: &mut Transaction<'_, Postgres>,
        session: i64,
        cursor: i64,
    ) -> Result<Self, Fault> {
        let entries = sqlx::query_as(ENTRIES)
            .bind(session)
            .bind(cursor)
            .fetch_all(&mut **tx)
            .await?;
        Ok(Self::new(entries))
    }

    fn new(entries: Vec<Entry>) -> Self {
        let mut turns: Vec<Turn> = Vec::new();
        let mut turn_of = Vec::with_capacity(entries.len());
        // A bot runs one turn of a chat at a time.
        let mut open: HashMap<i64, usize> = HashMap::new();
        let mut asked = 0;
        let mut jobs = HashMap::new();
        for entry in &entries {
            let place = match entry.kind.as_str() {
                "ai_started" => {
                    turns.push(Turn {
                        start: entry.cursor,
                        bot: entry.bot_id,
                        // Without text it answers the message right before.
                        question: entry.text.parse().unwrap_or(asked),
                        ending: None,
                        steered: Vec::new(),
                    });
                    open.insert(entry.bot_id, turns.len() - 1);
                    Some(turns.len() - 1)
                }
                kind if TURN.contains(&kind) || kind == CANCELLED => {
                    let place = open.get(&entry.bot_id).copied();
                    if let Some(turn) = place.map(|place| &mut turns[place]) {
                        if ends(kind) {
                            turn.ending = Some((entry.cursor, entry.kind.clone()));
                            open.remove(&entry.bot_id);
                        } else if kind == "ai_steered"
                            && let Some((user, offset)) = entry.text.split_once(':')
                            && let (Ok(user), Ok(offset)) = (user.parse(), offset.parse())
                        {
                            turn.steered.push((user, entry.cursor, offset));
                        }
                    }
                    place
                }
                kind => {
                    if kind == "user" {
                        asked = entry.cursor;
                    } else if let Some(job) = entry.job() {
                        let turn = open.get(&entry.bot_id).copied();
                        if job.state != "running" {
                            // Without its start it began before all of this.
                            jobs.entry(job.id).or_insert((None, entry.cursor));
                        } else if turn.is_some() {
                            jobs.entry(job.id).or_insert((turn, entry.cursor));
                        }
                    }
                    None
                }
            };
            turn_of.push(place);
        }
        Self {
            entries,
            turn_of,
            turns,
            jobs,
        }
    }

    /// The turn of bot `bot` that had the event at `cursor`.
    pub(super) fn turn_at(&self, bot: i64, cursor: i64) -> Option<&Turn> {
        self.turns
            .iter()
            .rfind(|turn| turn.bot == bot && turn.start <= cursor)
    }

    /// The turn of the entry at `at`, if it is part of one.
    pub(super) fn turn(&self, at: usize) -> Option<&Turn> {
        self.turn_of[at].map(|place| &self.turns[place])
    }

    /// What is kept up to `until`; never anything of a turn that still runs.
    pub(super) fn kept(&self, until: Until) -> Kept {
        // The last question, and how late turns to that same one may end.
        let (question, message, last) = match until {
            Until::End => (i64::MAX, i64::MAX, i64::MAX),
            Until::Before(cursor) => (cursor, cursor - 1, 0),
            Until::Message(cursor) => (cursor, cursor, 0),
            Until::Turn(start) => self
                .turns
                .iter()
                .find(|turn| turn.start == start)
                .and_then(|turn| Some((turn.question, turn.question, turn.ending.as_ref()?.0)))
                .unwrap_or_default(),
        };
        let mut cuts = Vec::new();
        // For each turn the cursor before which its events are kept.
        let ends: Vec<i64> = self
            .turns
            .iter()
            .map(|turn| {
                let Some((ending, _)) = &turn.ending else {
                    return 0;
                };
                if turn.question > question || (turn.question == question && *ending > last) {
                    return 0;
                }
                let split = match until {
                    Until::Before(cursor) | Until::Message(cursor) => {
                        turn.steered.iter().find(|(user, ..)| *user == cursor)
                    }
                    Until::End | Until::Turn(_) => None,
                };
                let Some(&(_, at, offset)) = split else {
                    return i64::MAX;
                };
                cuts.push(Cut {
                    turn: turn.start,
                    ending: *ending,
                    offset,
                });
                at
            })
            .collect();
        let taken_in = |user: i64| {
            self.turns.iter().zip(&ends).any(|(turn, end)| {
                turn.steered
                    .iter()
                    .any(|(steered, at, _)| *steered == user && at < end)
            })
        };
        let entries = self
            .entries
            .iter()
            .zip(&self.turn_of)
            .map(|(entry, turn)| match turn {
                Some(place) => entry.cursor < ends[*place],
                None if entry.kind == "user" => entry.cursor <= message || taken_in(entry.cursor),
                None => match entry.job().and_then(|job| self.jobs.get(&job.id)) {
                    Some((Some(place), first)) => *first < ends[*place],
                    Some((None, _)) => true,
                    None => entry.cursor <= message.max(last),
                },
            })
            .collect();
        Kept { entries, cuts }
    }
}

/// The ending of a reply that is cut at `cut`, as the kinds and texts of the
/// events in its place: the text of a finished one up to there, or how
/// another ended.
pub(super) async fn ending(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    cut: &Cut,
) -> Result<Vec<(&'static str, String)>, Fault> {
    let (kind, text): (String, String) = sqlx::query_as(
        "SELECT e.kind, coalesce(( \
             SELECT string_agg(p.text, '' ORDER BY p.cursor) FROM croffle.events p \
             WHERE e.kind = 'assistant' AND p.session_id = $1 AND p.bot_id = e.bot_id \
               AND p.kind = 'assistant_part' AND p.cursor > $2 AND p.cursor < $3), '') || e.text \
         FROM croffle.events e WHERE e.cursor = $3",
    )
    .bind(session)
    .bind(cut.turn)
    .bind(cut.ending)
    .fetch_one(&mut **tx)
    .await?;
    Ok(match kind.as_str() {
        "assistant" => {
            let text = &text[..quote::byte(&text, cut.offset)];
            let mut parts: Vec<_> = chunks(text)
                .map(|part| ("assistant_part", part.to_owned()))
                .collect();
            match parts.last_mut() {
                Some(last) => last.0 = "assistant",
                None => parts.push(("assistant", String::new())),
            }
            parts
        }
        CANCELLED => vec![(CANCELLED, text)],
        _ => vec![("ai_failed", text)],
    })
}

/// Stores what [`ending`] found for the turn `turn` of `session`, copied
/// from the event at `origin`, whose bot, device and time it keeps. The
/// caller holds the log ([`crate::events::lock`]). Answers the last cursor.
pub(super) async fn close(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    origin: i64,
    parts: Vec<(&'static str, String)>,
) -> Result<i64, Fault> {
    let mut last = 0;
    for (kind, text) in parts {
        last = sqlx::query_scalar(
            "INSERT INTO croffle.event_records \
                 (actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms, origin) \
             SELECT o.actor_id, $2, o.bot_id, $3, 0, $4, o.created_at_ms, \
                    CASE WHEN o.origin > 0 THEN o.origin ELSE o.cursor END \
             FROM croffle.event_records o WHERE o.cursor = $1 RETURNING cursor",
        )
        .bind(origin)
        .bind(kind)
        .bind(session)
        .bind(text)
        .fetch_one(&mut **tx)
        .await?;
    }
    Ok(last)
}

/// SQL condition that messages of the chat `s` can be taken back and the chat
/// forked: one that only a channel or a connected app talks in has another
/// side, which would not know.
macro_rules! own_chat {
    () => {
        "NOT s.channel_only AND NOT s.connected_app AND NOT EXISTS ( \
             SELECT 1 FROM croffle.connect_grants g WHERE g.session_id = s.id)"
    };
}
pub(super) use own_chat;

/// `Invalid` unless `session` is such a chat.
pub(super) async fn check(pool: &PgPool, session: i64) -> Result<(), Fault> {
    let own: bool = sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM croffle.sessions s WHERE s.id = $1 AND ",
        own_chat!(),
        ")"
    ))
    .bind(session)
    .fetch_one(pool)
    .await?;
    if own { Ok(()) } else { Err(Fault::Invalid) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A log of `(cursor, kind, bot, text)`.
    fn log(events: &[(i64, &str, i64, &str)]) -> Log {
        Log::new(
            events
                .iter()
                .map(|&(cursor, kind, bot_id, text)| Entry {
                    cursor,
                    kind: kind.to_owned(),
                    bot_id,
                    text: text.to_owned(),
                    worded: true,
                })
                .collect(),
        )
    }

    fn kept(log: &Log, until: Until) -> Vec<i64> {
        log.entries
            .iter()
            .zip(log.kept(until).entries)
            .filter_map(|(entry, kept)| kept.then_some(entry.cursor))
            .collect()
    }

    /// Messages 1, 4 and 5 arrive while the reply to 1 runs; 4 and 5 wait.
    fn waiting() -> Log {
        log(&[
            (1, "user", 7, ""),
            (2, "ai_started", 7, ""),
            (3, "ai_delta", 7, ""),
            (4, "user", 7, ""),
            (5, "user", 7, ""),
            (6, "ai_delta", 7, ""),
            (7, "assistant", 7, ""),
            (8, "ai_started", 7, "4"),
            (9, "assistant", 7, ""),
            (10, "ai_started", 7, "5"),
            (11, "assistant", 7, ""),
        ])
    }

    #[test]
    fn replies_go_with_the_message_they_answer() {
        let log = waiting();
        assert_eq!(kept(&log, Until::Before(4)), [1, 2, 3, 6, 7]);
        assert_eq!(kept(&log, Until::Before(5)), [1, 2, 3, 4, 6, 7, 8, 9]);
        assert_eq!(kept(&log, Until::Message(4)), [1, 2, 3, 4, 6, 7]);
        assert_eq!(kept(&log, Until::Turn(2)), [1, 2, 3, 6, 7]);
        assert_eq!(kept(&log, Until::Turn(8)), [1, 2, 3, 4, 6, 7, 8, 9]);
        assert_eq!(kept(&log, Until::End).len(), 11);
        assert!(kept(&log, Until::Before(1)).is_empty());
    }

    #[test]
    fn native_compaction_follows_its_turn_across_a_waiting_message() {
        let log = log(&[
            (1, "user", 7, ""),
            (2, "ai_started", 7, ""),
            (3, "user", 7, ""),
            (4, "context_compacted", 7, ""),
            (5, "assistant", 7, ""),
            (6, "ai_started", 7, "3"),
            (7, "assistant", 7, ""),
        ]);
        assert_eq!(kept(&log, Until::Before(3)), [1, 2, 4, 5]);
        assert!(kept(&log, Until::Before(1)).is_empty());
    }

    #[test]
    fn a_reply_is_cut_where_it_took_the_message_in() {
        let log = log(&[
            (1, "user", 7, ""),
            (2, "ai_started", 7, ""),
            (3, "user", 7, ""),
            (4, "ai_delta", 7, ""),
            (5, "ai_steered", 7, "3:12"),
            (6, "ai_delta", 7, ""),
            (7, "assistant", 7, ""),
        ]);
        let before = log.kept(Until::Before(3));
        assert_eq!(kept(&log, Until::Before(3)), [1, 2, 4]);
        let cut = Cut {
            turn: 2,
            ending: 7,
            offset: 12,
        };
        assert_eq!(before.cuts, [cut]);
        assert!(log.kept(Until::Before(1)).cuts.is_empty());
        // The whole reply has the message that it took in.
        assert_eq!(kept(&log, Until::Turn(2)), [1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn a_command_goes_with_the_turn_that_began_it() {
        let state = |id: i64, state: &str| format!(r#"{{"id":{id},"state":"{state}"}}"#);
        let log = log(&[
            (1, "user", 7, ""),
            (2, "ai_started", 7, ""),
            (3, "job_state", 7, &state(1, "running")),
            (4, "assistant", 7, ""),
            (5, "user", 7, ""),
            (6, "ai_started", 7, ""),
            (7, "job_state", 7, &state(2, "running")),
            (8, "job_state", 7, &state(1, "succeeded")),
            (9, "job_state", 7, &state(9, "failed")),
            (10, "assistant", 7, ""),
            (11, "job_state", 7, &state(2, "succeeded")),
        ]);
        // 9 began before what was loaded.
        assert_eq!(kept(&log, Until::Before(5)), [1, 2, 3, 4, 8, 9]);
        assert!(log.entries[2].runs() && !log.entries[7].runs());
    }

    #[test]
    fn a_group_and_a_running_turn() {
        // 1 is for bots 7 and 8; 7 ends first and 8 still runs.
        let log = log(&[
            (1, "user", 7, ""),
            (2, "ai_started", 7, "1"),
            (3, "ai_started", 8, "1"),
            (4, "ai_delta", 8, ""),
            (5, "assistant", 7, ""),
            (6, "ai_delta", 8, ""),
        ]);
        assert_eq!(kept(&log, Until::Turn(2)), [1, 2, 5]);
        assert_eq!(kept(&log, Until::End), [1, 2, 5]);
        assert_eq!(log.turn_at(8, 6).map(|turn| turn.start), Some(3));
        assert!(log.turn_at(8, 6).expect("a turn").ending.is_none());
    }
}
