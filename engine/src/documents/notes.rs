//! Excerpts of learned topics for a user's message in a private chat, found
//! without the agent asking. The search is Dream's ([`search::topics`]), but
//! nobody reviews what it finds before the model reads it, so a note needs
//! more in common with the message here, and the lines that match are quoted
//! instead of the start of the document. Never counts as a recall.

use std::time::Duration;

use crate::db::PgPool;
use serde::Serialize;

use super::search::{self, Limits, Topic, says};
use crate::{Fault, db, guard};

/// Most notes for one message, and characters of each.
const NOTES: usize = 4;
const CHARS: usize = 600;
/// Topics considered before weak matches are left out.
const CANDIDATES: i64 = 12;
/// Cosine similarity from which on a topic counts by its meaning alone.
/// Stricter than Dream's, whose finds a review still judges. Measured with
/// the pinned model: 91 messages that need no note stay under 0.844.
const MIN_SIMILARITY: f64 = 0.85;
/// Content words from which on one common word is not enough.
const SEVERAL: usize = 3;

const STATEMENT: Duration = Duration::from_millis(500);
/// A reply waits for this.
const LIMITS: Limits = Limits {
    embedding: Duration::from_secs(1),
    statement: Some(STATEMENT),
};

#[derive(Serialize)]
pub(crate) struct Note {
    /// Title of the topic.
    note: String,
    text: String,
}

/// The notes of `bot` that have to do with `message`, best first. `terms`
/// are its content words ([`crate::keywords::terms`]); a message without
/// any is about nothing a note could answer.
pub(crate) async fn recall(
    pool: &PgPool,
    bot: i64,
    message: &str,
    terms: &[String],
) -> Result<Vec<Note>, Fault> {
    if terms.is_empty() || guard::check(message).is_err() {
        return Ok(Vec::new());
    }
    let end = message
        .char_indices()
        .nth(search::MAX_QUERY)
        .map_or(message.len(), |(at, _)| at);
    let mut topics =
        search::topics(pool, bot, message[..end].trim(), terms, CANDIDATES, LIMITS).await?;
    topics.retain(|topic| worded(topic, terms.len()) || topic.near(MIN_SIMILARITY));
    if topics.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<i64> = topics.iter().map(|topic| topic.id).collect();
    let lines = lines(pool, bot, &ids, terms).await?;
    Ok(topics
        .into_iter()
        .filter_map(|topic| {
            let own: Vec<&Line> = lines.iter().filter(|line| line.id == topic.id).collect();
            let text = excerpt(&topic, &own, terms)?;
            let note = Note {
                note: topic.title,
                text,
            };
            guard::check(&format!("{}: {}", note.note, note.text))
                .is_ok()
                .then_some(note)
        })
        .take(NOTES)
        .collect())
}

/// Whether the words alone connect the topic with a message of `terms`
/// content words. In a longer message a single common one says little,
/// unless it names the topic.
fn worded(topic: &Topic, terms: usize) -> bool {
    topic.named || topic.hits >= if terms >= SEVERAL { 2 } else { 1 }
}

#[derive(sqlx::FromRow)]
struct Line {
    id: i64,
    n: i64,
    line: String,
    hits: i64,
}

/// The lines of the documents with the most distinct terms, later ones
/// first among equals; also some without any, for a topic only its title
/// connects. Terms match as in the search, small typos included.
async fn lines(pool: &PgPool, bot: i64, ids: &[i64], terms: &[String]) -> Result<Vec<Line>, Fault> {
    let mut tx = db::bounded(pool, STATEMENT).await?;
    let lines = sqlx::query_as(concat!(
        r"SELECT d.id, l.n, l.line, l.hits
          FROM croffle.documents d
          CROSS JOIN LATERAL (
              SELECT s.n, s.line, (
                  SELECT count(*) FROM unnest($3::text[]) AS t (term)
                  WHERE ",
        says!("s.line", "t.term"),
        r" OR (char_length(t.term) >= 4 AND word_similarity(t.term, s.line) >= 0.5)
              ) AS hits
              FROM string_to_table(d.content, E'\n') WITH ORDINALITY AS s (line, n)
              WHERE s.line ~ '[^[:space:]]' AND s.line !~ '^#'
              ORDER BY hits DESC, s.n DESC LIMIT 16
          ) l
          WHERE d.bot_id = $1 AND d.id = ANY ($2)
          ORDER BY d.id, l.hits DESC, l.n DESC",
    ))
    .bind(bot)
    .bind(ids)
    .bind(terms)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(lines)
}

