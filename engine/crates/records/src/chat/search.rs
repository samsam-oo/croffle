//! Search in the messages of all chats (`POST /api/chat/search`).
//!
//! `{"q":"…","before"?:n}` finds the messages that hold every word of `q`,
//! newest first, and answers `{"results":[{"cursor":n,"session_id":n,
//! "bot_id":n,"role":"user"|"assistant","created_at_ms":n,"snippet":"…"}],
//! "next":n|null,"partial":bool}`. `q` has 2 to [`MAX_QUERY_CHARS`]
//! characters once trimmed, at most [`MAX_WORDS`] words, and no control
//! characters. A word matches as it is written, punctuation included, in any
//! letter case and also inside a longer word. All words must be in one event,
//! which holds a whole message or up to 16 KiB of a longer one.
//!
//! Searched are what the user wrote, stored replies, whatever started their
//! turn and however it ended, and imported messages, in every chat the app
//! lists, hidden ones too, wherever they are: not the chats that only a channel
//! uses, those of deleted bots, or others archived themselves or by a folder
//! around them. Captions of images, tool calls and the streamed pieces of a
//! reply that was never stored are left out.
//!
//! A page that knows chats with friends (module [`crate::events::posts`]) also gets
//! what was said there: such a result has the role `post`, `bot_id` 0, and
//! `author` and `author_bot`, the account that wrote it and its bot or 0. One
//! post to several bots is one result. An edited one is found by what it says
//! now, at the place of its last edit, and a deleted one never.
//!
//! `cursor` names the message in its chat: the event with the words, or for
//! an imported message its last event, by which the app shows it. A page has
//! at most [`LIMIT`] results. `next` is the `before` of the next page, `null`
//! once everything was searched. With `partial` the time ran out first.
//!
//! A search starts with the newest messages, where frequent words are soon
//! found often enough. For the older ones it asks the trigram indexes when a
//! word has three letters or digits in a row, and otherwise, or when these
//! take too long, it reads on until [`BUDGET`] is used up. Nothing here logs
//! what was searched or found.

use std::cmp::Reverse;
use std::time::{Duration, Instant};

use crate::db::PgPool;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use croffle_engine_core::text::chat_links;
use serde::{Deserialize, Serialize};
use sqlx::AssertSqlSafe;
use tokio::sync::Semaphore;

use crate::events::posts;
use crate::http;
use crate::services::Services;
use crate::{Fault, api, db};

/// Most results of one page.
const LIMIT: usize = 20;
const MIN_QUERY_CHARS: usize = 2;
const MAX_QUERY_CHARS: usize = 256;
const MAX_WORDS: usize = 8;
/// Fewest letters or digits in a row that the trigram indexes can find.
const TRIGRAM: usize = 3;
/// Characters of a snippet before its first match, and in all.
pub const SNIPPET_LEAD: usize = 40;
const SNIPPET_CHARS: usize = 200;
/// Characters read for a snippet, so that white space may collapse.
pub(super) const SNIPPET_WINDOW: i32 = 400;
/// Most messages one statement reads.
const MAX_MESSAGES: i64 = 20_000;
/// Database time of one statement that reads messages, and of the one that
/// asks the trigram indexes.
const READING: Duration = Duration::from_secs(2);
const INDEXED: Duration = Duration::from_millis(750);
/// What one page may take.
const BUDGET: Budget = Budget {
    messages: 2_000,
    time: Duration::from_secs(2),
};

/// Each search keeps one database connection busy, and chats need them too.
static SEARCHES: Semaphore = Semaphore::const_new(2);

#[derive(Clone, Copy)]
struct Budget {
    /// Messages the first statement reads; each later one reads more.
    messages: i64,
    /// No further statement starts after this long.
    time: Duration,
}

/// Kinds of live messages, as in `events_live_trgm`.
macro_rules! live {
    () => {
        "('user', 'assistant', 'assistant_part')"
    };
}

/// Kinds of imported messages, as in `events_import_trgm`.
macro_rules! imported {
    () => {
        "('import_user', 'import_assistant', 'import_user_part', 'import_assistant_part')"
    };
}

