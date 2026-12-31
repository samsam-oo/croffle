//! Where checked facts go, and how the bot's notes stay short: MEMORY, the
//! topic documents it points to, and the archive of notes that no longer
//! hold. Nothing here runs a model.
//!
//! [`apply`] files the facts and moves of one review; [`sweep`] tidies each
//! bot's notes every [`SWEEP`], also when nobody chats, unless the `memory`
//! switch of its [`settings::Learning`] is off. Both work on whole
//! lines, in one transaction that first locks every document it may change
//! and writes through `documents::review_write`:
//!
//! - A note is one list item, `- <text> (until YYYY-MM-DD) (#<source>)`, the
//!   deadline only when it has one. Several replies are cited together,
//!   e.g. `(#1, #2)`. A fact without a topic is a note in
//!   MEMORY, one with a topic a note in that topic's document, to which
//!   MEMORY points once: `- <Topic>: (doc <id>) (#<source>)`.
//! - Topic and archive documents carry the metadata
//!   `{"kind": "topic" | "archive", "learned": true}`. A topic is found
//!   again by title or alias, so renaming it is fine; without that metadata,
//!   or once archived, it is left alone and a new one is started. A document
//!   of [`PART_BYTES`] is continued in a new one that links to it.
//! - A replaced or expired note moves to the archive exactly as it was,
//!   below a line saying when, why, and from where.
//! - Above [`MEMORY_BYTES`] the oldest notes move to the topic [`EARLIER`].
//!   Text is never cut.
//!
//! Cleanup touches only lines the review wrote: outside code, with nothing
//! nested below, and citing only recorded sources of MEMORY. Any other line
//! changes only when a fact names it as replaced or a move names it.

mod strength;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::time::Duration;

use crate::db::PgPool;
use crate::documents::reply;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgExecutor, Postgres, Transaction};

use super::{Actor, newest};
use crate::Fault;
use crate::documents::{MAX_CONTENT_BYTES, authorize, review_write, search};
use crate::events::Events;
use crate::settings;

/// Size above which MEMORY's oldest notes are filed elsewhere.
const MEMORY_BYTES: usize = 6000;
/// Room kept for notes in a MEMORY that is mostly the user's own text.
const NOTES_BYTES: usize = 1024;
/// Most links the store takes for MEMORY.
const MAX_LINKS: usize = 256;
/// Most sources the store takes per write.
pub(super) const MAX_SOURCES: usize = 64;
/// Longest title, in characters, and most aliases the store takes.
const MAX_TITLE: usize = 180;
const MAX_ALIASES: usize = 16;
/// Size from which a stored document is continued in a new one. A large
/// batch of whole lines can also fill a part within a single review.
const PART_BYTES: usize = 24 * 1024;
/// How often each bot's notes are tidied, and when again after a failure or
/// while the bot is busy.
const SWEEP: Duration = Duration::from_secs(60 * 60);
const RETRY: Duration = Duration::from_secs(15 * 60);
/// Most bots tidied per call of [`sweep`], and most topics with expired
/// notes tidied per bot.
const SWEEP_BOTS: usize = 8;
const SWEEP_TOPICS: i64 = 32;
/// Topic of the notes that MEMORY had no room for.
const EARLIER: &str = "Earlier notes";
const ARCHIVE: &str = "Archived notes";

/// A checked fact to keep.
pub(super) struct Fact {
    /// Distinct reply cursors of the turns it comes from, at least one.
    pub(super) sources: Vec<i64>,
    /// One line, without bullet or citation.
    pub(super) text: String,
    /// Subject whose document takes it; MEMORY without one.
    pub(super) topic: Option<String>,
    /// Last day it holds, `YYYY-MM-DD` in UTC.
    pub(super) until: Option<String>,
    /// The line of MEMORY that it replaces.
    pub(super) replaces: Option<String>,
    /// Confidence and importance of a Dream pattern, never a correction.
    pub(super) strength: Option<(f64, f64)>,
    /// Exact equivalent MEMORY lines named by Dream, checked again on filing.
    pub(super) merge: Vec<String>,
}

/// A line of MEMORY to move into the document of a topic.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Move {
    pub(super) line: String,
    pub(super) topic: String,
}

/// Files `facts` and `moves` of a review of the turns `sources` for `bot`.
/// `memory` is the MEMORY Document the review saw; [`Fault::Conflict`] when
/// it has changed since. The caller has authorized `actor` in `tx`, commits,
/// and notifies.
pub(super) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    actor: Actor,
    memory: &Value,
    facts: &[Fact],
    moves: &[Move],
    sources: &[i64],
) -> Result<(), Fault> {
    let topics = facts
        .iter()
        .filter_map(|fact| fact.topic.as_deref())
        .chain(moves.iter().map(|line| line.topic.as_str()))
        .map(lower)
        .collect();
    let patterns = facts.iter().any(|fact| fact.strength.is_some());
    let mut shelf = Shelf::open(tx, bot, topics, false, patterns, sources).await?;
    if shelf.memory.stored.map(|(_, version)| version) != memory["version"].as_i64() {
        return Err(Fault::Conflict);
    }
    shelf.memory.sources.extend(sources);
    shelf.merge(facts, moves);
    shelf.finish(tx, bot, actor).await?;
    Ok(())
}

