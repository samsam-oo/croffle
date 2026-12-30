//! Only exact lines written by automatic learning have fingerprints. A
//! fingerprint follows a move, but not an edit by a person or an agent.
//! The citations in the document itself are the set of evidence already
//! seen; there is no second store of notes or quotations.

use sha2::{Digest, Sha256};

use super::*;

#[derive(Clone, Copy, Default)]
pub(super) struct Experience {
    scores: Option<(f64, f64)>,
    reinforcements: i32,
    /// None means first written or newly confirmed in this very review.
    confirmed: Option<f64>,
    recalled: Option<f64>,
    faded: bool,
    dirty: bool,
}

impl Experience {
    fn score(&mut self, (confidence, importance): (f64, f64)) {
        let (old, weight) = self.scores.unwrap_or_default();
        self.scores = Some((confidence.max(old), importance.max(weight)));
    }

    fn combine(&mut self, other: Self) {
        if let Some(scores) = other.scores {
            self.score(scores);
        }
        self.reinforcements = self.reinforcements.max(other.reinforcements);
        self.confirmed = self.confirmed.zip(other.confirmed).map(|(a, b)| a.max(b));
        if other.recalled > self.recalled {
            self.recalled = other.recalled;
        }
    }
}

fn fingerprint(line: &str) -> [u8; 32] {
    Sha256::digest(line.trim_end_matches('\r').as_bytes()).into()
}

impl Page {
    pub(super) fn experience(&self, line: &str) -> Option<Experience> {
        if self.history.is_empty() {
            return None;
        }
        self.history.get(fingerprint(line).as_slice()).copied()
    }

    pub(super) fn forget(&mut self, line: &str) {
        if !self.history.is_empty() {
            self.history.remove(fingerprint(line).as_slice());
        }
    }

    pub(super) fn insert_moved(&mut self, line: String, history: Option<Experience>) {
        match history {
            Some(history) => self.insert_auto(line, history),
            None => self.insert(line),
        }
    }

    pub(super) fn insert_auto(&mut self, line: String, mut history: Experience) {
        // Never adopt an identical line already present in the document.
        if self
            .lines
            .iter()
            .any(|old| old.trim_end_matches('\r') == line)
        {
            return;
        }
        history.dirty = true;
        self.history.insert(fingerprint(&line).to_vec(), history);
        self.insert(line);
    }

    pub(super) fn replace_auto(&mut self, at: usize, line: String) {
        let old = std::mem::replace(&mut self.lines[at], line);
        self.forget(&old);
        let new = &self.lines[at];
        if !self
            .lines
            .iter()
            .enumerate()
            .any(|(i, line)| i != at && line.trim_end_matches('\r') == new)
        {
            self.history.insert(
                fingerprint(new).to_vec(),
                Experience {
                    dirty: true,
                    ..Experience::default()
                },
            );
        }
    }

    /// Remove from the bottom up. Archive the stored originals, never an
    /// intermediate line produced by another item of the same reply.
    fn absorb(&mut self, indices: Vec<usize>, by: &[i64]) -> Vec<Retired> {
        let mut gone = Vec::new();
        for at in indices.into_iter().rev() {
            if self
                .experience(&self.lines[at])
                .is_some_and(|old| old.confirmed.is_some())
            {
                gone.push(self.retire(at, Why::Replaced(by.to_vec())));
            } else {
                self.remove(at);
            }
        }
        gone
    }
}

#[derive(Default)]
struct Matches {
    previous: Option<Experience>,
    sources: BTreeSet<i64>,
}

impl Matches {
    /// Wording changes require an exact model-named MEMORY line. Equal
    /// wording matches only in the destination. If a manual or legacy note
    /// already says it there, do not duplicate, adopt or replace it.
    fn collect(
        &mut self,
        shelf: &Shelf,
        page: &Page,
        fact: &Fact,
        destination: bool,
    ) -> Option<Vec<usize>> {
        let mut indices = Vec::new();
        let key = folded(&fact.text);
        let speaker = shelf.discord.get(&fact.sources[0]);
        for (at, (line, shape)) in page.lines.iter().zip(shapes(&page.lines)).enumerate() {
            if !shape.item || shape.section.is_some() || indented(line) {
                continue;
            }
            let Some(said) = note(line) else { continue };
            let same = destination && folded(said.text) == key;
            if !(same || (page.kind == Kind::Memory && fact.merge.contains(line))) {
                continue;
            }
            let tracked = page.experience(line).filter(|_| {
                shape.alone
                    && dream_target(line, true).is_some()
                    && said.cited.iter().all(|id| {
                        shelf.known.get(id) == Some(&true) && shelf.discord.get(id) == speaker
                    })
            });
            let Some(old) = tracked else {
                if same {
                    return None;
                }
                continue;
            };
            match &mut self.previous {
                Some(previous) => previous.combine(old),
                None => self.previous = Some(old),
            }
            self.sources.extend(said.cited);
            indices.push(at);
        }
        Some(indices)
    }
}

