//! What `search_knowledge` may read of the grant's bot, as it is at the
//! time of the call: MEMORY and the bot's ordinary documents ([`FIND`]).
//! Nothing is copied or kept.
//!
//! SOUL, the USER profile, tasks, skills, the automatic archive of old
//! notes, archived and superseded documents, earlier versions, and every
//! document of another bot are never read. A document's summary, tags, and
//! aliases only help to find it. One that carries a credential-shaped text
//! is withheld whole.
//!
//! A [`Query`] matches words and, while the embedding service runs, meaning,
//! so a question also finds documents in another language. Of a long
//! document only passages that match are given ([`excerpt`]).

use std::borrow::Cow;

use crate::db::PgPool;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};

use crate::documents::search;
use crate::{Fault, guard};

/// Longest body given of a document, in bytes.
const MAX_EXCERPT: usize = 4 * 1024;
/// Most documents one search finds.
const DOCUMENTS: usize = 8;
/// Most documents read for them, so that withheld ones leave room.
const CANDIDATES: i64 = 32;
/// Most terms of a query that are matched.
const MAX_TERMS: usize = 64;
/// Longest start of a Hangul word that is matched, in syllables.
const MAX_PREFIX: usize = 6;
/// Most characters compared by meaning, as many as the search takes.
const MAX_MEANING: usize = 512;
/// Most documents taken from the comparison by meaning.
const NEAREST: i64 = 50;
/// Size of the passages an excerpt is made of, in bytes.
const PASSAGE: usize = 1000;
/// Stands for the text left out between two passages.
const GAP: &str = "\n…\n";

/// The documents of bot `$1` that hold any of the terms `$2` or are among
/// the nearest `$3`, with their matching text `$4`, best first. At most
/// `$5`.
///
/// A term counts for more the fewer documents hold it. The ranks by terms
/// and by meaning are fused as in the bot's own search.
const FIND: &str = r"
WITH near AS (
    SELECT n.id, n.near, n.rank
    FROM unnest($3::bigint[], $4::text[]) WITH ORDINALITY AS n (id, near, rank)
),
docs AS MATERIALIZED (
    SELECT d.id,
           lower(croffle.document_text(d.title, d.summary, d.aliases, d.tags, d.content)) AS text
    FROM croffle.bot_contexts x
    JOIN croffle.documents d ON d.bot_id = x.bot_id
    WHERE x.bot_id = $1
      AND d.id <> x.soul_document_id
      AND d.content ~ '\S'
      AND (d.id = x.memory_document_id
           OR (d.status NOT IN ('archived', 'superseded')
               AND COALESCE(d.metadata->>'kind', '') NOT IN ('task', 'skill', 'archive')
               AND NOT EXISTS (SELECT 1 FROM croffle.skill_activations a
                               WHERE a.document_id = d.id)))
),
hits AS (
    SELECT docs.id, t.term
    FROM docs JOIN unnest($2::text[]) AS t (term) ON strpos(docs.text, t.term) > 0
),
weights AS (
    SELECT h.term, ln((SELECT count(*) + 1 FROM docs)::float8 / count(*)) AS weight
    FROM hits h GROUP BY h.term
),
matched AS (
    SELECT h.id, rank() OVER (ORDER BY sum(w.weight) DESC) AS rank
    FROM hits h JOIN weights w ON w.term = h.term GROUP BY h.id
)
SELECT d.id, d.title, d.content, n.near
FROM docs
JOIN croffle.documents d ON d.id = docs.id
LEFT JOIN matched m ON m.id = docs.id
LEFT JOIN near n ON n.id = docs.id
WHERE m.id IS NOT NULL OR n.id IS NOT NULL
ORDER BY COALESCE(1.0 / (60 + m.rank), 0) + COALESCE(1.0 / (60 + n.rank), 0) DESC,
         d.updated_at DESC, d.id DESC
LIMIT $5";

/// What a query is matched by.
pub(super) struct Query {
    terms: Vec<String>,
    /// The documents nearest in meaning, closest first, and the text of
    /// each that matched. Not filtered: only [`FIND`] decides what is read.
    near: (Vec<i64>, Vec<String>),
}

/// A document as it was read.
#[derive(sqlx::FromRow)]
pub(super) struct Document {
    pub(super) id: i64,
    pub(super) title: String,
    content: String,
    near: Option<String>,
}

