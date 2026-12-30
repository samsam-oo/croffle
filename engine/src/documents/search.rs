//! Ranked discovery over one bot's documents (`op: "search"`). Shared skills
//! are found for no bot, not even the one they came from: `/skill list` has
//! them.
//!
//! Every filter (status, tags, metadata, dates, links, phrase) applies in
//! SQL before ranking and paging, so totals and pages are consistent.
//! Keyword matching is case-insensitive substring search per query word
//! (no minimum length, so two-syllable Korean words match) over title,
//! aliases, tags, summary, and body, plus `pg_trgm` typo tolerance for
//! words of four or more characters (body typos through the chunk index).
//! Semantic candidates come from [`super::embeddings::nearest`]; hybrid
//! mode fuses keyword and semantic ranks (reciprocal rank fusion) and falls
//! back to keyword-only, saying so in the response, when embeddings are
//! unavailable. Query text is never logged.
//!
//! [`topics`] is the same search over active learned topics alone, for the
//! engine's own lookups: Dream and the notes recalled with a message.

use std::time::Duration;

use crate::db::PgPool;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::FromRow;
use sqlx::postgres::PgRow;
use sqlx::types::Json;

use crate::keywords::PARTICLES;
use crate::{Fault, db, guard};

/// The `search` operation, for the agent tool description.
pub(crate) const HELP: &str = "search: find this bot's documents, best first. All fields optional: \
q (words, case-insensitive; each word matches as a substring of the title, aliases, tags, summary, or body, \
so two-syllable Korean words and words with trailing particles such as 회의를 work; words of 4+ characters \
also match small typos; with embeddings, also by meaning), phrase (exact substring, case-insensitive), \
tags (all must be present), status (active|proposed|accepted|superseded|archived; archived documents are \
hidden unless asked for), metadata (JSON object the document's metadata must contain), from and to \
(YYYY-MM-DD, inclusive, by last update in UTC), linked_from (id: documents that document links to), \
linked_to (id: documents that link to it), limit (1-50, default 10), offset, mode (hybrid default, keyword, \
semantic). An empty q lists the most recently updated first. Returns {results:[{id,title,summary,version,\
status,tags,aliases,metadata,updated_at,snippet,score,keyword,similarity}],total,limit,offset,mode,semantic}; \
semantic is \"unavailable\" when hybrid search fell back to keywords only. Use read for full content.";

const DEFAULT_LIMIT: i64 = 10;
const MAX_LIMIT: i64 = 50;
const MAX_OFFSET: i64 = 10_000;
/// Most characters of `q` or `phrase`.
pub(super) const MAX_QUERY: usize = 512;
pub(super) const MAX_WORDS: usize = 16;
const MAX_TAGS: usize = 32;
const MAX_TAG: usize = 180;
const STATUSES: [&str; 5] = ["active", "proposed", "accepted", "superseded", "archived"];
/// `pg_trgm` word similarity a typo needs, for body chunks (`<%`) and in
/// the query below for short fields.
const TYPO_THRESHOLD: &str = "0.5";

/// How long one search may hold up its caller.
#[derive(Clone, Copy)]
pub(super) struct Limits {
    /// Embedding the query; keywords alone answer after that.
    pub(super) embedding: Duration,
    /// Each database statement, ended by the server; `None` for no limit.
    pub(super) statement: Option<Duration>,
}

impl Limits {
    /// For a search the caller asked for or that runs in the background.
    pub(super) const PATIENT: Self = Self {
        embedding: Duration::from_secs(10),
        statement: None,
    };
}

pub(super) async fn set_threshold(db: &mut sqlx::PgConnection) -> Result<(), Fault> {
    sqlx::query("SELECT set_config('pg_trgm.word_similarity_threshold', $1, true)")
        .bind(TYPO_THRESHOLD)
        .execute(db)
        .await?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    #[serde(rename = "op")]
    _op: Op,
    q: Option<String>,
    phrase: Option<String>,
    tags: Option<Vec<String>>,
    status: Option<String>,
    metadata: Option<Map<String, Value>>,
    from: Option<String>,
    to: Option<String>,
    linked_from: Option<i64>,
    linked_to: Option<i64>,
    limit: Option<i64>,
    offset: Option<i64>,
    mode: Option<Mode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Op {
    Search,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
enum Mode {
    #[default]
    Hybrid,
    Keyword,
    Semantic,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Hybrid => "hybrid",
            Self::Keyword => "keyword",
            Self::Semantic => "semantic",
        }
    }
}