impl Shelf {
    /// A Capture fact is confirmation only when it restates an existing
    /// Dream pattern. Otherwise let ordinary Capture filing handle it.
    pub(super) fn pattern(&mut self, fact: &Fact) -> bool {
        if fact.strength.is_none() {
            let scored = |page: &Page| page.history.values().any(|entry| entry.scores.is_some());
            if !match fact.topic {
                Some(_) => self.pages.iter().any(scored),
                None => scored(&self.memory),
            } {
                return false;
            }
        }
        let target = fact.topic.as_deref().map(|title| self.topic(title));
        let mut found = Matches::default();
        let mut memory = Vec::new();
        let mut topic = Vec::new();
        if target.is_none() || !fact.merge.is_empty() {
            let Some(indices) = found.collect(self, &self.memory, fact, target.is_none()) else {
                return true;
            };
            memory = indices;
        }
        if let Some(index) = target {
            let Some(indices) = found.collect(self, &self.pages[index], fact, true) else {
                return true;
            };
            topic = indices;
        }
        let mut history = found.previous.unwrap_or_default();
        if let Some(scores) = fact.strength {
            history.score(scores);
        } else if history.scores.is_none() {
            return false;
        }
        if history.confirmed.is_some() {
            if fact.sources.iter().all(|id| found.sources.contains(id)) {
                return true;
            }
            history.reinforcements += 1;
        }
        history.confirmed = None;
        history.faded = false;
        found.sources.extend(&fact.sources);
        let sources: Vec<_> = found.sources.into_iter().collect();
        let line = format!("- {} {}", fact.text, Citations(&sources));
        // The same bytes inside a manual section or code block cannot own
        // this fingerprint too. Keep the originals in that case.
        let (destination, matched) = target.map_or((&self.memory, &memory), |index| {
            (&self.pages[index], &topic)
        });
        if destination
            .lines
            .iter()
            .enumerate()
            .any(|(at, old)| old.trim_end_matches('\r') == line && !matched.contains(&at))
        {
            return true;
        }
        let gone = self.memory.absorb(memory, &fact.sources);
        self.archive("MEMORY", gone);
        if let Some(index) = target {
            let page = &mut self.pages[index];
            let gone = page.absorb(topic, &fact.sources);
            page.sources.extend(sources);
            page.point = page.point.max(fact.sources.iter().copied().max());
            page.insert_auto(line, history);
            if let Some((id, _)) = page.stored {
                self.archive(&format!("(doc {id})"), gone);
            }
        } else {
            self.add_note(line, history, &sources);
        }
        true
    }

    /// Leave room for ordinary consolidation in the same archive part.
    /// Another sweep can take the next set of old lines.
    pub(super) fn fade(&mut self) {
        let mut room = 8 * 1024;
        let mut gone = Vec::new();
        for page in std::iter::once(&mut self.memory).chain(&mut self.pages) {
            if !page.history.values().any(|entry| entry.faded) {
                continue;
            }
            let mut retired = Vec::new();
            for (at, shape) in shapes(&page.lines).into_iter().enumerate().rev() {
                let line = &page.lines[at];
                if shape.item
                    && shape.alone
                    && shape.section.is_none()
                    && !indented(line)
                    && line.len() <= room
                    && page.experience(line).is_some_and(|entry| entry.faded)
                    && let Some(said) = note(line)
                    && !said.cited.is_empty()
                    && !said.points()
                    && said.cited.iter().all(|id| self.known.contains_key(id))
                {
                    room -= line.len();
                    retired.push(page.retire(at, Why::Faded));
                }
            }
            if !retired.is_empty() {
                let from = match (page.kind, page.stored) {
                    (Kind::Topic, Some((id, _))) => format!("(doc {id})"),
                    _ => "MEMORY".to_owned(),
                };
                gone.push((from, retired));
            }
        }
        for (from, retired) in gone {
            self.archive(&from, retired);
        }
    }