impl Query {
    /// Matches `text`, which the guard has checked, against what `bot`
    /// knows.
    pub(super) async fn new(pool: &PgPool, bot: i64, text: &str) -> Result<Self, Fault> {
        let request = json!({
            "op": "search", "mode": "semantic", "q": beginning(text), "limit": NEAREST,
        });
        let found = match search::run(pool, bot, request).await {
            Ok(found) => found,
            // Without embeddings the words alone decide.
            Err(Fault::Unavailable) => Value::Null,
            Err(fault) => return Err(fault),
        };
        let near = found["results"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|hit| Some((hit["id"].as_i64()?, hit["snippet"].as_str()?.to_owned())))
            .unzip();
        Ok(Self {
            terms: terms(text),
            near,
        })
    }

    /// Whether the text had no word at all.
    pub(super) fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// The matching documents of `bot`, best first.
    pub(super) async fn documents(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        bot: i64,
    ) -> Result<Vec<Document>, Fault> {
        let found: Vec<Document> = sqlx::query_as(FIND)
            .bind(bot)
            .bind(&self.terms)
            .bind(&self.near.0)
            .bind(&self.near.1)
            .bind(CANDIDATES)
            .fetch_all(&mut **tx)
            .await?;
        Ok(found
            .into_iter()
            // Checked whole: an excerpt can cut a credential past recognition.
            .filter(|d| guard::check(&format!("{}\n{}", d.title, d.content)).is_ok())
            .take(DOCUMENTS)
            .collect())
    }

    /// At most [`MAX_EXCERPT`] bytes of `document`, where it matches.
    pub(super) fn body<'a>(&self, document: &'a Document) -> Cow<'a, str> {
        excerpt(
            &document.content,
            &self.terms,
            document.near.as_deref(),
            MAX_EXCERPT,
        )
    }
}

/// The start of `text` that is compared by meaning, cut between words
/// where it has any.
fn beginning(text: &str) -> &str {
    let Some((end, _)) = text.char_indices().nth(MAX_MEANING) else {
        return text;
    };
    let head = &text[..end];
    head.rfind(char::is_whitespace)
        .map_or(head, |at| &head[..at])
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Script {
    Hangul,
    Han,
    Hiragana,
    Katakana,
    Other,
}

impl Script {
    fn of(c: char) -> Self {
        match c {
            '\u{AC00}'..='\u{D7A3}' => Self::Hangul,
            '々'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{20000}'..='\u{3FFFF}' => Self::Han,
            '\u{3040}'..='\u{309F}' => Self::Hiragana,
            '\u{30A0}'..='\u{30FF}' => Self::Katakana,
            _ => Self::Other,
        }
    }
}

/// The first [`MAX_TERMS`] distinct terms of `text`, in lower case, each
/// matched as a substring.
///
/// A word is a term. Where endings and neighbors are written without a
/// space, its parts are terms too: the runs of one script (`croffle` of
/// `croffle을`), the starts of a Hangul run from two syllables on (`배포` of
/// `배포는`), and the pairs of a run of Han characters. A single syllable
/// after another script and Hiragana within a word are mostly grammar and
/// left out.
fn terms(text: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    let mut add = |term: &str| {
        let term = term.to_lowercase();
        if terms.len() < MAX_TERMS && !terms.contains(&term) {
            terms.push(term);
        }
    };
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        let mut rest = word;
        while let Some(first) = rest.chars().next() {
            let script = Script::of(first);
            let end = rest.find(|c| Script::of(c) != script).unwrap_or(rest.len());
            let (run, tail) = rest.split_at(end);
            let mixed = run.len() < word.len();
            if mixed && rest.len() == word.len() {
                add(word);
            }
            // Where each character of the run ends.
            let ends: Vec<usize> = run
                .char_indices()
                .map(|(at, c)| at + c.len_utf8())
                .collect();
            match script {
                Script::Hangul if ends.len() > 2 => {
                    for end in ends[1..ends.len().min(MAX_PREFIX)].iter().rev() {
                        add(&run[..*end]);
                    }
                }
                Script::Hangul if ends.len() == 1 && rest.len() < word.len() => {}
                Script::Han if ends.len() > 2 => {
                    let mut start = 0;
                    for pair in ends.windows(2) {
                        add(&run[start..pair[1]]);
                        start = pair[0];
                    }
                }
                Script::Hiragana if mixed => {}
                _ => add(run),
            }
            rest = tail;
        }
    }
    terms
}