/// Tidies the notes of the bots that are due, at most [`SWEEP_BOTS`].
/// Costs one small query when none is.
pub(super) async fn sweep(pool: &PgPool, events: &Events) -> Result<(), Fault> {
    for _ in 0..SWEEP_BOTS {
        let mut tx = pool.begin().await?;
        // A bot under review waits: its MEMORY must not change meanwhile.
        let due: Option<i64> = sqlx::query_scalar(
            "SELECT bot_id FROM croffle.idle_reviews \
             WHERE sweep_at <= now() AND (claim IS NULL OR claim_expires < now()) \
             ORDER BY sweep_at, bot_id LIMIT 1 FOR UPDATE SKIP LOCKED",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some(bot) = due else {
            return Ok(());
        };
        match tidy(pool, &mut tx, bot).await {
            Ok(changed) => {
                postpone(&mut *tx, bot, SWEEP).await?;
                tx.commit().await?;
                if changed {
                    events.notify();
                }
            }
            Err(fault) => {
                tx.rollback().await?;
                tracing::info!(
                    bot.id = bot,
                    idle.fault = fault.code(),
                    "memory cleanup deferred"
                );
                postpone(pool, bot, RETRY).await?;
            }
        }
    }
    Ok(())
}

async fn postpone(db: impl PgExecutor<'_>, bot: i64, delay: Duration) -> Result<(), Fault> {
    sqlx::query(
        "UPDATE croffle.idle_reviews SET sweep_at = now() + make_interval(secs => $2) \
         WHERE bot_id = $1",
    )
    .bind(bot)
    .bind(delay.as_secs_f64())
    .execute(db)
    .await?;
    Ok(())
}

/// Tidies the notes of `bot` unless its memory is off; `true` when a
/// document changed. The caller has locked the bot's `idle_reviews` row in
/// `tx`, which a change of the switch writes too, so the switch cannot turn
/// before `tx` ends.
async fn tidy(pool: &PgPool, tx: &mut Transaction<'_, Postgres>, bot: i64) -> Result<bool, Fault> {
    let policy = settings::learning(&mut **tx, bot).await?;
    if !policy.memory {
        return Ok(false);
    }
    let Some((source, device)) = newest(&mut **tx, bot).await? else {
        return Ok(false);
    };
    let actor = Actor::Idle {
        device,
        source,
        memory: true,
    };
    authorize(pool, tx, bot, actor).await?;
    let mut shelf = Shelf::open(tx, bot, Vec::new(), true, policy.dream, &[]).await?;
    shelf.finish(tx, bot, actor).await
}

/// The documents one write may change, all locked.
struct Shelf {
    /// Today in UTC, `YYYY-MM-DD`.
    today: String,
    memory: Page,
    /// Topic and archive documents, oldest first, then new ones.
    pages: Vec<Page>,
    /// Cited cursors that are recorded sources of MEMORY, and whether
    /// another document may still cite them as its own sources.
    known: HashMap<i64, bool>,
    /// Speaker of each Discord citation. A direct chat has no entry.
    discord: HashMap<i64, String>,
}

impl Shelf {
    /// Locks and reads MEMORY, the newest document of each of `topics`
    /// ([`lower`]), of [`EARLIER`], and of the archive, and with `expired`
    /// also topics that hold expired notes. No write may come before it in
    /// `tx`: a write takes the event log's lock, which others take after a
    /// document's.
    async fn open(
        tx: &mut Transaction<'_, Postgres>,
        bot: i64,
        mut topics: Vec<String>,
        expired: bool,
        decay: bool,
        sources: &[i64],
    ) -> Result<Self, Fault> {
        type Row = (i64, i64, String, Vec<String>, bool, String);
        let (id, version, content, today): (i64, i64, String, String) = sqlx::query_as(
            "SELECT d.id, d.version, d.content, \
                    to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD') \
             FROM croffle.bot_contexts c \
             JOIN croffle.documents d ON d.id = c.memory_document_id \
             WHERE c.bot_id = $1 FOR NO KEY UPDATE OF d",
        )
        .bind(bot)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Fault::Unavailable)?;
        // Read under the lock, so no link added meanwhile is lost.
        let links: Vec<i64> = sqlx::query_scalar(
            "SELECT target_id FROM croffle.document_links WHERE source_id = $1 \
             ORDER BY target_id",
        )
        .bind(id)
        .fetch_all(&mut **tx)
        .await?;
        topics.push(lower(EARLIER));
        let rows: Vec<Row> = sqlx::query_as(
            "WITH live AS (\
                 SELECT d.id, d.title, d.aliases, d.content, \
                        d.metadata->>'kind' = 'archive' AS archive \
                 FROM croffle.documents d \
                 WHERE d.bot_id = $1 AND d.metadata @> '{\"learned\": true}' \
                   AND (d.metadata->>'kind' = 'archive' OR (d.metadata->>'kind' = 'topic' \
                        AND d.status NOT IN ('archived', 'superseded')))\
             ) \
             SELECT d.id, d.version, d.title, d.aliases, d.metadata->>'kind' = 'archive', \
                    d.content \
             FROM croffle.documents d WHERE d.id IN (\
                 SELECT max(l.id) FROM live l WHERE l.archive \
                 UNION \
                 SELECT max(l.id) FROM unnest($2::text[]) AS n (name) \
                 JOIN live l ON NOT l.archive AND (lower(l.title) = n.name OR EXISTS (\
                     SELECT 1 FROM unnest(l.aliases) AS a WHERE lower(a) = n.name)) \
                 GROUP BY n.name \
                 UNION \
                 (SELECT l.id FROM live l WHERE $3 AND NOT l.archive AND (EXISTS (\
                     SELECT 1 FROM regexp_matches(l.content, $4, 'g') AS m (hit) \
                     WHERE m.hit[1] < $5) OR ($7 AND EXISTS (\
                     SELECT 1 FROM croffle.dream_strength s WHERE s.bot_id = $1 \
                     AND s.document_id = l.id AND croffle.dream_faded(s)))) \
                  ORDER BY l.id LIMIT $6)) \
             ORDER BY d.id FOR NO KEY UPDATE OF d",
        )
        .bind(bot)
        .bind(&topics)
        .bind(expired)
        .bind(r"\(until (\d{4}-\d{2}-\d{2})\) \(#")
        .bind(&today)
        .bind(SWEEP_TOPICS)
        .bind(decay)
        .fetch_all(&mut **tx)
        .await?;

        let mut memory = Page::stored(Kind::Memory, (id, version), content);
        memory.linked = links.len();
        memory.links = links;
        let pages: Vec<Page> = rows
            .into_iter()
            .map(|(id, version, title, aliases, archive, content)| {
                let kind = if archive { Kind::Archive } else { Kind::Topic };
                let mut page = Page::stored(kind, (id, version), content);
                page.title = title;
                page.aliases = aliases;
                page
            })
            .collect();
        let cited: Vec<i64> = pages
            .iter()
            .filter(|page| page.kind == Kind::Topic)
            .chain([&memory])
            .flat_map(|page| &page.lines)
            .filter_map(|line| note(line))
            .flat_map(|note| note.cited)
            .collect::<BTreeSet<i64>>()
            .into_iter()
            .collect();
        // A note stays one of the review's when its source was taken back,
        // but nothing new may cite that.
        let rows: Vec<(i64, bool, Option<String>)> = sqlx::query_as(concat!(
            "SELECT s.event_cursor, coalesce(",
            reply!("e"),
            ", false), dt.sender FROM ( \
                 SELECT event_cursor FROM croffle.document_sources \
                 WHERE document_id = $1 AND event_cursor = ANY($2) \
                 UNION SELECT unnest($3::bigint[])) s \
             LEFT JOIN croffle.events e ON e.cursor = s.event_cursor \
             LEFT JOIN croffle.discord_turns dt ON dt.reply_cursor = s.event_cursor",
        ))
        .bind(id)
        .bind(&cited)
        .bind(sources)
        .fetch_all(&mut **tx)
        .await?;
        let mut known = HashMap::with_capacity(rows.len());
        let mut discord = HashMap::new();
        for (source, citable, sender) in rows {
            known.insert(source, citable);
            if let Some(sender) = sender {
                discord.insert(source, sender);
            }
        }
        let mut shelf = Self {
            today,
            memory,
            pages,
            known,
            discord,
        };
        shelf.load_strength(tx, bot, decay).await?;
        Ok(shelf)
    }

    /// Puts `facts` and `moves` where they belong.
    fn merge(&mut self, facts: &[Fact], moves: &[Move]) {
        for fact in facts {
            // A deadline or citation written into the text is not text.
            let written = format!("- {}", fact.text);
            let Some(said) = note(&written) else {
                continue;
            };
            let until = fact.until.as_deref().or(said.until);
            if fact.replaces.is_none()
                && until.is_none()
                && said.cited.is_empty()
                && self.pattern(fact)
            {
                continue;
            }
            let line = |lead: &str| {
                let until = until.map_or(String::new(), |until| format!(" (until {until})"));
                format!("{lead}{}{until} {}", said.text, Citations(&fact.sources))
            };
            let spot = fact
                .replaces
                .as_deref()
                .and_then(|old| self.memory.find(old));
            let over = until.is_some_and(|until| until < self.today.as_str());
            // What replaces a line with notes nested below it stays above
            // them.
            let topic = fact
                .topic
                .as_deref()
                .filter(|_| spot.as_ref().is_none_or(|spot| spot.alone));
            if let Some(spot) = spot {
                let old = &self.memory.lines[spot.at];
                let new = line(&spot.lead);
                let same = note(old)
                    .is_some_and(|old| old.until == until && folded(old.text) == folded(said.text));
                if same && (over || topic.is_none()) {
                    continue;
                }
                let grown = self.memory.bytes() - old.len() + new.len();
                if over || topic.is_some() {
                    if spot.alone {
                        let gone = self
                            .memory
                            .retire(spot.at, Why::Replaced(fact.sources.clone()));
                        self.archive("MEMORY", vec![gone]);
                    }
                } else if (spot.alone && !indented(old)) || grown <= MAX_CONTENT_BYTES {
                    let gone = self
                        .memory
                        .retired(spot.at, Why::Replaced(fact.sources.clone()));
                    self.memory.replace_auto(spot.at, new);
                    self.archive("MEMORY", vec![gone]);
                    continue;
                }
            }
            if over {
                // Never an active note, whatever its topic.
                let gone = Retired {
                    line: line("- "),
                    heading: None,
                    why: Why::Expired,
                };
                self.archive("MEMORY", vec![gone]);
            } else if let Some(topic) = topic {
                let at = self.topic(topic);
                let page = &mut self.pages[at];
                page.insert_auto(line("- "), strength::Experience::default());
                page.sources.extend(&fact.sources);
                page.point = page.point.max(fact.sources.iter().copied().max());
            } else {
                self.add_note(line("- "), strength::Experience::default(), &fact.sources);
            }
        }
        // A pointer is as new as the review that made it.
        let batch = self.memory.sources.last().copied();
        for Move { line, topic } in moves {
            let Some(spot) = self.memory.find(line) else {
                continue;
            };
            let old = &self.memory.lines[spot.at];
            // Lines whose context would be lost, and those that only point
            // to a document, stay.
            let Some(said) =
                note(old).filter(|said| spot.alone && !indented(old) && !said.points())
            else {
                continue;
            };
            let cited = self.citable(&said.cited);
            let (filed, history) = self.memory.take(spot.at);
            let at = self.topic(topic);
            let page = &mut self.pages[at];
            page.insert_moved(filed, history);
            page.point = page.point.max(batch);
            page.sources.extend(cited);
        }
    }

    /// When the user's own text fills MEMORY, do not insert a note into
    /// it even temporarily: indentation can make it inseparable from the
    /// user's next line. File the new note, not any of that text.
    fn add_note(&mut self, line: String, history: strength::Experience, sources: &[i64]) {
        if self.memory.bytes() + line.len() + 2 > MAX_CONTENT_BYTES
            && self.memory.fixed(&self.known) + line.len() + 2 > MAX_CONTENT_BYTES
        {
            let at = self.topic(EARLIER);
            let page = &mut self.pages[at];
            page.sources.extend(sources);
            page.point = page.point.max(sources.iter().copied().max());
            page.insert_auto(line, history);
        } else {
            self.memory.insert_auto(line, history);
        }
    }

    /// Tidies every page, files what MEMORY has no room for, and writes what
    /// changed; `true` when anything did.
    async fn finish(
        &mut self,
        tx: &mut Transaction<'_, Postgres>,
        bot: i64,
        actor: Actor,
    ) -> Result<bool, Fault> {
        self.fade();
        let gone = self.memory.tidy(&self.known, &self.today);
        self.archive("MEMORY", gone);
        for at in 0..self.pages.len() {
            let page = &mut self.pages[at];
            if page.kind != Kind::Topic {
                continue;
            }
            let gone = page.tidy(&self.known, &self.today);
            let from = page.stored.map_or_else(
                || format!("{:?}", page.title),
                |(id, _)| format!("(doc {id})"),
            );
            self.archive(&from, gone);
        }
        let mut changed = self.save(tx, bot, actor, Kind::Topic).await?;
        // The pointers above may be what no longer fits.
        self.overflow();
        changed |= self.save(tx, bot, actor, Kind::Topic).await?;
        changed |= self.save(tx, bot, actor, Kind::Archive).await?;
        changed |= self.memory.save(tx, bot, actor).await?;
        self.save_strength(tx, bot).await?;
        Ok(changed)
    }

    /// Writes the changed pages of `kind`, and links MEMORY to them and
    /// points it to the topics that ask for it.
    async fn save(
        &mut self,
        tx: &mut Transaction<'_, Postgres>,
        bot: i64,
        actor: Actor,
        kind: Kind,
    ) -> Result<bool, Fault> {
        let mut changed = false;
        for at in 0..self.pages.len() {
            if self.pages[at].kind != kind || !self.pages[at].touched() {
                continue;
            }
            if let Some(previous) = self.pages[at].previous.take() {
                let (id, _) = self.pages[previous].stored.ok_or(Fault::Unavailable)?;
                self.pages[at].links.push(id);
            }
            let page = &mut self.pages[at];
            changed |= page.save(tx, bot, actor).await?;
            let Some((id, _)) = page.stored else {
                continue;
            };
            if let Err(at) = self.memory.links.binary_search(&id)
                && self.memory.links.len() < MAX_LINKS
            {
                self.memory.links.insert(at, id);
            }
            if let Some(source) = page.point.take() {
                let mark = format!("(doc {id})");
                let line = format!("- {}: {mark} (#{source})", page.title);
                // Notes make room for a pointer; the user's own text does
                // not. The link is there either way.
                if !self.memory.mentions(&mark)
                    && self.memory.fixed(&self.known) + line.len() + 2 <= MAX_CONTENT_BYTES
                {
                    self.memory.insert(line);
                }
            }
        }
        Ok(changed)
    }

    /// Moves the oldest notes of a MEMORY that is too large to [`EARLIER`].
    fn overflow(&mut self) {
        let room =
            (self.memory.fixed(&self.known) + NOTES_BYTES).clamp(MEMORY_BYTES, MAX_CONTENT_BYTES);
        let mut left = self.memory.bytes();
        if left <= room {
            return;
        }
        let at_earlier = self.topic(EARLIER);
        let mark = self.pages[at_earlier]
            .stored
            .map(|(id, _)| format!("(doc {id})"));
        if !mark
            .as_deref()
            .is_some_and(|mark| self.memory.mentions(mark))
        {
            // The longest pointer, with its line break and a blank line.
            left += self.pages[at_earlier].title.len() + "- : (doc ) (#)".len() + 2 * 19 + 2;
        }
        let mut notes: Vec<(i64, usize)> = self
            .memory
            .managed(&self.known)
            .into_iter()
            .filter(|(at, _)| {
                let line = &self.memory.lines[*at];
                !indented(line) && !mark.as_deref().is_some_and(|mark| line.contains(mark))
            })
            .map(|(at, cursor)| (cursor, at))
            .collect();
        notes.sort_unstable();
        let mut filed: Vec<usize> = Vec::new();
        for (_, at) in notes {
            if left <= room {
                break;
            }
            left -= self.memory.lines[at].len() + 1;
            filed.push(at);
        }
        filed.sort_unstable();
        let mut lines = Vec::with_capacity(filed.len());
        for at in filed.into_iter().rev() {
            lines.push(self.memory.take(at));
        }
        let mut at = at_earlier;
        for (line, history) in lines.into_iter().rev() {
            if !self.pages[at].lines.is_empty()
                && self.pages[at].bytes() + line.len() + 2 > MAX_CONTENT_BYTES
            {
                self.tidy_earlier(at);
                at = self.continue_page(at, "Older notes moved out of MEMORY");
            }
            let cited = note(&line).map_or_else(Vec::new, |said| said.cited);
            let citable = self.citable(&cited);
            let page = &mut self.pages[at];
            page.sources.extend(citable);
            page.point = page.point.max(cited.into_iter().max());
            page.insert_moved(line, history);
        }
        self.tidy_earlier(at);
    }

    /// Filed before under the same words: once is enough.
    fn tidy_earlier(&mut self, at: usize) {
        let page = &mut self.pages[at];
        let gone = page.tidy(&self.known, &self.today);
        let from = page
            .stored
            .map_or_else(|| format!("{EARLIER:?}"), |(id, _)| format!("(doc {id})"));
        self.archive(&from, gone);
    }

    /// The page that takes new notes on `topic`.
    fn topic(&mut self, topic: &str) -> usize {
        let topic = topic.split_whitespace().collect::<Vec<_>>().join(" ");
        let name = lower(&topic);
        let found = self
            .pages
            .iter()
            .rposition(|page| page.kind == Kind::Topic && page.named(&name));
        let summary = if name == lower(EARLIER) {
            "Older notes moved out of MEMORY"
        } else {
            "Notes learned from chats"
        };
        self.open_page(found, Kind::Topic, &topic, summary)
    }

    /// Puts `gone`, which stood in `from`, into the archive.
    fn archive(&mut self, from: &str, gone: Vec<Retired>) {
        for Retired { line, heading, why } in gone {
            let found = self
                .pages
                .iter()
                .rposition(|page| page.kind == Kind::Archive);
            let today = &self.today;
            let mut cited = note(&line).map_or_else(Vec::new, |said| self.citable(&said.cited));
            let why = match why {
                Why::Expired => format!("Expired on {today}"),
                Why::Faded => format!("Not reinforced or recalled in 90 days, archived on {today}"),
                Why::Replaced(by) => {
                    cited.extend(self.citable(&by));
                    format!("Replaced on {today} by {}", Citations(&by))
                }
            };
            let heading = heading.map_or(String::new(), |heading| format!(", {heading:?}"));
            let label = format!("{why}, from {from}{heading}:");
            let summary = "Replaced and expired notes";
            let at = match found {
                Some(at)
                    if self.pages[at].bytes() + label.len() + line.len() + 3
                        > MAX_CONTENT_BYTES =>
                {
                    self.continue_page(at, summary)
                }
                _ => self.open_page(found, Kind::Archive, ARCHIVE, summary),
            };
            let page = &mut self.pages[at];
            if page.lines.last().is_some_and(|last| !last.is_empty()) {
                page.lines.push(String::new());
            }
            page.lines.push(label);
            page.lines.push(line);
            page.sources.extend(cited);
        }
    }

    /// The page at `found` while it has room, else a new one after it.
    fn open_page(
        &mut self,
        found: Option<usize>,
        kind: Kind,
        name: &str,
        summary: &'static str,
    ) -> usize {
        match found {
            Some(at) if self.pages[at].content.len() >= PART_BYTES => {
                self.continue_page(at, summary)
            }
            Some(at) => at,
            None => {
                self.pages.push(Page::new(kind, name.to_owned(), summary));
                self.pages.len() - 1
            }
        }
    }

    fn continue_page(&mut self, at: usize, summary: &'static str) -> usize {
        let old = &self.pages[at];
        let mut page = Page::new(old.kind, old.next_title(), summary);
        // Every name that finds the old document finds the new one, the
        // first and the latest ones when there are too many.
        page.aliases.clone_from(&old.aliases);
        if !old.aliases.contains(&old.title) {
            page.aliases.push(old.title.clone());
        }
        if page.aliases.len() > MAX_ALIASES {
            page.aliases.remove(1);
        }
        if let Some((id, _)) = old.stored {
            page.links.push(id);
        } else {
            page.previous = Some(at);
        }
        self.pages.push(page);
        self.pages.len() - 1
    }

    /// Those of `cited` that another document may cite too, ascending.
    fn citable(&self, cited: &[i64]) -> Vec<i64> {
        let mut cited: Vec<i64> = cited
            .iter()
            .copied()
            .filter(|cursor| self.known.get(cursor) == Some(&true))
            .collect();
        cited.sort_unstable();
        cited
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Memory,
    Topic,
    Archive,
}

/// Why a note no longer holds.
enum Why {
    Expired,
    Faded,
    /// By the note with these sources.
    Replaced(Vec<i64>),
}

/// A note taken out because it no longer holds.
struct Retired {
    line: String,
    heading: Option<String>,
    why: Why,
}

/// A line found by its text.
struct Spot {
    at: usize,
    /// What a line in its place starts with: its indent and list marker.
    lead: String,
    /// Nothing below belongs to it.
    alone: bool,
}

/// One document and what a write will add to it.
struct Page {
    kind: Kind,
    /// ID and version, once stored.
    stored: Option<(i64, i64)>,
    title: String,
    aliases: Vec<String>,
    summary: &'static str,
    /// Content as stored.
    content: String,
    lines: Vec<String>,
    /// All links of MEMORY, or those of a new page; ascending.
    links: Vec<i64>,
    /// An earlier part made in this review; resolve its ID on save.
    previous: Option<usize>,
    /// Links of MEMORY as stored.
    linked: usize,
    /// Sources to record.
    sources: BTreeSet<i64>,
    /// Source to name when MEMORY should point here.
    point: Option<i64>,
    /// Exact auto-written lines, with scores only for Dream patterns.
    history: HashMap<Vec<u8>, strength::Experience>,
}

impl Page {
    fn new(kind: Kind, title: String, summary: &'static str) -> Self {
        Self {
            kind,
            stored: None,
            aliases: vec![title.clone()],
            title,
            summary,
            content: String::new(),
            lines: Vec::new(),
            links: Vec::new(),
            previous: None,
            linked: 0,
            sources: BTreeSet::new(),
            point: None,
            history: HashMap::new(),
        }
    }

    fn stored(kind: Kind, stored: (i64, i64), content: String) -> Self {
        let mut page = Self::new(kind, String::new(), "");
        page.stored = Some(stored);
        if !content.is_empty() {
            page.lines = content.split('\n').map(str::to_owned).collect();
        }
        page.content = content;
        page
    }

    /// Whether `name`, in [`lower`] case, is its title or an alias.
    fn named(&self, name: &str) -> bool {
        self.aliases
            .iter()
            .chain([&self.title])
            .any(|own| lower(own) == name)
    }

    /// The title of the document that continues this one: with the number
    /// of the part, the words before it cut when both do not fit.
    fn next_title(&self) -> String {
        let (base, part) = match part(&self.title) {
            // A number that is part of the name, like a year, is not one.
            Some((base, part))
                if !self.aliases.contains(&self.title)
                    && self.aliases.iter().any(|alias| alias.starts_with(base)) =>
            {
                (base, part)
            }
            _ => (self.title.as_str(), 1),
        };
        let number = format!(" ({})", part.saturating_add(1));
        let base: String = base.chars().take(MAX_TITLE - number.len()).collect();
        format!("{}{number}", base.trim_end())
    }

    fn mentions(&self, text: &str) -> bool {
        self.lines.iter().any(|line| line.contains(text))
    }

    fn bytes(&self) -> usize {
        (self.lines.iter().map(|line| line.len() + 1).sum::<usize>()).saturating_sub(1)
    }

    /// Bytes of the lines that cleanup may not move.
    fn fixed(&self, known: &HashMap<i64, bool>) -> usize {
        let notes: usize = self
            .managed(known)
            .into_iter()
            .map(|(at, _)| &self.lines[at])
            .filter(|line| !indented(line))
            .map(|line| line.len() + 1)
            .sum();
        self.bytes().saturating_sub(notes)
    }

    /// The lines that the review wrote and that stand alone, each with its
    /// newest source.
    fn managed(&self, known: &HashMap<i64, bool>) -> Vec<(usize, i64)> {
        shapes(&self.lines)
            .iter()
            .enumerate()
            .filter(|(_, shape)| shape.item && shape.alone)
            .filter_map(|(at, _)| {
                let cited = note(&self.lines[at])?.cited;
                let newest = cited.iter().copied().max()?;
                cited
                    .iter()
                    .all(|cursor| known.contains_key(cursor))
                    .then_some((at, newest))
            })
            .collect()
    }

    /// Where `line` stands, unless it is a heading, code, or a part of a
    /// longer paragraph.
    fn find(&self, line: &str) -> Option<Spot> {
        let shapes = shapes(&self.lines);
        self.lines
            .iter()
            .zip(&shapes)
            .enumerate()
            .find_map(|(at, (own, shape))| {
                let paragraph = shape.starts && shape.alone && !indented(own);
                if own.strip_suffix('\r').unwrap_or(own) != line || !(shape.item || paragraph) {
                    return None;
                }
                let lead = if shape.item {
                    let indent = own.len() - own.trim_start().len();
                    own[..indent + marker(own.trim_start())].to_owned()
                } else {
                    "- ".to_owned()
                };
                Some(Spot {
                    at,
                    lead,
                    alone: shape.alone,
                })
            })
    }

    /// Adds a note after the last one above any heading, else at the top,
    /// so that it joins neither a section nor text it does not belong to.
    fn insert(&mut self, line: String) {
        let last = shapes(&self.lines)
            .iter()
            .enumerate()
            .rposition(|(at, shape)| {
                shape.section.is_none() && shape.item && shape.alone && !indented(&self.lines[at])
            });
        let at = last.map_or(0, |last| last + 1);
        if last.is_none() && !self.lines.is_empty() {
            self.lines.insert(0, String::new());
        }
        self.lines.insert(at, line);
    }

    fn remove(&mut self, at: usize) -> String {
        let line = self.lines.remove(at);
        self.forget(&line);
        // The blank line that [`Self::insert`] put below it.
        if at == 0 && self.lines.first().is_some_and(String::is_empty) {
            self.lines.remove(0);
        }
        line
    }

    /// The text of the nearest heading above line `at`.
    fn heading(&self, at: usize) -> Option<String> {
        shapes(&self.lines)[at]
            .section
            .and_then(|section| heading(&self.lines[section]))
            .filter(|heading| !heading.is_empty())
            .map(str::to_owned)
    }

    /// The list item at `at`, taken out to stand elsewhere: with its
    /// heading, if any, in front of the text.
    fn take(&mut self, at: usize) -> (String, Option<strength::Experience>) {
        let heading = self.heading(at);
        let history = self.experience(&self.lines[at]);
        let line = self.remove(at);
        match heading {
            Some(heading) => {
                let (lead, text) = line.split_at(marker(&line));
                (format!("{lead}{heading}: {text}"), None)
            }
            None => (line, history),
        }
    }

    fn retired(&self, at: usize, why: Why) -> Retired {
        Retired {
            line: self.lines[at].clone(),
            heading: self.heading(at),
            why,
        }
    }

    fn retire(&mut self, at: usize, why: Why) -> Retired {
        let gone = self.retired(at, why);
        self.remove(at);
        gone
    }

    /// Takes out expired notes, repeated ones, and those that a newer one
    /// with the same words and another deadline replaces. Answers what no
    /// longer holds; of repeated notes the first stays and nothing is lost.
    /// Notes under different headings are never the same.
    fn tidy(&mut self, known: &HashMap<i64, bool>, today: &str) -> Vec<Retired> {
        let shapes = shapes(&self.lines);
        let managed: HashMap<usize, i64> = self.managed(known).into_iter().collect();
        let mut manual = HashSet::new();
        for (at, line) in self.lines.iter().enumerate() {
            if shapes[at].item
                && !indented(line)
                && !managed.contains_key(&at)
                && let Some(said) = note(line)
            {
                manual.insert((shapes[at].section, folded(said.text), said.until));
            }
        }
        let mut kept: HashMap<(Option<usize>, String), usize> = HashMap::new();
        let mut gone: Vec<(usize, Option<Why>)> = Vec::new();
        for (at, line) in self.lines.iter().enumerate() {
            let (Some(source), Some(said)) = (managed.get(&at), note(line)) else {
                continue;
            };
            if said.until.is_some_and(|until| until < today) {
                gone.push((at, Some(Why::Expired)));
                continue;
            }
            // An item nested below another one means nothing without it.
            if indented(line) {
                continue;
            }
            let key = (shapes[at].section, folded(said.text));
            if manual.contains(&(key.0, key.1.clone(), said.until)) {
                gone.push((at, None));
                continue;
            }
            let Some(first) = kept.get(&key).copied() else {
                kept.insert(key, at);
                continue;
            };
            let Some(previous) = note(&self.lines[first]) else {
                continue;
            };
            if previous.until == said.until {
                gone.push((at, None));
            } else if *source >= managed[&first] {
                gone.push((first, Some(Why::Replaced(said.cited))));
                kept.insert(key, at);
            } else {
                gone.push((at, Some(Why::Replaced(previous.cited))));
            }
        }
        gone.sort_unstable_by_key(|(at, _)| *at);
        let mut retired = Vec::new();
        for (at, why) in gone.into_iter().rev() {
            match why {
                Some(why) => retired.push(self.retire(at, why)),
                None => {
                    self.remove(at);
                }
            }
        }
        retired.reverse();
        retired
    }

    fn render(&self) -> String {
        self.lines.join("\n")
    }

    /// Whether there is anything to write, a pointer in MEMORY included.
    fn touched(&self) -> bool {
        if self.stored.is_none() {
            return !self.lines.is_empty();
        }
        !self.sources.is_empty()
            || self.point.is_some()
            || self.links.len() != self.linked
            || self.render() != self.content
    }

    /// Writes the page if needed; `true` when its content or links changed.
    /// Carry long-lived notes' full provenance in bounded source-only writes.
    async fn save(
        &mut self,
        tx: &mut Transaction<'_, Postgres>,
        bot: i64,
        actor: Actor,
    ) -> Result<bool, Fault> {
        let content = self.render();
        let changed = content != self.content || self.links.len() != self.linked;
        if !changed && self.sources.is_empty() {
            return Ok(false);
        }
        let all: Vec<i64> = self.sources.iter().rev().copied().collect();
        let mut groups = all.chunks(MAX_SOURCES);
        let sources = groups.next().unwrap_or_default();
        let request = match (self.stored, self.kind) {
            (Some((id, version)), Kind::Memory) => json!({
                "op": "edit", "id": id, "version": version, "content": content,
                "links": self.links, "sources": sources,
            }),
            (Some((id, version)), _) => json!({
                "op": "edit", "id": id, "version": version, "content": content,
                "sources": sources,
            }),
            (None, kind) => {
                let archive = kind == Kind::Archive;
                json!({
                    "op": "create", "title": self.title, "aliases": self.aliases,
                    "summary": self.summary,
                    "status": if archive { "archived" } else { "active" },
                    "metadata": {
                        "kind": if archive { "archive" } else { "topic" },
                        "learned": true,
                    },
                    "content": content, "links": self.links, "sources": sources,
                })
            }
        };
        let document = review_write(tx, bot, actor, request).await?;
        self.stored = document["id"].as_i64().zip(document["version"].as_i64());
        for group in groups {
            let (id, version) = self.stored.ok_or(Fault::Unavailable)?;
            let add = json!({"op":"edit", "id":id, "version":version, "sources":group});
            review_write(tx, bot, actor, add).await?;
        }
        self.content = content;
        self.linked = self.links.len();
        self.sources.clear();
        Ok(changed)
    }
}

/// A note and its archive entry use the same citation group.
struct Citations<'a>(&'a [i64]);