/// The start of every statement: `words` in lower case from `$1`, and the
/// chats that are searched. `$5` is whether those with friends are.
macro_rules! scope {
    () => {
        "WITH words AS MATERIALIZED ( \
             SELECT lower(w) AS word FROM unnest($1::text[]) w \
         ), shown AS MATERIALIZED ( \
             SELECT s.id FROM croffle.chat_sessions s \
             WHERE ($5 OR s.room IS NULL) \
                 AND NOT s.channel_only AND NOT s.archived AND (s.hidden OR NOT EXISTS ( \
                 SELECT 1 FROM croffle.archived_chat_folders f WHERE f.id = s.folder_id)) \
         ) "
    };
}

/// Whether `$text` holds every word. `$2` tells that no word has letter
/// case, which spares the much slower `lower`.
macro_rules! holds {
    ($text:literal) => {
        concat!(
            "NOT EXISTS (SELECT 1 FROM words w WHERE strpos(CASE WHEN $2 THEN ",
            $text,
            " ELSE lower(",
            $text,
            ") END, w.word) = 0)"
        )
    };
}

/// The newest `$4` messages before `$3`, by `events_messages`, `events_posts`
/// and `events_edits`: how many there were, the oldest of them, and those with
/// every word. Messages of other chats count too, but their text is not read.
const READ: &str = concat!(
    scope!(),
    "SELECT count(*), min(m.cursor), coalesce(array_agg(m.cursor) FILTER (WHERE m.hit), '{}') \
     FROM ( \
         SELECT e.cursor, CASE WHEN s.id IS NULL THEN false ELSE ",
    holds!("e.text"),
    " AND NOT ",
    posts::repeated!("e"),
    " AND NOT ",
    posts::superseded!("e"),
    " END AS hit \
         FROM ( \
             (SELECT cursor, session_id, text, room_seq, of_seq, post FROM croffle.chat_events \
             WHERE cursor < $3 AND kind IN ('user', 'assistant', 'assistant_part', \
                 'import_user', 'import_assistant', 'import_user_part', 'import_assistant_part') \
             ORDER BY cursor DESC LIMIT $4) \
             UNION ALL \
             (SELECT p.cursor, p.session_id, p.text, p.room_seq, p.of_seq, p.post \
             FROM croffle.chat_events p WHERE $5 AND p.cursor < $3 AND ",
    posts::shown!("p"),
    " ORDER BY p.cursor DESC LIMIT $4) \
             UNION ALL \
             (SELECT p.cursor, p.session_id, p.text, p.room_seq, p.of_seq, p.post \
             FROM croffle.chat_events p WHERE $5 AND p.cursor < $3 AND p.kind = 'post_edit' \
             ORDER BY p.cursor DESC LIMIT $4) \
             ORDER BY cursor DESC LIMIT $4 \
         ) e LEFT JOIN shown s ON s.id = e.session_id \
     ) m",
);

/// All messages before `$3` with every word, by the trigram indexes and the
/// first `patterns` LIKE patterns of `$4`. The indexes ignore punctuation,
/// so the text is compared too.
fn lookup(patterns: usize) -> String {
    use std::fmt::Write as _;
    let mut like = String::new();
    for n in 1..=patterns {
        // Writing to a string cannot fail.
        write!(
            like,
            " AND croffle.import_words(e.text) LIKE lower(($4::text[])[{n}])"
        )
        .ok();
    }
    format!(
        concat!(
            scope!(),
            "SELECT coalesce(array_agg(e.cursor), '{{}}') \
             FROM croffle.chat_events e JOIN shown s ON s.id = e.session_id \
             WHERE e.cursor < $3 AND (e.kind IN ",
            live!(),
            "{like} OR e.kind IN ",
            imported!(),
            "{like} OR $5 AND ",
            posts::shown!("e"),
            "{like} OR $5 AND e.kind = 'post_edit'{like}) AND NOT ",
            posts::repeated!("e"),
            " AND NOT ",
            posts::superseded!("e"),
            " AND ",
            holds!("e.text"),
        ),
        like = like
    )
}

