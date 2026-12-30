//! Local, extractive hints for Organize. The event log is append-only and
//! cursors commit in order, so the latest user cursor identifies all of a
//! chat's user messages. No transcript or model output goes in the cache.

use std::collections::HashMap;

use crate::db::PgPool;
use futures_util::TryStreamExt;
use serde::Serialize;
use sqlx::types::Json;

use super::{MAX_EXCERPT, Offered, eligible, related};
use crate::Fault;

/// Most user events sampled per chat, before discarding ineligible messages.
const SAMPLE: i64 = 64;
/// Most whole words sent for a chat or folder.
const KEYWORDS: usize = 6;

/// Read the cache and the sample in one snapshot. On a hit, COALESCE skips
/// the subquery entirely. On a miss, number only the user cursors, then read
/// the text of the selected ones. In a long chat, for each of $2 evenly
/// spaced points from 0 through span, keep the first position at or after
/// it: i * ($2 - 1) crosses a multiple of span at that position.
const SOURCES: &str = concat!(
    "SELECT s.id, s.bot_id, s.members, latest.cursor AS user_cursor, \
        c.session_id IS NOT NULL AS cached, coalesce(c.topics, ARRAY( \
            SELECT (SELECT e.text FROM croffle.events e WHERE e.cursor = numbered.cursor) \
            FROM ( \
                SELECT cursor, row_number() OVER (ORDER BY cursor) - 1 AS i, \
                    count(*) OVER () - 1 AS span \
                FROM croffle.events WHERE session_id = s.id AND kind = 'user' \
            ) numbered \
            WHERE span < $2 OR (i * ($2 - 1)) % nullif(span, 0) < $2 - 1 \
            ORDER BY numbered.cursor \
        )) AS inputs \
     FROM croffle.sessions s \
     CROSS JOIN LATERAL ( \
        SELECT cursor FROM croffle.events WHERE session_id = s.id AND kind = 'user' \
        ORDER BY cursor DESC LIMIT 1 \
     ) latest \
     LEFT JOIN croffle.organize_topics c ON c.session_id = s.id AND c.user_cursor = latest.cursor \
     WHERE s.id = ANY($1::bigint[]) AND NOT s.connected_app AND ",
    loose!(),
);

/// Write misses together, in a consistent lock order. A slower concurrent
/// Organize must not replace a newer summary with an older one.
const SAVE: &str = "\
    INSERT INTO croffle.organize_topics AS old (session_id, user_cursor, topics) \
    SELECT * FROM jsonb_to_recordset($1) AS fresh(session_id bigint, user_cursor bigint, topics text[]) \
    ORDER BY session_id \
    ON CONFLICT (workspace_id, session_id) DO UPDATE \
        SET user_cursor = excluded.user_cursor, topics = excluded.topics \
        WHERE old.user_cursor < excluded.user_cursor";

#[derive(sqlx::FromRow)]
struct Source {
    id: i64,
    bot_id: i64,
    members: Vec<i64>,
    user_cursor: i64,
    cached: bool,
    /// Keywords on a hit; otherwise at most `SAMPLE` full user messages.
    inputs: Vec<String>,
}

#[derive(Serialize)]
struct Summary {
    session_id: i64,
    user_cursor: i64,
    topics: Vec<String>,
}

/// Keywords by offered chat and the number of summaries reused, including
/// ones that found no telling words. Only one chat's sample is held at once.
pub(super) async fn load(
    pool: &PgPool,
    chats: &[Offered],
    names: &HashMap<i64, String>,
) -> Result<(HashMap<i64, Vec<String>>, usize), Fault> {
    let ids: Vec<_> = chats.iter().map(|chat| chat.chat.0).collect();
    let mut topics = HashMap::new();
    let mut fresh = Vec::new();
    let mut rows = sqlx::query_as::<_, Source>(SOURCES)
        .bind(ids)
        .bind(SAMPLE)
        .fetch(pool);
    while let Some(row) = rows.try_next().await? {
        if row.cached {
            topics.insert(row.id, row.inputs);
        } else {
            fresh.push(Summary {
                session_id: row.id,
                user_cursor: row.user_cursor,
                topics: from_messages(&row.inputs, row.bot_id, &row.members, names),
            });
        }
    }
    let hits = topics.len();
    if !fresh.is_empty() {
        sqlx::query(SAVE).bind(Json(&fresh)).execute(pool).await?;
        topics.extend(fresh.into_iter().map(|row| (row.session_id, row.topics)));
    }
    Ok((topics, hits))
}

/// As for the excerpts, decide eligibility on the full message. If the
/// excerpt boundary falls inside a word or address, omit that token whole.
fn from_messages(
    texts: &[String],
    lead: i64,
    members: &[i64],
    names: &HashMap<i64, String>,
) -> Vec<String> {
    let messages = texts.iter().filter_map(|text| {
        let said = eligible(text, lead, members, names)?;
        let Some((end, next)) = said.char_indices().nth(MAX_EXCERPT) else {
            return Some(said);
        };
        let start = &said[..end];
        if next.is_whitespace() {
            Some(start)
        } else {
            start.rsplit_once(char::is_whitespace).map(|(head, _)| head)
        }
    });
    keywords(messages)
}

/// A folder's hints come only from the checked, saved titles of its chats.
pub(super) fn from_titles(titles: &[String]) -> Vec<String> {
    keywords(titles.iter().map(String::as_str))
}

fn keywords<'a>(texts: impl Iterator<Item = &'a str>) -> Vec<String> {
    related::keywords(
        texts.filter(|text| !text.trim_start().starts_with(['/', '@'])),
        KEYWORDS,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_distinct_messages_not_repetitions_and_keeps_names() {
        let titles = [
            "garden garden garden croffle invoices".to_owned(),
            "Invoice for Croffle".to_owned(),
            "Croffle logo".to_owned(),
        ];
        assert_eq!(
            from_titles(&titles),
            ["Croffle", "Invoice", "garden", "logo"]
        );
    }

    #[test]
    fn recognizes_korean_nouns_across_messages_and_skips_addresses() {
        let messages = [
            "냉장고에서 소음 확인해줘 https://example.com/private".to_owned(),
            "please help 냉장고를 추천해줘 @someone name@example.com".to_owned(),
            "그냥 냉장고 www.example.com /home/private".to_owned(),
        ];
        assert_eq!(
            from_messages(&messages, 1, &[], &HashMap::new()),
            ["냉장고", "소음"]
        );
    }

    #[test]
    fn guards_whole_messages_and_omits_commands_after_group_mentions() {
        let names = HashMap::from([(1, "Lead".to_owned()), (2, "Design Bot".to_owned())]);
        let messages = [
            "@Design Bot @Lead /run confidential".to_owned(),
            "/read private".to_owned(),
            format!(
                "withheld {}Bearer {}",
                " ".repeat(MAX_EXCERPT),
                "x9Ab".repeat(8)
            ),
            "@Design Bot Atlas".to_owned(),
        ];
        assert_eq!(from_messages(&messages, 1, &[1, 2], &names), ["Atlas"]);
    }

    #[test]
    fn keeps_only_complete_keywords_and_prefers_a_project_to_one_off_words() {
        let messages = [
            format!("{}interrupted", "the ".repeat(MAX_EXCERPT / 4 - 1)),
            "garden orchard dinner plants guitar piano gym Project Aurora".to_owned(),
        ];
        assert_eq!(
            from_messages(&messages, 1, &[], &HashMap::new()),
            ["Aurora", "garden", "orchard", "dinner", "plants", "guitar"]
        );
    }
}