impl fmt::Display for Citations<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(")?;
        for (index, source) in self.0.iter().enumerate() {
            if index != 0 {
                f.write_str(", ")?;
            }
            write!(f, "#{source}")?;
        }
        f.write_str(")")
    }
}

/// A list item as the review writes it.
struct Note<'a> {
    text: &'a str,
    until: Option<&'a str>,
    cited: Vec<i64>,
}

impl Note<'_> {
    /// Whether it ends by pointing to a document.
    fn points(&self) -> bool {
        self.text
            .strip_suffix(')')
            .and_then(|text| text.rsplit_once("(doc "))
            .is_some_and(|(_, id)| id.parse::<i64>().is_ok())
    }
}

/// `line` as a note: a list item with any text besides its deadline and
/// its citations, `(#1)`, `(#1) (#2)`, or `(#1, #2)`, at the end.
fn note(line: &str) -> Option<Note<'_>> {
    let item = line.trim_start();
    let mark = marker(item);
    if mark == 0 {
        return None;
    }
    let mut text = item[mark..].trim();
    let mut cited = Vec::new();
    while let Some((rest, cursors)) = citation(text) {
        cited.extend(cursors);
        text = rest;
    }
    let until = text
        .strip_suffix(')')
        .and_then(|text| text.rsplit_once("(until "))
        .filter(|(_, until)| search::date(Some((*until).to_owned())).is_ok());
    if let Some((rest, _)) = until {
        text = rest.trim_end();
    }
    (!text.is_empty()).then_some(Note {
        text,
        until: until.map(|(_, until)| until),
        cited,
    })
}