    /// Documents are already locked. Lock their metrics too so a concurrent
    /// recall cannot be lost when a line moves, merges or ages out.
    pub(super) async fn load_strength(
        &mut self,
        tx: &mut Transaction<'_, Postgres>,
        bot: i64,
        decay: bool,
    ) -> Result<(), Fault> {
        let mut pages: HashMap<_, _> = std::iter::once(&mut self.memory)
            .chain(&mut self.pages)
            .filter(|page| page.kind != Kind::Archive)
            .filter_map(|page| page.stored.map(|(id, _)| (id, page)))
            .collect();
        let ids: Vec<_> = pages.keys().copied().collect();
        type Row = (
            i64,
            Vec<u8>,
            Option<f64>,
            Option<f64>,
            i32,
            f64,
            Option<f64>,
            bool,
        );
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT document_id, note_hash, confidence, importance, reinforcements, \
                    extract(epoch FROM last_confirmed_at)::float8, \
                    extract(epoch FROM last_recalled_at)::float8, $3 AND croffle.dream_faded(s) \
             FROM croffle.dream_strength s WHERE bot_id = $1 AND document_id = ANY($2) \
             ORDER BY document_id, note_hash FOR UPDATE",
        )
        .bind(bot)
        .bind(&ids)
        .bind(decay)
        .fetch_all(&mut **tx)
        .await?;
        for (id, key, confidence, importance, reinforcements, confirmed, recalled, faded) in rows {
            let page = pages.get_mut(&id).ok_or(Fault::Unavailable)?;
            page.history.insert(
                key,
                Experience {
                    scores: confidence.zip(importance),
                    reinforcements,
                    confirmed: Some(confirmed),
                    recalled,
                    faded,
                    dirty: false,
                },
            );
        }
        Ok(())
    }

    /// Removed fingerprints went with the document edit. Batch the new and
    /// transferred ones only after new topics have their document IDs.
    pub(super) async fn save_strength(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        bot: i64,
    ) -> Result<(), Fault> {
        let mut ids = Vec::new();
        let mut keys = Vec::new();
        let mut confidence = Vec::new();
        let mut importance = Vec::new();
        let mut counts = Vec::new();
        let mut confirmed = Vec::new();
        let mut recalled = Vec::new();
        for page in std::iter::once(&self.memory).chain(&self.pages) {
            for (key, item) in &page.history {
                if !item.dirty {
                    continue;
                }
                ids.push(page.stored.ok_or(Fault::Unavailable)?.0);
                keys.push(key.as_slice());
                confidence.push(item.scores.map(|s| s.0));
                importance.push(item.scores.map(|s| s.1));
                counts.push(item.reinforcements);
                confirmed.push(item.confirmed);
                recalled.push(item.recalled);
            }
        }
        if ids.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO croffle.dream_strength (bot_id, document_id, note_hash, confidence, importance, \
                 reinforcements, last_confirmed_at, last_recalled_at) \
             SELECT $1, id, hash, confidence, importance, n, coalesce(to_timestamp(confirmed), now()), \
                    to_timestamp(recalled) \
             FROM unnest($2::bigint[], $3::bytea[], $4::float8[], $5::float8[], $6::integer[], \
                         $7::float8[], $8::float8[]) AS t(id, hash, confidence, importance, n, confirmed, recalled) \
             ON CONFLICT (workspace_id, bot_id, document_id, note_hash) DO UPDATE SET \
                 confidence = excluded.confidence, importance = excluded.importance, \
                 reinforcements = excluded.reinforcements, last_confirmed_at = excluded.last_confirmed_at, \
                 last_recalled_at = excluded.last_recalled_at",
        ).bind(bot).bind(ids).bind(keys).bind(confidence).bind(importance).bind(counts).bind(confirmed).bind(recalled)
            .execute(&mut **tx).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{fact, page, shelf};
    use super::*;

    fn pattern(text: &str, sources: &[i64]) -> Fact {
        Fact {
            sources: sources.to_vec(),
            strength: Some((0.75, 0.3)),
            ..fact(sources[0], text)
        }
    }

    fn persisted(shelf: &mut Shelf) {
        for entry in shelf.memory.history.values_mut() {
            entry.confirmed = Some(123.0);
            entry.dirty = false;
        }
    }

    #[test]
    fn repetition_within_one_answer_and_replaying_cursors_are_not_confirmations() {
        let mut shelf = shelf("");
        shelf.merge(
            &[pattern("Use Rust", &[1, 2]), pattern("USE  RUST.", &[2, 3])],
            &[],
        );
        let first = "- USE  RUST. (#1, #2, #3)";
        assert_eq!(shelf.memory.render(), first);
        assert_eq!(
            shelf
                .memory
                .experience(first)
                .expect("pattern")
                .reinforcements,
            0
        );
        persisted(&mut shelf);
        shelf.merge(&[pattern("Use Rust", &[3, 1])], &[]);
        assert_eq!(shelf.memory.render(), first);
        let old = shelf.memory.experience(first).expect("unchanged pattern");
        assert_eq!((old.reinforcements, old.confirmed), (0, Some(123.0)));
        assert!(page(&shelf, ARCHIVE).is_empty());

        shelf.merge(
            &[pattern("Use Rust", &[3, 4]), pattern("Use Rust", &[4, 5])],
            &[],
        );
        let combined = "- Use Rust (#1, #2, #3, #4, #5)";
        assert_eq!(shelf.memory.render(), combined);
        let current = shelf
            .memory
            .experience(combined)
            .expect("strengthened pattern");
        assert_eq!((current.reinforcements, current.confirmed), (1, None));
        assert!(page(&shelf, ARCHIVE).ends_with(first));

        persisted(&mut shelf);
        shelf.merge(&[fact(6, "Use Rust")], &[]);
        let line = "- Use Rust (#1, #2, #3, #4, #5, #6)";
        assert_eq!(shelf.memory.render(), line);
        assert_eq!(
            shelf
                .memory
                .experience(line)
                .expect("Capture confirmation")
                .reinforcements,
            2
        );
    }

    #[test]
    fn only_named_generated_lines_of_this_speaker_can_move_into_a_combined_topic() {
        let manual = "- Hand written (#1)";
        let mut shelf = shelf(manual);
        shelf.discord.insert(2, "other".to_owned());
        shelf.merge(
            &[
                fact(2, "Other speaker"),
                fact(3, "Brief answers"),
                pattern("Be concise", &[4, 5]),
            ],
            &[],
        );
        persisted(&mut shelf);
        let old = "- Be concise (#4, #5)";
        let previous = shelf
            .memory
            .history
            .get_mut(fingerprint(old).as_slice())
            .expect("stored note");
        previous.recalled = Some(100.0);
        previous.scores = Some((0.95, 0.2));
        let mut new = pattern("Keep it short", &[5, 6]);
        new.topic = Some("Replies".to_owned());
        new.merge = shelf.memory.lines.clone();
        shelf.merge(&[new], &[]);
        assert_eq!(
            shelf.memory.render(),
            format!("{manual}\n- Other speaker (#2)")
        );
        let topic = shelf
            .pages
            .iter()
            .find(|page| page.title == "Replies")
            .expect("topic");
        let line = "- Keep it short (#3, #4, #5, #6)";
        assert_eq!(topic.render(), line);
        assert_eq!(topic.sources, BTreeSet::from([3, 4, 5, 6]));
        let entry = topic.experience(line).expect("transferred metrics");
        assert_eq!(entry.scores, Some((0.95, 0.3)));
        assert_eq!((entry.reinforcements, entry.recalled), (1, Some(100.0)));
        let archived = page(&shelf, ARCHIVE);
        assert!(archived.contains(old) && archived.contains("- Brief answers (#3)"));
        assert!(!archived.contains(manual) && !archived.contains("Other speaker"));
    }

    #[test]
    fn a_manual_copy_of_real_citations_never_inherits_age() {
        let mut shelf = shelf("- Keep this (#1, #2)");
        shelf.merge(
            &[
                pattern("Keep this", &[3, 4]),
                pattern("Old pattern", &[5, 6]),
            ],
            &[],
        );
        assert_eq!(shelf.memory.history.len(), 1);
        for entry in shelf.memory.history.values_mut() {
            entry.faded = true;
        }
        shelf
            .memory
            .lines
            .push("- Changed manually (#5, #6)".to_owned());
        shelf.fade();
        assert_eq!(
            shelf.memory.render(),
            "- Keep this (#1, #2)\n- Changed manually (#5, #6)"
        );
        assert!(page(&shelf, ARCHIVE).ends_with("- Old pattern (#5, #6)"));
    }
}
