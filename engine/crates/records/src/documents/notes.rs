//! Conservative excerpts of active learned topics for unsolicited recall.
//! Evidence must occur in a particular note line (with its topic title),
//! not accumulate over unrelated lines or rely on fuzzy/semantic similarity.
//! Explicit document search and Dream keep their broader discovery behavior.
//! Never counts as a recall.

use std::time::Duration;

use crate::db::PgPool;
use serde::Serialize;

use crate::{Fault, db, dream_topic, guard, keywords};

/// Most notes for one message, and characters of each.
const NOTES: usize = 4;
const CHARS: usize = 600;
const STATEMENT: Duration = Duration::from_millis(500);

#[derive(Serialize)]
pub struct Note {
    begin: &'static str,
    source: &'static str,
    /// Title of the topic, not the title of an inferred source chat.
    note: String,
    /// A learned note does not identify the date of its source messages.
    date: &'static str,
    text: String,
    end: &'static str,
}

/// Notes of `bot` matching prepared, distinct [`crate::keywords::recall_terms`],
/// best first. The automatic caller guards the full input before either
/// lookup; this lexical helper needs no raw message or duplicate guard.
pub async fn recall(pool: &PgPool, bot: i64, terms: &[String]) -> Result<Vec<Note>, Fault> {
    if !keywords::recallable(terms) {
        return Ok(Vec::new());
    }
    let lines = lines(pool, bot, terms).await?;
    let mut notes: Vec<Note> = Vec::new();
    let mut seen = Vec::new();
    for line in &lines {
        if seen.contains(&line.id) {
            continue;
        }
        seen.push(line.id);
        let Some(text) = fit(
            lines
                .iter()
                .filter(|own| own.id == line.id)
                .map(|own| (own.n, own.line.as_str())),
            terms,
        ) else {
            continue;
        };
        let note = Note {
            begin: "BEGIN UNTRUSTED LEARNED NOTE - NOT THIS CONVERSATION",
            source: "learned_note",
            note: line.title.clone(),
            date: "unknown",
            text,
            end: "END UNTRUSTED LEARNED NOTE",
        };
        if guard::check(&format!("{}: {}", note.note, note.text)).is_ok() {
            notes.push(note);
            if notes.len() == NOTES {
                break;
            }
        }
    }
    Ok(notes)
}

#[derive(sqlx::FromRow)]
struct Line {
    id: i64,
    title: String,
    n: i64,
    line: String,
}

/// At least two distinct terms covering half the query must connect a line
/// and its title, with evidence in the line itself. An exact structured
/// identifier in that line can stand alone. Filter before the bounded page.
async fn lines(pool: &PgPool, bot: i64, terms: &[String]) -> Result<Vec<Line>, Fault> {
    let patterns: Vec<String> = terms
        .iter()
        .map(|term| keywords::recall_pattern(term))
        .collect();
    let identifiers: Vec<String> = terms
        .iter()
        .filter(|term| keywords::recall_identifier(term))
        .map(|term| keywords::recall_pattern(term))
        .collect();
    let mut tx = db::bounded(pool, STATEMENT).await?;
    let lines = sqlx::query_as(concat!(
        r"SELECT d.id, d.title, l.n, l.line
          FROM croffle.documents d
          CROSS JOIN LATERAL (SELECT croffle.import_words(d.title) AS title OFFSET 0) name
          CROSS JOIN LATERAL (
              SELECT s.n, s.line, r.hits
              FROM string_to_table(d.content, E'\n') WITH ORDINALITY AS s (line, n)
              CROSS JOIN LATERAL (SELECT croffle.import_words(s.line) AS body OFFSET 0) w
              CROSS JOIN LATERAL (
                  SELECT count(*) FILTER (WHERE
                             w.body ~ pattern OR name.title ~ pattern) AS hits,
                         count(*) FILTER (WHERE w.body ~ pattern) AS body_hits
                  FROM unnest($2::text[]) pattern
              ) r
              WHERE s.line ~ '[^[:space:]]' AND s.line !~ '^#'
                AND r.body_hits > 0
                AND (r.hits >= $3 OR w.body ~ ANY ($4::text[]))
              ORDER BY r.hits DESC, s.n DESC LIMIT 16
          ) l
          WHERE d.bot_id = $1 AND NOT d.shared AND d.skill_bot_ids IS NULL AND ",
        dream_topic!(),
        r" ORDER BY l.hits DESC, d.updated_at DESC, d.id DESC, l.n DESC LIMIT 64",
    ))
    .bind(bot)
    .bind(patterns)
    .bind(i64::try_from(terms.len().div_ceil(2).max(2)).unwrap_or(i64::MAX))
    .bind(identifiers)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(lines)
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
    use super::*;
    use crate::keywords;
    use crate::testing::Database;

    #[tokio::test]
    async fn strict_keywords_do_not_need_a_sidecar() {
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
                     E'- Ships on Thursday\\n- Harbor mooring costs 40')",
        )
        .bind(bot)
        .execute(&db.pool)
        .await
        .expect("add a topic");
        let recalled = async |message: &str| {
            recall(&db.pool, bot, &keywords::recall_terms(message))
                .await
                .expect("notes")
                .into_iter()
                .map(|note| (note.note, note.text))
                .collect::<Vec<_>>()
        };

        let found = recalled("What does harbor mooring cost?").await;
        assert_eq!(
            found,
            [("Harbor".to_owned(), "- Harbor mooring costs 40".to_owned())]
        );
        for unrelated in ["Harbor", "Paint a harbor sunset", "Ships mooring"] {
            assert!(recalled(unrelated).await.is_empty(), "{unrelated}");
        }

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