/// A possible target still needs an exact MEMORY match, the right speaker
/// and a safe Markdown shape. Merges additionally require engine provenance.
pub(super) fn dream_target(line: &str, merge: bool) -> Option<(&str, Option<i64>)> {
    let said = note(line)?;
    if indented(line)
        || said.text.starts_with('#')
        || said.text.contains("(doc ")
        || said.cited.iter().any(|&source| source <= 0)
        || (merge && (said.cited.is_empty() || said.until.is_some()))
    {
        return None;
    }
    Some((said.text, said.cited.into_iter().max()))
}

/// `text` without the citation at its end, and the cursors that names.
fn citation(text: &str) -> Option<(&str, Vec<i64>)> {
    let (rest, group) = text.strip_suffix(')')?.rsplit_once('(')?;
    let cursors = group
        .split(',')
        .map(|cursor| cursor.trim().strip_prefix('#')?.parse().ok())
        .collect::<Option<Vec<i64>>>()?;
    Some((rest.trim_end(), cursors))
}

/// How a line stands among the others.
#[derive(Default)]
struct Shape {
    /// Line of the nearest heading above.
    section: Option<usize>,
    /// It is a list item outside code.
    item: bool,
    /// It starts a block outside code that is no heading.
    starts: bool,
    /// Nothing below belongs to it.
    alone: bool,
}