/// `content` as it is when it fits `max` bytes, else its passages that hold
/// `terms` or the text `near`, those with the rarest first while they fit,
/// in their order and with [`GAP`] where text between them was left out.
/// Without any match, its beginning.
fn excerpt<'a>(content: &'a str, terms: &[String], near: Option<&str>, max: usize) -> Cow<'a, str> {
    let content = content.trim();
    if content.len() <= max {
        return Cow::Borrowed(content);
    }
    let passages = passages(content, PASSAGE.min(max.saturating_sub(GAP.len())));
    let mut counts = vec![0_usize; terms.len()];
    let mut held: Vec<Vec<usize>> = Vec::with_capacity(passages.len());
    for passage in &passages {
        let passage = passage.to_lowercase();
        let hits: Vec<usize> = (0..terms.len())
            .filter(|&term| passage.contains(terms[term].as_str()))
            .collect();
        for &term in &hits {
            counts[term] += 1;
        }
        held.push(hits);
    }
    let near = near.and_then(|near| locate(content, near)).and_then(|at| {
        let mut end = 0;
        passages.iter().position(|passage| {
            end += passage.len();
            at < end
        })
    });
    let mut ranked: Vec<(usize, f64)> = held
        .iter()
        .enumerate()
        .map(|(index, hits)| {
            let rare: f64 = hits.iter().map(|&term| 1.0 / counts[term] as f64).sum();
            (
                index,
                if near == Some(index) {
                    rare + 1.0
                } else {
                    rare
                },
            )
        })
        .filter(|(_, score)| *score > 0.0)
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    if ranked.is_empty() {
        ranked = (0..passages.len()).map(|index| (index, 0.0)).collect();
    }
    let mut left = max;
    let mut kept = Vec::new();
    for (index, _) in ranked {
        let cost = passages[index].len() + GAP.len();
        if cost <= left {
            left -= cost;
            kept.push(index);
        }
    }
    kept.sort_unstable();
    let mut text = String::with_capacity(max - left);
    let mut next = None;
    for index in kept {
        if next == Some(index) {
            text.push_str(passages[index]);
        } else {
            text.truncate(text.trim_end().len());
            if next.is_some() {
                text.push_str(GAP);
            }
            text.push_str(passages[index].trim_start());
        }
        next = Some(index + 1);
    }
    text.truncate(text.trim_end().len());
    Cow::Owned(text)
}

/// All of `text` in passages of at most `size` bytes, each ending after a
/// blank line, a line, or a word where one ends in its last two thirds.
fn passages(text: &str, size: usize) -> Vec<&str> {
    let mut passages = Vec::with_capacity(text.len() / size + 1);
    let mut rest = text;
    while rest.len() > size {
        let window = &rest[..rest.floor_char_boundary(size)];
        let end = ["\n\n", "\n", " "]
            .iter()
            .filter_map(|separator| window.rfind(separator).map(|at| at + separator.len()))
            .find(|end| *end >= size / 3)
            .unwrap_or(window.len());
        let (passage, tail) = rest.split_at(end);
        passages.push(passage);
        rest = tail;
    }
    passages.push(rest);
    passages
}

