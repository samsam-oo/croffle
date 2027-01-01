//! The cursor covers a prefix of eligible new turns, not the most recent
//! reply used for authorization. Comparison turns never move the cursor.

use std::collections::{HashMap, HashSet};

use sqlx::{Postgres, Transaction};

use super::super::speaker;
use super::Sample;
use crate::Fault;

const EPISODES: usize = 20;
const TURNS: usize = 4;
const EPISODE_BYTES: usize = 4000;
const TOTAL_BYTES: usize = 40000;

pub(super) async fn samples(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    since: i64,
    cursor: i64,
    latest: i64,
    zone: &str,
) -> Result<(Vec<Sample>, i64), Fault> {
    // Keep the original week as a hard lower bound even after the first
    // success. A pass with no pair rolls back without fixing the window.
    if cursor == since {
        sqlx::query(
            "UPDATE croffle.dream_reviews SET window_start_ms = \
                 floor(extract(epoch FROM now() - interval '168 hours') * 1000)::bigint \
             WHERE bot_id = $1 AND window_start_ms IS NULL",
        )
        .bind(bot)
        .execute(&mut **tx)
        .await?;
    }

    // Segment before sampling: a clipped-out turn, or the cursor itself,
    // must not manufacture a quiet gap. The first reply identifies each
    // episode. Discord IDs are never empty; '' groups the app user's chats.
    // Rank only metadata, then fetch text for a bounded set of candidates.
    type Row = (i64, i64, i64, Option<String>, String, String);
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "WITH eligible AS (\
             SELECT w.source, w.session, w.sender, coalesce(w.sender, '') AS person, \
                    w.created_at_ms, w.requested_at_ms, \
                    (to_timestamp(w.requested_at_ms / 1000.0) AT TIME ZONE $5)::date AS day, \
                    left(w.request, 1500) AS request, left(w.reply, 500) AS reply \
             FROM ",
        turns!("$1", "$2", "$2", "$4", ""),
        " w JOIN croffle.dream_reviews d ON d.bot_id = $1 \
             WHERE w.created_at_ms >= d.window_start_ms AND w.requested_at_ms >= d.window_start_ms \
               AND (w.source > $3 OR least(w.created_at_ms, w.requested_at_ms) >= \
                    floor(extract(epoch FROM now() - interval '720 hours') * 1000)::bigint) \
               AND w.request ~ '\\S' AND w.reply ~ '\\S'), \
         starts AS (\
             SELECT source, session, person, \
                    CASE WHEN day IS DISTINCT FROM lag(day) OVER chat \
                              OR requested_at_ms - lag(created_at_ms) OVER chat >= 21600000 \
                         THEN source END AS start \
             FROM eligible WINDOW chat AS (PARTITION BY session, person ORDER BY source)), \
         episodes AS (\
             SELECT source, person, max(start) OVER (PARTITION BY session, person ORDER BY source) AS episode \
             FROM starts), \
         paired AS (\
             SELECT person FROM episodes GROUP BY person HAVING min(episode) <> max(episode)), \
         fresh AS (\
             SELECT e.* FROM episodes e JOIN paired USING (person) \
             WHERE source > $3 ORDER BY source LIMIT $6), \
         heads AS (\
             SELECT * FROM (SELECT DISTINCT ON (person) * FROM fresh ORDER BY person, source) h \
             ORDER BY source LIMIT $7), \
         comparisons AS (\
             SELECT e.*, row_number() OVER (PARTITION BY e.episode ORDER BY e.source DESC) AS pos \
             FROM episodes e JOIN heads h USING (person) WHERE e.episode <> h.episode), \
         ranked AS (\
             SELECT source, episode, row_number() OVER (PARTITION BY person, source > $3 \
                 ORDER BY CASE WHEN source <= $3 THEN pos END, \
                          CASE WHEN source > $3 THEN source ELSE -source END) AS rank \
             FROM comparisons), \
         candidates AS (\
             SELECT source, episode FROM fresh UNION ALL \
             SELECT source, episode FROM ranked WHERE (source <= $3 AND rank <= 32) \
                OR (rank = 1 AND source > (SELECT max(source) FROM fresh))) \
         SELECT c.source, c.episode, e.session, e.sender, e.request, e.reply \
         FROM candidates c JOIN eligible e USING (source) ORDER BY c.source",
    ))
    .bind(bot)
    .bind(since)
    .bind(cursor)
    .bind(latest)
    .bind(zone)
    // One extra row signals overflow even if every episode fits exactly.
    .bind((EPISODES * TURNS + 1) as i64)
    .bind(EPISODES as i64)
    .fetch_all(&mut **tx)
    .await?;
    let cursors: Vec<i64> = rows.iter().map(|row| row.0).collect();
    let mut origins = crate::chat::provenance::sources(&mut **tx, &cursors).await?;
    let turns = rows
        .into_iter()
        .map(|(source, episode, session, sender, user, assistant)| {
            Ok(Sample {
                origin: origins.remove(&source).ok_or(Fault::Conflict)?,
                source,
                episode,
                session,
                speaker: sender.map(|id| speaker(&id)),
                user,
                assistant,
                fresh: false,
            })
        })
        .collect::<Result<_, Fault>>()?;
    Ok(select(turns, cursor, latest))
}