/// Reads `lines` as Markdown, as far as moving whole lines needs it; in
/// doubt a line is not alone.
fn shapes(lines: &[String]) -> Vec<Shape> {
    let mut shapes: Vec<Shape> = Vec::with_capacity(lines.len());
    let mut section = None;
    let mut fence = None;
    for (at, line) in lines.iter().enumerate() {
        let body = line.trim_start();
        let mark = ["```", "~~~"]
            .into_iter()
            .find(|mark| body.starts_with(mark));
        let mut shape = Shape {
            section,
            ..Shape::default()
        };
        if fence.is_some() {
            if mark == fence {
                fence = None;
            }
        } else if mark.is_some() {
            fence = mark;
        } else if heading(line).is_some() {
            section = Some(at);
        } else if !body.is_empty() {
            shape.item = marker(body) > 0;
            shape.starts = shape.item
                || at.checked_sub(1).is_none_or(|above| {
                    lines[above].trim().is_empty() || heading(&lines[above]).is_some()
                });
            shape.alone = !continued(line.len() - body.len(), &lines[at + 1..]);
        }
        shapes.push(shape);
    }
    shapes
}

/// Whether the first of the lines `below` a line with this `indent` belongs
/// to it: nested deeper, or running on without a blank line.
fn continued(indent: usize, below: &[String]) -> bool {
    let Some(next) = below.iter().position(|line| !line.trim().is_empty()) else {
        return false;
    };
    let line = &below[next];
    let body = line.trim_start();
    let block = marker(body) > 0
        || heading(line).is_some()
        || ["```", "~~~", ">"]
            .iter()
            .any(|mark| body.starts_with(mark));
    line.len() - body.len() > indent || (next == 0 && !block)
}