/// Both document search and the device library rank `base` (the rows
/// visible to that caller) against the distinct lower-case `toks`.
macro_rules! keyword_matches {
    ($enabled:literal) => {
        concat!(
            r#"
fuzzy AS (
    SELECT c.document_id AS id, t.tok,
           max(word_similarity(t.tok, c.content))::float8 AS near
    FROM toks t
    JOIN croffle.document_chunks c ON t.tok <% c.content
    WHERE "#,
            $enabled,
            r#" AND char_length(t.tok) >= 4
      AND c.document_id IN (SELECT id FROM base)
    GROUP BY c.document_id, t.tok
),
matches AS (
    SELECT b.id, count(*) FILTER (WHERE m.points > 0) AS hits, sum(m.points) AS points
    FROM base b
    CROSS JOIN toks t
    LEFT JOIN fuzzy f ON f.id = b.id AND f.tok = t.tok
    CROSS JOIN LATERAL (
        SELECT CASE WHEN char_length(t.tok) >= 4 THEN GREATEST(
                   word_similarity(t.tok, b.title),
                   word_similarity(t.tok, b.summary),
                   word_similarity(t.tok, array_to_string(b.aliases, ' ')),
                   word_similarity(t.tok, array_to_string(b.tags, ' ')))::float8
               ELSE 0 END AS near
    ) AS n
    CROSS JOIN LATERAL (
        SELECT GREATEST(
            CASE WHEN strpos(lower(b.title), t.tok) > 0 THEN 3 ELSE 0 END,
            CASE WHEN EXISTS (SELECT 1 FROM unnest(b.aliases) AS a
                              WHERE strpos(lower(a), t.tok) > 0) THEN 2.5 ELSE 0 END,
            CASE WHEN EXISTS (SELECT 1 FROM unnest(b.tags) AS g
                              WHERE lower(g) = t.tok) THEN 2 ELSE 0 END,
            CASE WHEN strpos(lower(b.summary), t.tok) > 0 THEN 1.5 ELSE 0 END,
            CASE WHEN strpos(b.body, t.tok) > 0 THEN 1 ELSE 0 END,
            CASE WHEN n.near >= 0.5 THEN 2 * n.near ELSE 0 END,
            COALESCE(0.75 * f.near, 0)
        )::float8 AS points
    ) AS m
    WHERE "#,
            $enabled,
            r#"
    GROUP BY b.id
)"#
        )
    };
}
pub(super) use keyword_matches;

/// A short excerpt around the first hit, or the start of the best
/// passage, summary or body. Only inspect documents on the current page.
macro_rules! snippet {
    ($phrase:literal) => {
        concat!(
            r#"
        CROSS JOIN LATERAL (
            SELECT COALESCE(NULLIF(strpos(p.body, lower("#, $phrase, r#")), 0),
                            (SELECT min(w.at) FROM (SELECT strpos(p.body, t.tok) AS at FROM toks t) AS w
                             WHERE w.at > 0)) AS at
        ) AS hit
        CROSS JOIN LATERAL (SELECT GREATEST(hit.at - 80, 1) AS start) AS cut
        CROSS JOIN LATERAL (
            SELECT btrim(regexp_replace(CASE
                WHEN hit.at IS NOT NULL THEN
                    CASE WHEN cut.start > 1 THEN '…' ELSE '' END
                    || substring(p.content FROM cut.start FOR 240)
                    || CASE WHEN cut.start + 240 <= char_length(p.content) THEN '…' ELSE '' END
                WHEN p.chunk IS NOT NULL THEN
                    left(p.chunk, 240) || CASE WHEN char_length(p.chunk) > 240 THEN '…' ELSE '' END
                WHEN p.summary <> '' THEN
                    left(p.summary, 240) || CASE WHEN char_length(p.summary) > 240 THEN '…' ELSE '' END
                ELSE
                    left(p.content, 240) || CASE WHEN char_length(p.content) > 240 THEN '…' ELSE '' END
            END, '\s+', ' ', 'g')) AS snippet
        ) AS x"#
        )
    };
}
pub(super) use snippet;