/// Reserve a second episode for each new speaker. An unpaired speaker is
/// absent from the prefix query, but remains eligible for later comparisons.
fn select(mut turns: Vec<Sample>, cursor: i64, latest: i64) -> (Vec<Sample>, i64) {
    let first = turns.partition_point(|turn| turn.source <= cursor);
    let mut end = first;
    let mut episodes = HashMap::new();
    let mut speakers = HashMap::new();
    let mut slots = EPISODES;
    for turn in &turns[first..] {
        if let Some(count) = episodes.get_mut(&turn.episode) {
            if *count == TURNS {
                break;
            }
            *count += 1;
        } else {
            let person = turn.speaker.as_deref();
            let seen = speakers.get(&person).copied().unwrap_or(0);
            let cost = match seen {
                0 => 2, // reserve a witness
                1 => 0, // take the reserved slot
                _ => 1,
            };
            if cost > slots {
                break;
            }
            slots -= cost;
            speakers.insert(person, seen + 1);
            episodes.insert(turn.episode, 1);
        }
        end += 1;
    }
    if end == first {
        return (Vec::new(), cursor);
    }
    let covered = if end == turns.len() {
        latest
    } else {
        turns[end - 1].source
    };

    let mut witnesses = Vec::new();
    for (person, count) in speakers {
        if count > 1 && slots == 0 {
            continue;
        }
        let same = |turn: &&Sample| turn.speaker.as_deref() == person;
        let fresh = &turns[first..end];
        let mut history = turns[..first]
            .iter()
            .filter(same)
            .filter(|t| !episodes.contains_key(&t.episode))
            .peekable();
        if history.peek().is_some() {
            let words: HashSet<_> = fresh.iter().filter(same).flat_map(keywords).collect();
            let (score, source, episode) = history
                .map(|turn| {
                    let prior: HashSet<_> = keywords(turn).collect();
                    (
                        words.intersection(&prior).count(),
                        turn.source,
                        turn.episode,
                    )
                })
                .max()
                .expect("nonempty history");
            if count == 1 || score > 0 {
                witnesses.push((count == 1, score, source, episode));
            }
        } else if count == 1 {
            // A busy first episode may fill its allowance before the next
            // one starts. Borrow a comparison only; it will be fresh when
            // its own position is reached, not skipped over on success.
            if let Some(turn) = turns[end..]
                .iter()
                .filter(same)
                .find(|turn| !episodes.contains_key(&turn.episode))
            {
                witnesses.push((true, 0, turn.source, turn.episode));
            }
        }
    }
    // Required pairs first, then relevant history in otherwise unused slots.
    witnesses.sort_unstable();
    let mut sources = HashSet::new();
    for (_, _, source, episode) in witnesses.into_iter().rev().take(EPISODES - episodes.len()) {
        sources.insert(source);
        episodes.insert(episode, 1);
    }
    for turn in &mut turns[first..end] {
        turn.fresh = true;
    }
    turns.retain(|turn| turn.fresh || sources.contains(&turn.source));

    // Share bytes, not turn slots: large messages cannot cost a different
    // episode its place or cause the cursor to advance past omitted turns.
    let per_episode = EPISODE_BYTES.min(TOTAL_BYTES / episodes.len());
    for turn in &mut turns {
        let bytes = per_episode / episodes[&turn.episode];
        let user = 1500.min(bytes - turn.assistant.len().min(bytes / 4));
        turn.user.truncate(turn.user.floor_char_boundary(user));
        let reply = 500.min(bytes - turn.user.len());
        turn.assistant
            .truncate(turn.assistant.floor_char_boundary(reply));
    }
    (turns, covered)
}

