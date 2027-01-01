//! Prior learned topics are context, not witnesses. Use the same local
//! embedding service and keyword fallback as `/doc`, outside the claim's
//! transaction. Looking up context here never counts as a recall.

use crate::db::PgPool;

use super::Sample;
use crate::documents::search;
use crate::{Fault, guard};

const TOPICS: i64 = 4;
// Nearest-neighbor search ranks even unrelated documents. Don't supply a
// weak semantic neighbor unless there is also a keyword match.
const MIN_SIMILARITY: f64 = 0.8;

pub(super) async fn context(
    pool: &PgPool,
    bot: i64,
    turns: &[Sample],
) -> Result<Vec<String>, Fault> {
    let q = query(turns);
    if q.is_empty() || guard::check(&q).is_err() {
        return Ok(Vec::new());
    }
    let words = search::words(&q);
    let topics = search::topics(pool, bot, &q, &words, TOPICS, search::Limits::PATIENT).await?;
    let mut excerpts = Vec::new();
    for topic in topics {
        if topic.hits == 0 && !topic.near(MIN_SIMILARITY) {
            continue;
        }
        if !topic.snippet.is_empty() {
            let excerpt = format!("{}: {}", topic.title, topic.snippet);
            if guard::check(&excerpt).is_ok() {
                excerpts.push(excerpt);
            }
        }
    }
    Ok(excerpts)
}

/// Take a word per fresh user message in turn so one long message can't
/// fill the query. No assistant, speaker labels or historical witnesses.
fn query(turns: &[Sample]) -> String {
    let mut messages: Vec<_> = turns
        .iter()
        .filter(|t| t.fresh)
        .map(|t| t.user.split_whitespace())
        .collect();
    let mut words = Vec::new();
    let mut room = search::MAX_QUERY + 1;
    loop {
        let before = words.len();
        for message in &mut messages {
            for token in message.by_ref() {
                let word = token.trim_matches(|c: char| !c.is_alphanumeric());
                let length = word.chars().count();
                if length < 2 || length >= room || words.contains(&word) {
                    continue;
                }
                words.push(word);
                room -= length + 1;
                if words.len() == search::MAX_WORDS || room < 3 {
                    return words.join(" ");
                }
                break;
            }
        }
        if words.len() == before {
            return words.join(" ");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(user: &str, fresh: bool) -> Sample {
        Sample {
            origin: crate::chat::provenance::Source::new(1, "작업 기록", None),
            session: 1,
            source: 2,
            episode: 3,
            fresh,
            speaker: Some("Discord user 567".into()),
            user: user.into(),
            assistant: "proposal".into(),
        }
    }

    #[test]
    fn query_keeps_other_fresh_users_and_omits_background() {
        let turns = [
            turn("old witness", false),
            turn("Release Harbor Harbor checklist", true),
            turn("회의를!", true),
        ];
        assert_eq!(query(&turns), "Release 회의를 Harbor checklist");
        assert!(query(&[turn("historical", false), turn("?..", true)]).is_empty());
        let long = "일".repeat(search::MAX_QUERY + 1);
        assert_eq!(query(&[turn(&long, true), turn("next", true)]), "next");
    }
}