/// Where `snippet`, a part of `text` whose whitespace the search collapsed,
/// starts in it; `None` when the text changed since.
fn locate(text: &str, snippet: &str) -> Option<usize> {
    let wanted: Vec<char> = snippet
        .trim_matches('…')
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let first = *wanted.first()?;
    text.char_indices()
        .filter(|(_, c)| *c == first)
        .map(|(at, _)| at)
        .find(|at| {
            let mut found = text[*at..].chars().filter(|c| !c.is_whitespace());
            wanted.iter().all(|c| found.next() == Some(*c))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::testing::Database;

    /// Matches the words of `text` alone.
    fn words(text: &str) -> Query {
        Query {
            terms: terms(text),
            near: Default::default(),
        }
    }

    #[test]
    fn terms_reach_words_written_without_spaces() {
        assert_eq!(terms("Deploy the API, deploy!"), ["deploy", "the", "api"]);
        assert_eq!(terms("배포는 언제?"), ["배포는", "배포", "언제"]);
        assert_eq!(terms("croffle을"), ["croffle을", "croffle"]);
        assert_eq!(terms("3월"), ["3월", "3"]);
        assert_eq!(terms("部署在哪里"), ["部署", "署在", "在哪", "哪里"]);
        let japanese = terms("データベースはどこ");
        assert!(japanese.contains(&"データベース".to_owned()));
        assert!(!japanese.contains(&"はどこ".to_owned()));
        assert!(terms(" ?! ").is_empty());
        let long: String = (0..500).map(|n| format!("word{n} ")).collect();
        assert_eq!(terms(&long).len(), MAX_TERMS);
    }

    #[test]
    fn long_documents_are_cut_to_what_matches() {
        let filler = "아무 관련이 없는 문장입니다.\n".repeat(200);
        let content =
            format!("{filler}배포는 금요일 오후에 합니다.\n{filler}Rollback: Bravo.\n{filler}");
        let short = excerpt("  배포 ", &terms("x"), None, 100);
        assert!(matches!(short, Cow::Borrowed("배포")));

        let text = excerpt(&content, &terms("배포를 ROLLBACK"), None, MAX_EXCERPT);
        assert!(text.len() <= MAX_EXCERPT, "{}", text.len());
        assert!(text.contains("배포는 금요일 오후에 합니다."), "{text}");
        assert!(text.contains("Rollback: Bravo."), "{text}");
        assert!(text.contains(GAP), "{text}");

        // By meaning alone, from text with its whitespace collapsed.
        let near = "문장입니다. Rollback: Bravo. 아무 관련이…";
        let text = excerpt(&content, &terms("undo"), Some(near), 1200);
        assert!(text.contains("Rollback: Bravo."), "{text}");
        assert!(text.len() <= 1200, "{}", text.len());

        // Nothing matches, and nothing separates words.
        let content = "가".repeat(9000);
        let text = excerpt(&content, &terms("x"), Some("나"), 1000);
        assert!(!text.is_empty() && text.len() <= 1000, "{}", text.len());
        assert!(text.chars().all(|c| c == '가'));
    }

    async fn add(db: &Database, bot: i64, title: &str, content: &str, kind: &str) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.documents (bot_id, title, content, metadata) \
             VALUES ($1, $2, $3, jsonb_build_object('kind', $4::text)) RETURNING id",
        )
        .bind(bot)
        .bind(title)
        .bind(content)
        .bind(kind)
        .fetch_one(&db.pool)
        .await
        .expect("add a document")
    }

    async fn found(db: &Database, bot: i64, query: &Query) -> Vec<String> {
        let mut tx = db.pool.begin().await.expect("begin");
        let found = query.documents(&mut tx, bot).await.expect("find");
        found.into_iter().map(|document| document.title).collect()
    }

    #[tokio::test]
    async fn only_ordinary_documents_are_found_whatever_ranks_them() {
        let db = Database::create().await;
        let device = db.pair().await;
        let mut bots = Vec::new();
        for name in ["Alpha", "Bravo"] {
            let bot: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
            )
            .bind(name)
            .bind(device)
            .fetch_one(&db.pool)
            .await
            .expect("add a bot");
            bots.push(bot);
        }
        // SOUL, MEMORY, and USER all hold the word.
        sqlx::query("UPDATE croffle.documents SET content = '배포 원칙'")
            .execute(&db.pool)
            .await
            .expect("fill the context");
        let plan = add(&db, bots[0], "Plan", "배포는 금요일입니다.", "topic").await;
        add(&db, bots[0], "Other", "점심은 카레입니다.", "journal").await;
        for kind in ["task", "skill", "archive"] {
            add(&db, bots[0], kind, "배포", kind).await;
        }
        add(&db, bots[1], "Theirs", "배포", "topic").await;
        // Not a real credential.
        let leaked = format!("배포 ghp_{}", "a1B2c3D4e5F6".repeat(3));
        add(&db, bots[0], "Leaked", &leaked, "topic").await;

        let mut query = words("배포를 언제 하나요?");
        let mut titles = found(&db, bots[0], &query).await;
        titles.sort_unstable();
        assert_eq!(titles, ["MEMORY", "Plan"]);
        let unrelated = words("curry");
        assert!(found(&db, bots[0], &unrelated).await.is_empty());

        // Being near in meaning opens nothing that is closed.
        let all: Vec<i64> = sqlx::query_scalar("SELECT id FROM croffle.documents ORDER BY id")
            .fetch_all(&db.pool)
            .await
            .expect("all documents");
        let texts = vec![String::new(); all.len()];
        query.near = (all, texts);
        let mut titles = found(&db, bots[0], &query).await;
        titles.sort_unstable();
        assert_eq!(titles, ["MEMORY", "Other", "Plan"]);

        let mut tx = db.pool.begin().await.expect("begin");
        sqlx::query("UPDATE croffle.documents SET status = 'archived', version = 2 WHERE id = $1")
            .bind(plan)
            .execute(&mut *tx)
            .await
            .expect("archive the document");
        assert!(
            !query
                .documents(&mut tx, bots[0])
                .await
                .expect("find")
                .iter()
                .any(|document| document.id == plan)
        );
        drop(tx);
        db.drop().await;
    }
}