/// The events `$3` as results, newest first, with `$6` characters of text
/// from `$4` before the first match, plus at most `$7` characters of left
/// context to recover a token crossing that start. An edit is named by its post. An imported
/// message is named by its last event and shown once, for its newest event with every word, wherever a
/// page ends.
const SHOW: &str = concat!(
    scope!(),
    "SELECT e.cursor AS event, m.cursor, e.session_id, m.bot_id, e.author, e.author_bot, \
         e.kind IN ('user', 'import_user', 'import_user_part') AS by_user, m.created_at_ms, \
         x.start > $7 + 1 AS cut, least(x.start - 1, $7) AS lead, \
         substr(e.text, greatest(x.start - $7, 1), $6 + least(x.start - 1, $7)) AS text, \
         char_length(e.text) >= x.start + $6 AS more \
     FROM croffle.chat_events e JOIN shown s ON s.id = e.session_id \
     CROSS JOIN LATERAL ( \
         (SELECT n.cursor, n.bot_id, n.created_at_ms FROM croffle.chat_events n \
         WHERE e.of_seq = 0 AND n.session_id = e.session_id AND n.cursor >= e.cursor \
             AND n.kind NOT IN ('import_user_part', 'import_assistant_part') \
         ORDER BY n.cursor LIMIT 1) \
         UNION ALL \
         SELECT n.cursor, n.bot_id, n.created_at_ms FROM croffle.chat_events n \
         WHERE e.of_seq > 0 AND n.session_id = e.session_id AND n.room_seq > 0 \
             AND n.room_seq = e.of_seq \
     ) m \
     CROSS JOIN LATERAL ( \
         SELECT greatest(min(strpos(lower(e.text), w.word)) - $4, 1) AS start FROM words w \
     ) x \
     WHERE e.cursor = ANY ($3) AND NOT EXISTS ( \
         SELECT 1 FROM croffle.events n \
         WHERE e.kind IN ('import_user_part', 'import_assistant_part') \
             AND n.session_id = e.session_id AND n.cursor > e.cursor AND n.cursor <= m.cursor \
             AND ",
    holds!("n.text"),
    ") ORDER BY e.cursor DESC",
);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    q: String,
    #[serde(default, deserialize_with = "crate::settings::present")]
    before: Option<i64>,
}

/// A checked query.
struct Query {
    words: Vec<String>,
    /// No word has a letter with upper and lower case.
    caseless: bool,
    /// LIKE patterns of the words the trigram indexes can find.
    patterns: Vec<String>,
    /// Whether chats with friends are searched too.
    friends: bool,
}

/// The shared literal-word query contract, without computing index patterns
/// for callers that only compare text.
pub fn words(q: &str) -> Result<Vec<String>, Fault> {
    let trimmed = q.trim();
    if !(MIN_QUERY_CHARS..=MAX_QUERY_CHARS).contains(&trimmed.chars().count())
        || q.chars().any(char::is_control)
    {
        return Err(Fault::Invalid);
    }
    let words: Vec<String> = trimmed.split_whitespace().map(str::to_owned).collect();
    if words.len() > MAX_WORDS {
        return Err(Fault::Invalid);
    }
    Ok(words)
}

impl Query {
    fn new(q: &str, friends: bool) -> Result<Self, Fault> {
        let words = words(q)?;
        let trimmed = q.trim();
        Ok(Self {
            caseless: trimmed
                .chars()
                .all(|c| c.to_lowercase().eq([c]) && c.to_uppercase().eq([c])),
            patterns: words.iter().filter_map(|word| pattern(word)).collect(),
            words,
            friends,
        })
    }
}

/// A LIKE pattern for what `croffle.import_words` makes of a text with
/// `word`. Punctuation, of which it keeps only some, may be any character;
/// so no wildcard of the user's is left.
fn pattern(word: &str) -> Option<String> {
    let other = |c: char| !c.is_alphanumeric();
    word.split(other)
        .any(|run| run.chars().count() >= TRIGRAM)
        .then(|| format!("%{}%", word.replace(other, "_")))
}