/// What to quote of `topic`, whose best `lines` come first: those with
/// words of the message, unless only its meaning is close, then the closest
/// passage. Failing both, the newest lines of a topic the message names.
fn excerpt(topic: &Topic, lines: &[&Line], terms: &[String]) -> Option<String> {
    if worded(topic, terms.len()) {
        let matching = lines.iter().filter(|line| line.hits > 0);
        let text = fit(matching.map(|line| (line.n, line.line.as_str())), terms);
        if text.is_some() {
            return text;
        }
    }
    if let Some(chunk) = &topic.chunk {
        return fit((0..).zip(chunk.lines()), terms);
    }
    if topic.named {
        return fit(lines.iter().map(|line| (line.n, line.line.as_str())), terms);
    }
    None
}

/// As many whole lines as fit, best first, in the order of the document. A
/// first line too long by itself is cut around the first term in it.
fn fit<'a>(lines: impl Iterator<Item = (i64, &'a str)>, terms: &[String]) -> Option<String> {
    let mut kept: Vec<(i64, &str)> = Vec::new();
    let mut room = CHARS;
    for (n, line) in lines {
        let line = line.trim();
        let length = line.chars().count();
        if length == 0 {
            continue;
        }
        if length > CHARS && kept.is_empty() {
            let lower = line.to_lowercase();
            let at = terms.iter().filter_map(|term| lower.find(term)).min();
            let before = at.map_or(0, |at| lower[..at].chars().count());
            let start = before.saturating_sub(CHARS / 4).min(length - CHARS);
            return Some(line.chars().skip(start).take(CHARS).collect());
        }
        if length <= room {
            kept.push((n, line));
            // The line break before the next one.
            room = room.saturating_sub(length + 1);
        }
    }
    kept.sort_unstable_by_key(|(n, _)| *n);
    let kept: Vec<&str> = kept.into_iter().map(|(_, line)| line).collect();
    (!kept.is_empty()).then(|| kept.join("\n"))
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use tokio::net::TcpListener;

    use super::*;
    use crate::channels::testing::Database;
    use crate::documents::embeddings::TEST_SIDECAR;
    use crate::keywords;

    #[tokio::test]
    async fn a_silent_sidecar_leaves_keywords_and_a_credential_leaves_nothing() {
        let db = Database::create().await;
        let device = db.pair().await;
        let bot: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ('Bot', $1) RETURNING id",
        )
        .bind(device)
        .fetch_one(&db.pool)
        .await
        .expect("add a bot");
        sqlx::query(
            "INSERT INTO croffle.documents (bot_id, title, metadata, content) \
             VALUES ($1, 'Harbor', '{\"kind\":\"topic\",\"learned\":true}', \
                     E'- Ships on Thursday\\n- Mooring costs 40')",
        )
        .bind(bot)
        .execute(&db.pool)
        .await
        .expect("add a topic");
        let recalled = async |message: &str| {
            recall(&db.pool, bot, message, &keywords::terms(message))
                .await
                .expect("notes")
                .into_iter()
                .map(|note| (note.note, note.text))
                .collect::<Vec<_>>()
        };

        // It accepts connections and never answers.
        let silent = TcpListener::bind("127.0.0.1:0").await.expect("listen");
        let url = format!("http://{}", silent.local_addr().expect("address"));
        let started = Instant::now();
        let found = TEST_SIDECAR
            .scope(url, recalled("What does harbor mooring cost?"))
            .await;
        assert_eq!(
            found,
            [("Harbor".to_owned(), "- Mooring costs 40".to_owned())]
        );
        assert!(started.elapsed() < Duration::from_secs(5), "gave up late");

        // The server ends a statement at its limit, not only our waiting.
        let mut tx = db::bounded(&db.pool, Duration::from_millis(50))
            .await
            .expect("begin");
        let ended = sqlx::query("SELECT pg_sleep(20)")
            .execute(&mut *tx)
            .await
            .expect_err("a cancelled statement");
        assert_eq!(db::DbFailure::from_sqlx(&ended).sqlstate(), Some("57014"));
        drop(tx);

        let secret = format!("harbor mooring Bearer {}", "abcd1234".repeat(5));
        assert!(recalled(&secret).await.is_empty());
        db.drop().await;
    }

    fn terms(words: &[&str]) -> Vec<String> {
        words.iter().map(|&word| word.to_owned()).collect()
    }

    #[test]
    fn best_lines_fill_the_excerpt_in_document_order() {
        let long = "b".repeat(CHARS - 5);
        let lines = [
            (7, "- newest"),
            (9, long.as_str()),
            (2, " - older "),
            (8, ""),
        ];
        assert_eq!(
            fit(lines.into_iter(), &[]).as_deref(),
            Some("- older\n- newest")
        );
        assert_eq!(fit([(1, "  ")].into_iter(), &[]), None);
    }

    #[test]
    fn an_overlong_line_is_cut_around_its_match() {
        let line = format!("{}청록색{}", "가".repeat(2000), "나".repeat(100));
        let text = fit([(1, line.as_str())].into_iter(), &terms(&["청록색"])).expect("a cut line");
        assert_eq!(text.chars().count(), CHARS);
        assert!(text.contains("청록색"));
    }
}