/// Length of the list marker that `item` starts with, its space included;
/// 0 without one.
fn marker(item: &str) -> usize {
    let digits = item.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &item[digits..];
    let marks: &[&str] = match digits {
        0 => &["- ", "* ", "+ "],
        1..=9 => &[". ", ") "],
        _ => &[],
    };
    if marks.iter().any(|mark| rest.starts_with(mark)) {
        digits + 2
    } else {
        0
    }
}

/// The text of the heading `line`, `None` for any other line.
fn heading(line: &str) -> Option<&str> {
    let text = line.trim_start_matches('#');
    let level = line.len() - text.len();
    ((1..=6).contains(&level) && (text.is_empty() || text.starts_with([' ', '\t', '\r'])))
        .then(|| text.trim())
}

fn indented(line: &str) -> bool {
    line.starts_with([' ', '\t'])
}

/// The name of a topic for comparing: lower case, single spaces.
fn lower(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// The text of a note for comparing: [`lower`], without a full stop.
fn folded(text: &str) -> String {
    let mut text = lower(text);
    text.truncate(text.trim_end_matches(['.', '。']).len());
    text
}

/// `title` without the number at its end, and that number.
fn part(title: &str) -> Option<(&str, u32)> {
    let (base, part) = title.strip_suffix(')')?.rsplit_once(" (")?;
    Some((base, part.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shelf on 2026-12-22 with this MEMORY (document 1), whose sources
    /// are the cursors 1 to 99.
    pub(super) fn shelf(memory: &str) -> Shelf {
        Shelf {
            today: "2026-12-22".to_owned(),
            memory: Page::stored(Kind::Memory, (1, 1), memory.to_owned()),
            pages: Vec::new(),
            known: (1..100).map(|cursor| (cursor, true)).collect(),
            discord: HashMap::new(),
        }
    }

    pub(super) fn fact(source: i64, text: &str) -> Fact {
        Fact {
            sources: vec![source],
            text: text.to_owned(),
            topic: None,
            until: None,
            replaces: None,
            strength: None,
            merge: Vec::new(),
        }
    }

    pub(super) fn page(shelf: &Shelf, title: &str) -> String {
        shelf
            .pages
            .iter()
            .rfind(|page| page.title == title)
            .map(Page::render)
            .unwrap_or_default()
    }

    fn tidied(shelf: &mut Shelf) -> String {
        let gone = shelf.memory.tidy(&shelf.known, &shelf.today);
        shelf.archive("MEMORY", gone);
        shelf.memory.render()
    }

    #[test]
    fn new_notes_stay_out_of_the_users_sections() {
        let mut empty = shelf("");
        empty.merge(&[fact(5, "Deploys on Fridays"), fact(6, "Uses Rust")], &[]);
        assert_eq!(
            empty.memory.render(),
            "- Deploys on Fridays (#5)\n- Uses Rust (#6)"
        );
        for (before, after) in [
            (
                "- own\n\n# Work\n- x (#1)",
                "- own\n- new (#5)\n\n# Work\n- x (#1)",
            ),
            ("# Work\n- x", "- new (#5)\n\n# Work\n- x"),
            ("```\n- code", "- new (#5)\n\n```\n- code"),
            ("- a\n  - nested", "- new (#5)\n\n- a\n  - nested"),
        ] {
            let mut shelf = shelf(before);
            shelf.merge(&[fact(5, "new")], &[]);
            assert_eq!(shelf.memory.render(), after);
        }
    }

    #[test]
    fn a_replaced_line_is_archived_exactly_and_its_neighbours_stay() {
        let mut shelf = shelf("# Team\n* Lead is  Kim (#3)\n  - since May\n* Office in Seoul");
        shelf.merge(
            &[
                Fact {
                    replaces: Some("* Lead is  Kim (#3)".to_owned()),
                    topic: Some("Team".to_owned()),
                    ..fact(7, "Lead is Lee")
                },
                Fact {
                    replaces: Some("* Office in Seoul".to_owned()),
                    topic: Some("Office".to_owned()),
                    ..fact(8, "Office in Busan")
                },
                Fact {
                    replaces: Some("# Team".to_owned()),
                    ..fact(9, "Team of four")
                },
            ],
            &[],
        );
        assert_eq!(
            shelf.memory.render(),
            "- Team of four (#9)\n\n# Team\n* Lead is Lee (#7)\n  - since May"
        );
        assert_eq!(page(&shelf, "Office"), "- Office in Busan (#8)");
        assert_eq!(page(&shelf, "Team"), "");
        assert_eq!(
            page(&shelf, ARCHIVE),
            "Replaced on 2026-12-22 by (#7), from MEMORY, \"Team\":\n* Lead is  Kim (#3)\n\n\
             Replaced on 2026-12-22 by (#8), from MEMORY, \"Team\":\n* Office in Seoul"
        );
    }

    #[test]
    fn replacing_a_note_keeps_both_sets_of_sources() {
        let mut shelf = shelf("");
        let mut old = fact(2, "Ships on Monday");
        old.sources.push(3);
        shelf.merge(&[old], &[]);
        let line = "- Ships on Monday (#2, #3)";
        assert_eq!(tidied(&mut shelf), line);

        let mut new = fact(9, "Ships on Friday");
        new.sources.push(6);
        new.replaces = Some(line.to_owned());
        new.topic = Some("Release".to_owned());
        shelf.merge(&[new], &[]);
        assert_eq!(shelf.memory.render(), "");
        assert_eq!(page(&shelf, "Release"), "- Ships on Friday (#9, #6)");
        let topic = &shelf.pages[shelf.pages.len() - 1];
        assert_eq!(topic.sources, BTreeSet::from([6, 9]));
        assert_eq!(topic.point, Some(9));
        assert_eq!(
            page(&shelf, ARCHIVE),
            format!("Replaced on 2026-12-22 by (#9, #6), from MEMORY:\n{line}")
        );
        assert_eq!(shelf.pages[0].sources, BTreeSet::from([2, 3, 6, 9]));
    }

    #[test]
    fn cleanup_checks_every_source_and_uses_the_newest_for_changed_deadlines() {
        let newer = "- Freeze (until 2026-12-31) (#9, #2)";
        let older = "- Freeze (until 2026-12-30) (#4, #5)";
        let unknown = "- Private (until 2026-12-21) (#3, #500)";
        for lines in [[newer, older, unknown], [older, newer, unknown]] {
            let mut shelf = shelf(&lines.join("\n"));
            assert_eq!(tidied(&mut shelf), format!("{newer}\n{unknown}"));
            assert_eq!(
                page(&shelf, ARCHIVE),
                format!("Replaced on 2026-12-22 by (#9, #2), from MEMORY:\n{older}")
            );
        }
    }

    #[test]
    fn a_fact_already_over_is_only_archived() {
        let mut shelf = shelf("- Office open (#3)\n- parent\n  - child");
        let over = |source: i64, replaces: Option<&str>| Fact {
            topic: Some("Office".to_owned()),
            until: Some("2026-12-21".to_owned()),
            replaces: replaces.map(str::to_owned),
            ..fact(source, "Office closed")
        };
        shelf.merge(
            &[
                over(7, Some("- Office open (#3)")),
                over(8, Some("- parent")),
            ],
            &[],
        );
        assert_eq!(shelf.memory.render(), "- parent\n  - child");
        assert_eq!(shelf.pages.len(), 1, "no topic is made for it");
        assert_eq!(
            page(&shelf, ARCHIVE),
            "Replaced on 2026-12-22 by (#7), from MEMORY:\n- Office open (#3)\n\n\
             Expired on 2026-12-22, from MEMORY:\n- Office closed (until 2026-12-21) (#7)\n\n\
             Expired on 2026-12-22, from MEMORY:\n- Office closed (until 2026-12-21) (#8)"
        );
    }

    #[test]
    fn moves_keep_the_words_the_heading_and_the_sources() {
        let mut shelf = shelf(
            "- Tag with v (#3)\n- Release: (doc 12) (#2)\n- parent\n  - child\n\n# CI\n1. Runs nightly",
        );
        let topic = |line: &str| Move {
            line: line.to_owned(),
            topic: "Release".to_owned(),
        };
        shelf.merge(
            &[],
            &[
                topic("- Tag with v (#3)"),
                topic("- Release: (doc 12) (#2)"),
                topic("- parent"),
                topic("  - child"),
                topic("1. Runs nightly"),
            ],
        );
        assert_eq!(
            shelf.memory.render(),
            "- Release: (doc 12) (#2)\n- parent\n  - child\n\n# CI"
        );
        assert_eq!(
            page(&shelf, "Release"),
            "- Tag with v (#3)\n1. CI: Runs nightly"
        );
        assert_eq!(shelf.pages[0].sources, BTreeSet::from([3]));
    }

    #[test]
    fn cleanup_expires_after_the_last_day_and_spares_what_it_did_not_write() {
        let kept = "- today (until 2026-12-22) (#1)\n\
                    - by hand (until 2020-01-01)\n\
                    - unknown source (until 2020-01-01) (#500)\n\
                    - no such day (until 2020-02-31) (#1)\n\
                    - parent (until 2020-01-01) (#1)\n  - child\n\
                    ```\n- code (until 2020-01-01) (#1)\n```";
        let mut shelf = shelf(&format!("- over (until 2026-12-21) (#4)\n{kept}"));
        assert_eq!(tidied(&mut shelf), kept);
        assert_eq!(
            page(&shelf, ARCHIVE),
            "Expired on 2026-12-22, from MEMORY:\n- over (until 2026-12-21) (#4)"
        );
    }

    #[test]
    fn repeated_notes_are_kept_once_per_section() {
        let mut shelf = shelf(
            "- Uses Rust (#1)\n- uses  rust. (#2)\n- by hand\n- By hand (#3)\n\
             - Closed (until 2026-12-30) (#4)\n- Closed (until 2027-01-02) (#5)\n\
             # A\n- Uses Rust (#6)\n# B\n- Uses Rust (#7)",
        );
        assert_eq!(
            tidied(&mut shelf),
            "- Uses Rust (#1)\n- by hand\n- Closed (until 2027-01-02) (#5)\n\
             # A\n- Uses Rust (#6)\n# B\n- Uses Rust (#7)"
        );
        // Only the note with another deadline said anything else.
        assert_eq!(
            page(&shelf, ARCHIVE),
            "Replaced on 2026-12-22 by (#5), from MEMORY:\n- Closed (until 2026-12-30) (#4)"
        );
    }

    #[test]
    fn a_full_memory_files_its_oldest_notes_whole() {
        let own = format!("# Mine\n{}", "가".repeat(900));
        let notes: Vec<String> = (1..=40)
            .map(|cursor| format!("- note {cursor} {} (#{cursor})", "x".repeat(100)))
            .collect();
        let memory = format!("{}\n\n{own}", notes.join("\n"));
        let mut shelf = shelf(&memory);
        shelf.overflow();
        let left = shelf.memory.render();
        let filed = page(&shelf, EARLIER);
        assert!(left.len() <= MEMORY_BYTES && left.ends_with(&own), "{left}");
        let filed: Vec<&str> = filed.lines().collect();
        assert!(!filed.is_empty());
        assert_eq!(filed, notes[..filed.len()]);
        assert!(left.starts_with(&notes[filed.len()]), "{left}");

        // The user's own text alone is too much: nothing of it moves.
        let own = "나".repeat(MAX_CONTENT_BYTES / 3);
        let mut shelf = self::shelf(&format!("- a (#1)\n\n{own}"));
        shelf.overflow();
        assert_eq!(shelf.memory.render(), own);
        assert_eq!(page(&shelf, EARLIER), "- a (#1)");
    }

    #[test]
    fn a_full_manual_memory_stays_exact_while_new_facts_are_filed() {
        let own = format!("\n    {}", "m".repeat(MAX_CONTENT_BYTES - 5));
        let mut shelf = shelf(&own);
        shelf.merge(&[fact(5, "Ship on Monday")], &[]);
        shelf.overflow();
        assert_eq!(shelf.memory.render(), own);
        assert_eq!(page(&shelf, EARLIER), "- Ship on Monday (#5)");
    }

    #[test]
    fn a_large_batch_of_whole_notes_continues_an_earlier_topic() {
        let notes: Vec<_> = (1..=60)
            .map(|n| format!("- Note {n}: {} (#{n})", "x".repeat(1000)))
            .collect();
        let mut shelf = shelf(&notes.join("\n"));
        let mut earlier = Page::stored(Kind::Topic, (12, 1), "y".repeat(20000));
        earlier.title = EARLIER.to_owned();
        shelf.pages.push(earlier);
        shelf.overflow();
        assert!(
            shelf
                .pages
                .iter()
                .all(|page| page.bytes() <= MAX_CONTENT_BYTES)
        );
        assert_eq!(shelf.pages[1].links, [12]);
        let moved = shelf
            .pages
            .iter()
            .flat_map(|page| &page.lines)
            .filter(|line| line.starts_with("- "));
        assert!(moved.chain(&shelf.memory.lines).eq(&notes));
    }

    #[test]
    fn a_topic_is_reused_under_any_of_its_names_until_it_is_full() {
        let mut shelf = shelf("");
        let mut old = Page::stored(Kind::Topic, (12, 3), "- a (#1)".to_owned());
        old.title = "Shipping".to_owned();
        old.aliases = vec!["Release".to_owned()];
        shelf.pages.push(old);
        assert_eq!(shelf.topic(" release "), 0);
        assert_eq!(shelf.topic("shipping"), 0);
        assert_eq!(shelf.topic("Billing"), 1);
        shelf.pages[0].content = "x".repeat(PART_BYTES);
        assert_eq!([shelf.topic("Release"), shelf.topic("Release")], [2, 2]);
        let next = &shelf.pages[2];
        assert_eq!(
            (next.title.as_str(), &next.links),
            ("Shipping (2)", &vec![12])
        );
        // The new name leads to the new part too, not to another one.
        assert_eq!(shelf.topic("Shipping"), 2);
    }

    #[test]
    fn a_continued_title_fits_and_keeps_every_name() {
        let full = |title: &str, aliases: &[&str]| {
            let mut page = Page::stored(Kind::Topic, (12, 3), "x".repeat(PART_BYTES));
            page.title = title.to_owned();
            page.aliases = aliases.iter().map(|alias| (*alias).to_owned()).collect();
            let mut shelf = shelf("");
            shelf.pages.push(page);
            shelf
        };
        let long = "가".repeat(MAX_TITLE);
        let mut shelf = full(&long, &["Release"]);
        assert_eq!([shelf.topic(&long), shelf.topic(&long)], [1, 1]);
        assert_eq!(shelf.topic("Release"), 1);
        let second = shelf.pages[1].title.clone();
        assert_eq!(second, format!("{} (2)", "가".repeat(MAX_TITLE - 4)));

        // The third part counts on, and all earlier names lead to it.
        shelf.pages[1].stored = Some((13, 1));
        shelf.pages[1].content = "x".repeat(PART_BYTES);
        for name in [long.as_str(), second.as_str(), "Release"] {
            assert_eq!(shelf.topic(name), 2);
        }
        assert_eq!(
            shelf.pages[2].title,
            format!("{} (3)", "가".repeat(MAX_TITLE - 4))
        );

        // A year is no part number, and aliases stay within their limit.
        let mut names = vec!["Release"];
        let more: Vec<String> = (2..=MAX_ALIASES).map(|n| format!("name {n}")).collect();
        names.extend(more.iter().map(String::as_str));
        let mut shelf = full("Plans (2026)", &names);
        assert_eq!(shelf.topic("Plans (2026)"), 1);
        let next = &shelf.pages[1];
        assert_eq!(next.title, "Plans (2026) (2)");
        assert_eq!(next.aliases.len(), MAX_ALIASES);
        assert_eq!(next.aliases[0], "Release");
        assert!(next.named("plans (2026)"));
    }
}