#[derive(sqlx::FromRow)]
struct Found {
    /// The event with the words; `cursor` names the message.
    event: i64,
    cursor: i64,
    session_id: i64,
    bot_id: i64,
    author: Option<String>,
    author_bot: i64,
    by_user: bool,
    created_at_ms: i64,
    cut: bool,
    lead: i32,
    text: String,
    more: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct Hit {
    cursor: i64,
    session_id: i64,
    bot_id: i64,
    role: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    author_bot: Option<i64>,
    created_at_ms: i64,
    snippet: String,
}

impl From<Found> for Hit {
    fn from(found: Found) -> Self {
        Self {
            cursor: found.cursor,
            session_id: found.session_id,
            bot_id: found.bot_id,
            role: match (&found.author, found.by_user) {
                (Some(_), _) => "post",
                (None, true) => "user",
                (None, false) => "assistant",
            },
            author_bot: found.author.is_some().then_some(found.author_bot),
            author: found.author,
            created_at_ms: found.created_at_ms,
            snippet: window(&found.text, found.lead, found.cut, found.more),
        }
    }
}

/// A SQL window with `lead` characters of extra left context. Move its start
/// back to a complete token when the ordinary snippet would start inside one.
pub(super) fn window(text: &str, lead: i32, cut: bool, more: bool) -> String {
    let mut start = text
        .char_indices()
        .nth(lead as usize)
        .map_or(text.len(), |(at, _)| at);
    if let Some((token, _)) =
        chat_links::tokens(text).find(|(token, _)| token.start < start && start < token.end)
    {
        start = token.start;
    }
    snippet(&text[start..], cut || start > 0, more)
}

/// Raw `text` on one line, at most [`SNIPPET_CHARS`] displayed characters of
/// it, with `…` where text was left out: before it when `cut`, after it when
/// `more`. Decode before cutting, once even for encoded token-shaped labels.
pub fn snippet(text: &str, cut: bool, more: bool) -> String {
    let text = if more {
        chat_links::prefix(text)
    } else {
        chat_links::titles(text)
    };
    let mut line = String::new();
    if cut {
        line.push('…');
    }
    let start = line.len();
    for word in text.split_whitespace() {
        if line.len() > start {
            line.push(' ');
        }
        line.push_str(word);
    }
    let end = line[start..]
        .char_indices()
        .nth(SNIPPET_CHARS)
        .map(|(at, _)| start + at);
    if let Some(end) = end {
        line.truncate(end);
    }
    if more || end.is_some() {
        line.push('…');
    }
    line
}

#[derive(Debug, Serialize)]
struct Page {
    results: Vec<Hit>,
    next: Option<i64>,
    partial: bool,
}

impl Page {
    /// The page of `found`, which has one more than [`LIMIT`] when there is
    /// another page. Messages before `older`, if any, were not searched.
    fn new(mut found: Vec<Found>, older: Option<i64>) -> Self {
        let full = found.len() > LIMIT;
        found.truncate(LIMIT);
        Self {
            next: found
                .last()
                .filter(|_| full)
                .map(|last| last.event)
                .or(older),
            partial: older.is_some() && found.len() < LIMIT,
            results: found.into_iter().map(Hit::from).collect(),
        }
    }
}

/// `POST /api/chat/search`.
pub async fn post(State(state): State<Services>, request: Request) -> Response {
    if let Err(fault) = api::device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let friends = match posts::listed(&state, request.extensions()).await {
        Ok(friends) => friends,
        Err(fault) => return http::fault(fault),
    };
    let Search { q, before } = match api::read_json(request).await {
        Ok(search) => search,
        Err(response) => return response,
    };
    let page = async {
        let query = Query::new(&q, friends)?;
        let before = before.unwrap_or(i64::MAX);
        if before < 1 {
            return Err(Fault::Invalid);
        }
        let _permit = SEARCHES.acquire().await.map_err(|_| Fault::Unavailable)?;
        find(&state.pool, &query, before, BUDGET).await
    };
    match page.await {
        Ok(page) => api::respond(StatusCode::OK, &page),
        Err(fault) => http::fault(fault),
    }
}

/// The page of messages before `before`.
async fn find(pool: &PgPool, query: &Query, before: i64, budget: Budget) -> Result<Page, Fault> {
    let started = Instant::now();
    let mut found = Vec::new();
    let mut before = before;
    let mut messages = budget.messages;
    let mut patterns = query.patterns.as_slice();
    loop {
        let first = messages == budget.messages;
        let (hits, older) = match read(pool, query, before, messages, found.len()).await {
            // What was found before this statement still counts.
            Err(error) if !first && timed_out(&error) => {
                return Ok(Page::new(found, Some(before)));
            }
            read => read?,
        };
        found.extend(hits);
        let Some(older) = older.filter(|_| found.len() <= LIMIT) else {
            return Ok(Page::new(found, None));
        };
        before = older;
        if !patterns.is_empty() {
            match indexed(pool, query, patterns, before, found.len()).await {
                Ok(hits) => {
                    found.extend(hits);
                    return Ok(Page::new(found, None));
                }
                // Too many messages have these words somewhere: read on.
                Err(error) if timed_out(&error) => patterns = &[],
                Err(error) => return Err(error.into()),
            }
        }
        if started.elapsed() >= budget.time {
            return Ok(Page::new(found, Some(before)));
        }
        messages = (messages * 4).min(MAX_MESSAGES);
    }
}

/// Whether the server ended the statement at its time limit.
fn timed_out(error: &sqlx::Error) -> bool {
    db::DbFailure::from_sqlx(error).sqlstate() == Some("57014")
}

/// What the page with `have` results still needs from the newest `messages`
/// before `before`, and where to go on, `None` when there are no older ones.
async fn read(
    pool: &PgPool,
    query: &Query,
    before: i64,
    messages: i64,
    have: usize,
) -> Result<(Vec<Found>, Option<i64>), sqlx::Error> {
    let mut tx = db::bounded(pool, READING).await?;
    // Never a prepared plan: the best one depends on the values.
    let (count, oldest, events): (i64, Option<i64>, Vec<i64>) = sqlx::query_as(READ)
        .bind(&query.words)
        .bind(query.caseless)
        .bind(before)
        .bind(messages)
        .bind(query.friends)
        .persistent(false)
        .fetch_one(&mut *tx)
        .await?;
    let hits = show(&mut tx, query, events, have).await?;
    tx.commit().await?;
    Ok((hits, oldest.filter(|_| count == messages)))
}

/// What the page with `have` results still needs from all messages before
/// `before`, by the trigram indexes.
async fn indexed(
    pool: &PgPool,
    query: &Query,
    patterns: &[String],
    before: i64,
    have: usize,
) -> Result<Vec<Found>, sqlx::Error> {
    let mut tx = db::bounded(pool, INDEXED).await?;
    let events: Vec<i64> = sqlx::query_scalar(AssertSqlSafe(lookup(patterns.len())))
        .bind(&query.words)
        .bind(query.caseless)
        .bind(before)
        .bind(patterns)
        .bind(query.friends)
        .persistent(false)
        .fetch_one(&mut *tx)
        .await?;
    let hits = show(&mut tx, query, events, have).await?;
    tx.commit().await?;
    Ok(hits)
}

/// The newest of `events` as results, until the page with `have` of them has
/// one more than [`LIMIT`].
async fn show(
    tx: &mut sqlx::PgTransaction<'_>,
    query: &Query,
    mut events: Vec<i64>,
    have: usize,
) -> Result<Vec<Found>, sqlx::Error> {
    events.sort_unstable_by_key(|&event| Reverse(event));
    let need = (LIMIT + 1).saturating_sub(have);
    let mut hits: Vec<Found> = Vec::new();
    let mut rest = events.as_slice();
    // An event of an imported message already shown leaves its place free.
    while hits.len() < need && !rest.is_empty() {
        let (newest, older) = rest.split_at(rest.len().min(need - hits.len()));
        let rows: Vec<Found> = sqlx::query_as(SHOW)
            .bind(&query.words)
            .bind(query.caseless)
            .bind(newest)
            .bind(SNIPPET_LEAD as i32)
            .bind(query.friends)
            .bind(SNIPPET_WINDOW)
            .bind(chat_links::MAX_TOKEN_CHARS as i32)
            .persistent(false)
            .fetch_all(&mut **tx)
            .await?;
        hits.extend(rows);
        rest = older;
    }
    Ok(hits)
}

#[cfg(test)]
mod tests;