fn keywords(turn: &Sample) -> impl Iterator<Item = String> + '_ {
    turn.user
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| s.len() >= 4)
        .take(64)
        .map(str::to_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(source: i64, episode: i64, user: &str) -> Sample {
        Sample {
            origin: crate::chat::provenance::Source::new(1, "작업 기록", None),
            session: 1,
            episode,
            source,
            speaker: None,
            user: user.to_owned(),
            assistant: "Noted.".to_owned(),
            fresh: false,
        }
    }

    #[test]
    fn a_busy_episode_borrows_a_witness_without_skipping_the_backlog() {
        let mut rows: Vec<_> = (1..=5).map(|id| turn(id, 1, "Harbor release")).collect();
        rows.push(turn(6, 6, "Lighthouse release"));
        let (batch, covered) = select(rows, 0, 6);
        assert_eq!(covered, 4);
        assert_eq!(
            batch
                .iter()
                .map(|t| (t.source, t.fresh))
                .collect::<Vec<_>>(),
            [(1, true), (2, true), (3, true), (4, true), (6, false)]
        );
    }

    #[test]
    fn history_prefers_the_same_speakers_matching_words_over_recency() {
        let mut other = turn(3, 3, "Harbor releases use checklists");
        other.speaker = Some(speaker("7"));
        let rows = vec![
            turn(1, 1, "Use checklists for Harbor releases"),
            turn(2, 2, "Send the invoice"),
            other,
            turn(4, 4, "CHECKLISTS for Lighthouse releases"),
        ];
        let (batch, covered) = select(rows, 3, 4);
        assert_eq!(covered, 4);
        assert_eq!(
            batch
                .iter()
                .map(|t| (t.source, t.fresh))
                .collect::<Vec<_>>(),
            [(1, false), (4, true)]
        );
    }

    #[test]
    fn a_speakers_only_witness_comes_before_optional_history_for_another() {
        let mut rows: Vec<_> = (1..=22).map(|id| turn(id, id, "Harbor release")).collect();
        for index in [1, 20] {
            rows[index].speaker = Some(speaker("7"));
        }
        let (batch, covered) = select(rows, 2, 22);
        assert_eq!(covered, 21);
        assert!(batch.iter().map(|t| t.source).eq(2..=21));
        assert!(!batch[0].fresh && batch[19].fresh);
    }

    #[test]
    fn large_messages_and_matching_history_never_displace_fresh_episodes() {
        let text = "배포 체크리스트 ".repeat(300);
        let rows = (1..=22).map(|id| turn(id, id, &text)).collect();
        let (batch, covered) = select(rows, 1, 22);
        assert_eq!(covered, 21);
        assert!(
            batch
                .iter()
                .all(|turn| turn.fresh && text.starts_with(&turn.user))
        );
        assert!(batch.iter().map(|t| t.source).eq(2..=21));
        assert!(
            batch
                .iter()
                .map(|t| t.user.len() + t.assistant.len())
                .sum::<usize>()
                <= TOTAL_BYTES
        );
    }
}