/// Parameters: $1 bot, $2 words, $3 trimmed q, $4 phrase, $5 tags,
/// $6 status, $7 metadata, $8 from, $9 to, $10 linked_from, $11 linked_to,
/// $12..$14 semantic ids, similarities, chunks, $15 keyword matching on,
/// $16 limit, $17 offset, $18 only active learned topics.
macro_rules! ranked_page {
    () => {
        concat!(
            r#"
WITH toks AS (
    SELECT DISTINCT lower(t) AS tok FROM unnest($2::text[]) AS t
),
sem AS (
    SELECT s.id, s.similarity, s.chunk,
           row_number() OVER (ORDER BY s.similarity DESC, s.id) AS rank
    FROM unnest($12::bigint[], $13::float8[], $14::text[]) AS s (id, similarity, chunk)
),
base AS MATERIALIZED (
    SELECT d.id, d.title, d.summary, d.version, d.status, d.tags, d.aliases,
           d.metadata, d.updated_at, d.content, lower(d.content) AS body
    FROM croffle.documents d
    WHERE d.bot_id = $1 AND NOT d.shared AND d.skill_bot_ids IS NULL
      AND (NOT $18 OR ("#,
            dream_topic!(),
            r#"))
      AND CASE WHEN $6::text IS NULL THEN d.status <> 'archived' ELSE d.status = $6 END
      AND d.tags @> $5::text[]
      AND d.metadata @> $7::jsonb
      AND ($8::date IS NULL OR d.updated_at >= $8::date::timestamp AT TIME ZONE 'UTC')
      AND ($9::date IS NULL OR d.updated_at < ($9::date + 1)::timestamp AT TIME ZONE 'UTC')
      AND ($10::bigint IS NULL OR EXISTS (
          SELECT 1 FROM croffle.document_links l
          WHERE l.bot_id = $1 AND l.source_id = $10 AND l.target_id = d.id))
      AND ($11::bigint IS NULL OR EXISTS (
          SELECT 1 FROM croffle.document_links l
          WHERE l.bot_id = $1 AND l.source_id = d.id AND l.target_id = $11))
      AND ($4::text IS NULL
           OR strpos(lower(d.title), lower($4)) > 0
           OR strpos(lower(d.summary), lower($4)) > 0
           OR strpos(lower(d.content), lower($4)) > 0
           OR EXISTS (SELECT 1 FROM unnest(d.aliases) AS a WHERE strpos(lower(a), lower($4)) > 0))
      AND ($15 OR d.id IN (SELECT id FROM sem))
),"#,
            keyword_matches!("$15"),
            r#",
ranked AS (
    SELECT b.*, m.hits,
           CASE WHEN m.hits > 0 THEN m.hits * 10 + m.points END AS keyword,
           ($15 AND $3 <> '' AND (lower(b.title) = lower($3)
               OR EXISTS (SELECT 1 FROM unnest(b.aliases) AS a WHERE lower(a) = lower($3))))
               AS exact,
           s.similarity, s.rank AS sem_rank, s.chunk
    FROM base b
    LEFT JOIN matches m ON m.id = b.id
    LEFT JOIN sem s ON s.id = b.id AND (NOT $18 OR strpos(b.content, s.chunk) > 0)
),
kept AS (
    SELECT r.*,
           CASE WHEN r.keyword IS NOT NULL
                THEN rank() OVER (ORDER BY r.keyword DESC NULLS LAST) END AS kw_rank
    FROM ranked r
    WHERE $3 = '' OR r.exact OR r.keyword IS NOT NULL OR r.sem_rank IS NOT NULL
),
found AS (
    SELECT k.*,
           (CASE WHEN k.exact THEN 1 ELSE 0 END
            + COALESCE(1.0 / (60 + k.kw_rank), 0)
            + COALESCE(1.0 / (60 + k.sem_rank), 0))::float8 AS score
    FROM kept k
),
page AS (
    SELECT f.*,
           row_number() OVER (ORDER BY f.score DESC, f.updated_at DESC, f.id DESC) AS ord
    FROM found f
    ORDER BY ord
    LIMIT $16 OFFSET $17
)"#
        )
    };
}

const QUERY: &str = concat!(
    ranked_page!(),
    r#"
SELECT
    (SELECT count(*) FROM found),
    COALESCE((
        SELECT jsonb_agg(jsonb_build_object(
            'id', p.id, 'title', p.title, 'summary', p.summary, 'version', p.version,
            'status', p.status, 'tags', p.tags, 'aliases', p.aliases, 'metadata', p.metadata,
            'updated_at', to_char(p.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
            'snippet', x.snippet, 'score', p.score, 'keyword', p.keyword,
            'similarity', p.similarity
        ) ORDER BY p.ord)
        FROM page p"#,
    snippet!("$4"),
    r#"
    ), '[]'::jsonb)
"#
);

/// Whether the lower-case term `$term` occurs in `$text`, not only with a
/// typo. A Latin word of up to three letters has to start a word there.
macro_rules! says {
    ($text:literal, $term:literal) => {
        concat!(
            "CASE WHEN ",
            $term,
            r" ~ '^[a-z0-9]{1,3}$' THEN lower(",
            $text,
            r") ~ ('\m' || ",
            $term,
            ") ELSE strpos(lower(",
            $text,
            "), ",
            $term,
            ") > 0 END"
        )
    };
}
pub(super) use says;

const TOPICS: &str = concat!(
    ranked_page!(),
    r#"
SELECT p.id, p.title, x.snippet, p.similarity, p.chunk, COALESCE(p.hits, 0) AS hits,
       EXISTS (SELECT 1 FROM toks t, unnest(p.title || p.aliases) AS name
               WHERE "#,
    says!("name", "t.tok"),
    r#") AS named
FROM page p"#,
    snippet!("$4"),
    r#"
ORDER BY p.ord
"#
);

/// A learned topic found for the engine itself.
#[derive(FromRow)]
pub(super) struct Topic {
    pub(super) id: i64,
    pub(super) title: String,
    /// As in the answer of a search.
    pub(super) snippet: String,
    similarity: Option<f64>,
    /// The passage closest in meaning, when embeddings were available.
    pub(super) chunk: Option<String>,
    /// How many distinct words of the query it has, typos included.
    pub(super) hits: i64,
    /// Whether its title or an alias has one of them.
    pub(super) named: bool,
}

impl Topic {
    /// Whether its meaning is at least as close as the cosine similarity
    /// `floor`. Nearest-neighbor search ranks even unrelated documents.
    pub(super) fn near(&self, floor: f64) -> bool {
        self.similarity.is_some_and(|s| s >= floor)
    }
}

/// Which documents a search considers at all.
#[derive(Default)]
struct Filter {
    phrase: Option<String>,
    tags: Vec<String>,
    status: Option<String>,
    metadata: Json<Map<String, Value>>,
    from: Option<String>,
    to: Option<String>,
    linked_from: Option<i64>,
    linked_to: Option<i64>,
    topics_only: bool,
}

/// Semantic candidates, best first, as parallel columns.
#[derive(Default)]
struct Near {
    ids: Vec<i64>,
    similarities: Vec<f64>,
    chunks: Vec<String>,
}

impl Near {
    async fn load(
        pool: &PgPool,
        bot: i64,
        q: &str,
        topics_only: bool,
        limits: Limits,
    ) -> Result<Self, Fault> {
        let mut near = Self::default();
        for (id, similarity, chunk) in
            super::embeddings::nearest(pool, bot, q, topics_only, limits).await?
        {
            near.ids.push(id);
            near.similarities.push(similarity);
            near.chunks.push(chunk);
        }
        Ok(near)
    }
}

/// One run of [`QUERY`] or [`TOPICS`].
struct Page<'a> {
    bot: i64,
    q: &'a str,
    words: &'a [String],
    filter: Filter,
    near: Near,
    keywords: bool,
    limit: i64,
    offset: i64,
}

impl Page<'_> {
    async fn fetch<T>(
        self,
        pool: &PgPool,
        query: &'static str,
        statement: Option<Duration>,
    ) -> Result<Vec<T>, Fault>
    where
        T: for<'r> FromRow<'r, PgRow> + Send + Unpin,
    {
        let mut tx = match statement {
            Some(limit) => db::bounded(pool, limit).await?,
            None => pool.begin().await?,
        };
        set_threshold(&mut tx).await?;
        let rows = sqlx::query_as(query)
            .bind(self.bot)
            .bind(self.words)
            .bind(self.q)
            .bind(self.filter.phrase)
            .bind(self.filter.tags)
            .bind(self.filter.status)
            .bind(self.filter.metadata)
            .bind(self.filter.from)
            .bind(self.filter.to)
            .bind(self.filter.linked_from)
            .bind(self.filter.linked_to)
            .bind(self.near.ids)
            .bind(self.near.similarities)
            .bind(self.near.chunks)
            .bind(self.keywords)
            .bind(self.limit)
            .bind(self.offset)
            .bind(self.filter.topics_only)
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows)
    }
}

/// Runs a `search` request for `bot`. [`Fault::Invalid`] for malformed or
/// out-of-bounds fields; [`Fault::Unavailable`] when `mode` is `semantic`
/// and embeddings cannot be used.
pub(crate) async fn run(pool: &PgPool, bot: i64, request: Value) -> Result<Value, Fault> {
    let request: Request = serde_json::from_value(request).map_err(|_| Fault::Invalid)?;
    let q = request.q.as_deref().unwrap_or("").trim();
    let phrase = request.phrase.filter(|phrase| !phrase.is_empty());
    let tags = request.tags.unwrap_or_default();
    let metadata = request.metadata.unwrap_or_default();
    let mode = request.mode.unwrap_or_default();
    let limit = request.limit.unwrap_or(DEFAULT_LIMIT).min(MAX_LIMIT);
    let offset = request.offset.unwrap_or(0);
    let from = date(request.from)?;
    let to = date(request.to)?;

    if q.chars().count() > MAX_QUERY
        || phrase
            .as_ref()
            .is_some_and(|phrase| phrase.chars().count() > MAX_QUERY)
        || tags.len() > MAX_TAGS
        || tags
            .iter()
            .any(|tag| tag.is_empty() || tag.chars().count() > MAX_TAG)
        || request
            .status
            .as_deref()
            .is_some_and(|status| !STATUSES.contains(&status))
        || limit < 1
        || !(0..=MAX_OFFSET).contains(&offset)
        || matches!((&from, &to), (Some(from), Some(to)) if from > to)
        || (mode == Mode::Semantic && q.is_empty())
    {
        return Err(Fault::Invalid);
    }
    guard::check(q)?;
    if let Some(phrase) = &phrase {
        guard::check(phrase)?;
    }
    for tag in &tags {
        guard::check(tag)?;
    }
    let metadata = Json(metadata);
    guard::check(&json!(metadata).to_string())?;

    let (semantic, near) = if q.is_empty() || mode == Mode::Keyword {
        ("skipped", Near::default())
    } else {
        match Near::load(pool, bot, q, false, Limits::PATIENT).await {
            Ok(near) => ("ok", near),
            Err(Fault::Unavailable) if mode == Mode::Hybrid => ("unavailable", Near::default()),
            Err(fault) => return Err(fault),
        }
    };
    let page = Page {
        bot,
        q,
        words: &words(q),
        filter: Filter {
            phrase,
            tags,
            status: request.status,
            metadata,
            from,
            to,
            linked_from: request.linked_from,
            linked_to: request.linked_to,
            topics_only: false,
        },
        near,
        keywords: mode != Mode::Semantic,
        limit,
        offset,
    };
    let (total, Json(results)): (i64, Json<Value>) = page
        .fetch(pool, QUERY, None)
        .await?
        .pop()
        .ok_or(Fault::Unavailable)?;

    Ok(json!({
        "results": results,
        "total": total,
        "limit": limit,
        "offset": offset,
        "mode": mode.name(),
        "semantic": semantic,
    }))
}

/// The bot's active learned topics for `q` (at most [`MAX_QUERY`]
/// characters) and its match `words`, best first, by keywords alone while
/// embeddings are unavailable or late. Every topic with an embedding is a
/// candidate: the caller decides with [`Topic::near`] and the words found
/// which ones have anything to do with `q`. Never counts as a recall.
pub(super) async fn topics(
    pool: &PgPool,
    bot: i64,
    q: &str,
    words: &[String],
    limit: i64,
    limits: Limits,
) -> Result<Vec<Topic>, Fault> {
    guard::check(q)?;
    let near = match Near::load(pool, bot, q, true, limits).await {
        Ok(near) => near,
        Err(Fault::Unavailable) => Near::default(),
        Err(fault) => return Err(fault),
    };
    Page {
        bot,
        q,
        words,
        filter: Filter {
            topics_only: true,
            ..Filter::default()
        },
        near,
        keywords: true,
        limit,
        offset: 0,
    }
    .fetch(pool, TOPICS, limits.statement)
    .await
}

/// The distinct match words of `q`: split on whitespace, surrounding
/// punctuation and a trailing Korean particle dropped.
pub(super) fn words(q: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in q.split_whitespace() {
        let word = stem(word.trim_matches(|c: char| !c.is_alphanumeric()));
        if !word.is_empty() && !words.iter().any(|known| known == word) {
            words.push(word.to_owned());
            if words.len() == MAX_WORDS {
                break;
            }
        }
    }
    words
}

/// `word` without a trailing Korean particle when at least two Hangul
/// syllables remain, so `회의를` matches `회의록`.
fn stem(word: &str) -> &str {
    for particle in PARTICLES {
        if let Some(rest) = word.strip_suffix(particle)
            && rest.chars().count() >= 2
            && rest.chars().all(hangul)
        {
            return rest;
        }
    }
    word
}

fn hangul(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

/// A `YYYY-MM-DD` calendar date, unchanged; [`Fault::Invalid`] otherwise.
pub(super) fn date(value: Option<String>) -> Result<Option<String>, Fault> {
    let Some(value) = value else {
        return Ok(None);
    };
    let part = |range: std::ops::Range<usize>| -> Option<u32> {
        let digits = value.get(range)?;
        if digits.bytes().all(|b| b.is_ascii_digit()) {
            digits.parse().ok()
        } else {
            None
        }
    };
    let valid = value.len() == 10
        && value.get(4..5) == Some("-")
        && value.get(7..8) == Some("-")
        && match (part(0..4), part(5..7), part(8..10)) {
            (Some(year), Some(month), Some(day)) if year >= 1 => {
                let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
                let days = match month {
                    1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                    4 | 6 | 9 | 11 => 30,
                    2 if leap => 29,
                    2 => 28,
                    _ => 0,
                };
                (1..=days).contains(&day)
            }
            _ => false,
        };
    if valid {
        Ok(Some(value))
    } else {
        Err(Fault::Invalid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_keep_short_korean_and_drop_particles() {
        assert_eq!(
            words("회의를  \"Kubernetes\", 회의를 서울"),
            ["회의", "Kubernetes", "서울"]
        );
        assert_eq!(words("포도 은"), ["포도", "은"]);
        assert!(words(" ?! ").is_empty());
    }

    #[test]
    fn dates_must_be_real_calendar_days() {
        assert_eq!(
            date(Some("2024-02-29".to_owned())),
            Ok(Some("2024-02-29".to_owned()))
        );
        for bad in [
            "2023-02-29",
            "2024-13-01",
            "2024-1-01",
            "0000-01-01",
            "2024-01-01T00",
            "２024-01-01",
        ] {
            assert_eq!(date(Some(bad.into())), Err(Fault::Invalid), "{bad}");
        }
    }
}
