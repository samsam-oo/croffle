//! Existing destinations for Organize and for new chats. Only paths and prompt-local numbers
//! leave the engine. Keep the original IDs and titles to check under lock.

use crate::db::PgPool;
use serde::Serialize;
use sqlx::{Postgres, Transaction};

use super::{CATCH_ALLS, MIN_FILED, PLACEHOLDERS, json, one_line, topics};
use crate::Fault;
use crate::chat::tree::{self, MAX_TITLE_CHARS};

/// Descend only through visible folders. Rank each by activity in its own
/// chats, then newest first. Sample the `$2` most recent eligible saved
/// titles (no `$1` placeholders and never a displayed first message).
const FOLDERS: &str = concat!(
    "WITH RECURSIVE visible(id, ids, titles) AS ( \
         SELECT id, ARRAY[id], ARRAY[title] FROM croffle.chat_folders \
         WHERE parent_id IS NULL AND NOT archived \
         UNION ALL \
         SELECT f.id, v.ids || f.id, v.titles || f.title FROM croffle.chat_folders f \
         JOIN visible v ON f.parent_id = v.id WHERE NOT f.archived AND cardinality(v.ids) < 8 \
     ), members AS MATERIALIZED ( \
         SELECT s.id, s.folder_id, s.title, \
             NOT s.archived AND NOT s.hidden AND NOT s.pinned AND NOT s.connected_app \
                 AND lower(s.title) <> ALL ($1) AS eligible, ",
    tree::activity!(),
    " AS activity FROM croffle.sessions s JOIN visible f ON f.id = s.folder_id \
         WHERE NOT s.channel_only \
     ) SELECT f.ids, f.titles, coalesce((array_agg(m.title ORDER BY m.activity DESC, m.id DESC) \
         FILTER (WHERE m.eligible))[1:$2], '{}') AS members \
     FROM visible f LEFT JOIN members m ON m.folder_id = f.id \
     GROUP BY f.id, f.ids, f.titles \
     ORDER BY coalesce(max(m.activity), 0) DESC, f.id DESC",
);

/// Every component must still have the same title and parent. At the root,
/// the preceding ID (array index zero) is NULL.
const UNCHANGED: &str = "\
    SELECT count(*) = cardinality($1::bigint[]) \
    FROM unnest($1::bigint[], $2::text[]) WITH ORDINALITY AS path(id, title, n) \
    JOIN croffle.chat_folders f ON f.id = path.id AND f.title = path.title AND NOT f.archived \
        AND f.parent_id IS NOT DISTINCT FROM ($1::bigint[])[path.n::int - 1]";

/// What of the existing folders the helper gets.
pub(super) struct Limits {
    pub(super) folders: usize,
    /// Of the paths and topics together.
    pub(super) bytes: usize,
    /// Saved titles per folder that supply its topics.
    pub(super) members: i32,
}

#[derive(sqlx::FromRow)]
pub(super) struct Row {
    ids: Vec<i64>,
    titles: Vec<String>,
    members: Vec<String>,
}

#[derive(Serialize)]
struct ShownPath {
    folder: usize,
    path: Vec<String>,
}

#[derive(Serialize)]
struct Hint<'a> {
    folder: usize,
    topics: &'a [String],
}

pub(super) struct Folder {
    ids: Vec<i64>,
    titles: Vec<String>,
    key: String,
    offered: bool,
}

impl Folder {
    /// Never substitute a same-named folder or create a copy on a stale path.
    pub(super) async fn unchanged(
        &self,
        tx: &mut Transaction<'_, Postgres>,
    ) -> Result<Option<i64>, Fault> {
        let unchanged: bool = sqlx::query_scalar(UNCHANGED)
            .bind(&self.ids)
            .bind(&self.titles)
            .fetch_one(&mut **tx)
            .await?;
        Ok(self.ids.last().copied().filter(|_| unchanged))
    }
}

pub(super) enum Destination<'a> {
    Existing(&'a Folder),
    New(String),
}

impl Destination<'_> {
    pub(super) fn minimum(&self) -> usize {
        match self {
            Self::Existing(_) => 1,
            Self::New(_) => MIN_FILED,
        }
    }

    #[cfg(test)]
    pub(super) fn title(&self) -> &str {
        match self {
            Self::Existing(folder) => &folder.titles[folder.titles.len() - 1],
            Self::New(title) => title,
        }
    }
}

pub(super) struct Folders {
    choices: Vec<Folder>,
    pub(super) offered: usize,
    pub(super) data: String,
    pub(super) hints: usize,
}

impl Folders {
    pub(super) async fn existing(pool: &PgPool, limits: &Limits) -> Result<Self, Fault> {
        let rows = sqlx::query_as(FOLDERS)
            .bind(PLACEHOLDERS)
            .bind(limits.members)
            .fetch_all(pool)
            .await?;
        Self::fitting(rows, limits)
    }

    /// Budget the actual escaped JSON, paths first. Keep the titles of
    /// unoffered folders too: no new folder may repeat one.
    pub(super) fn fitting(rows: Vec<Row>, limits: &Limits) -> Result<Self, Fault> {
        let mut choices = Vec::new();
        let mut data = String::from("[");
        let mut hints = Vec::new();
        let mut fits = true;
        for Row {
            ids,
            titles,
            members,
        } in rows
        {
            if titles.iter().any(|title| tree::checked(title).is_err()) {
                continue;
            }
            let (leaf, parents) = titles.split_last().expect("paths start at a root");
            let shown = one_line(leaf, MAX_TITLE_CHARS);
            let key = shown.to_lowercase();
            if CATCH_ALLS.contains(&key.as_str()) {
                continue;
            }
            if fits {
                let folder = choices.len() + 1;
                let path = parents
                    .iter()
                    .map(|t| one_line(t, MAX_TITLE_CHARS))
                    .chain([shown])
                    .collect();
                let encoded = json(&ShownPath { folder, path })?;
                // Reserve the closing bracket and any separating comma.
                fits = folder <= limits.folders
                    && data.len() + usize::from(folder > 1) + encoded.len() < limits.bytes;
                if fits {
                    if folder > 1 {
                        data.push(',');
                    }
                    data.push_str(&encoded);
                    if !members.is_empty() {
                        hints.push((folder, members));
                    }
                }
            }
            choices.push(Folder {
                ids,
                titles,
                key,
                offered: fits,
            });
        }
        data.push(']');
        let hints = append_hints(&mut data, hints, limits.bytes)?;
        Ok(Self {
            offered: choices.partition_point(|folder| folder.offered),
            choices,
            data,
            hints,
        })
    }

    pub(super) fn numbered(&self, number: usize) -> Option<&Folder> {
        number
            .checked_sub(1)
            .and_then(|index| self.choices.get(index))
            .filter(|folder| folder.offered)
    }

    /// The prompt-local number of an already-filed chat's current folder.
    pub(super) fn number(&self, id: i64) -> Option<usize> {
        self.choices
            .iter()
            .take(self.offered)
            .position(|folder| folder.ids.last() == Some(&id))
            .map(|at| at + 1)
    }

    /// A new root titled `title`. `None` for a title that only collects
    /// leftovers or that a visible folder already has: only its number
    /// chooses that one.
    pub(super) fn new_title(&self, title: &str) -> Result<Option<Destination<'_>>, Fault> {
        let title = tree::checked(title).map_err(|_| Fault::Unavailable)?;
        let key = one_line(title, MAX_TITLE_CHARS).to_lowercase();
        let taken = CATCH_ALLS.contains(&key.as_str())
            || self.choices.iter().any(|folder| folder.key == key);
        Ok((!taken).then(|| Destination::New(title.to_owned())))
    }
}

/// Charge the separator, heading and brackets to the same byte budget;
/// drop whole keywords, keeping the most recent folders' hints first.
fn append_hints(
    data: &mut String,
    hints: Vec<(usize, Vec<String>)>,
    bytes: usize,
) -> Result<usize, Fault> {
    let mut count = 0;
    for (folder, mut members) in hints {
        let separator = if count == 0 {
            "\nFolder topics: ["
        } else {
            ","
        };
        if data.len() + separator.len() + r#"{"folder":1,"topics":[""]}]"#.len() > bytes {
            break;
        }
        members.retain(|text| tree::checked(text).is_ok());
        let topics = topics::from_titles(&members);
        let mut hint = Hint {
            folder,
            topics: &topics,
        };
        while let Some((_, shorter)) = hint.topics.split_last() {
            let encoded = json(&hint)?;
            if data.len() + separator.len() + encoded.len() < bytes {
                data.push_str(separator);
                data.push_str(&encoded);
                count += 1;
                break;
            }
            hint.topics = shorter;
        }
    }
    if count > 0 {
        data.push(']');
    }
    Ok(count)
}

#[cfg(test)]
pub(super) fn sample(paths: &[&[&str]], members: &[&str]) -> Folders {
    let rows = paths
        .iter()
        .enumerate()
        .map(|(i, path)| Row {
            ids: (1..=path.len() as i64)
                .map(|id| 1000 + 10 * i as i64 + id)
                .collect(),
            titles: path.iter().map(|s| (*s).to_owned()).collect(),
            members: members.iter().map(|s| (*s).to_owned()).collect(),
        })
        .collect();
    Folders::fitting(rows, &super::LIMITS).expect("folders")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::MAX_FOLDER_BYTES;
    use super::*;

    #[test]
    fn the_last_path_can_fill_the_budget_exactly_but_not_cross_it() {
        let path = ["Work", "A"];
        let mut paths = vec![path.as_slice(); 300];
        let full = sample(&paths, &[]);
        let last = full.offered;
        assert!((1..paths.len()).contains(&last));
        let leaf = "A".repeat(1 + MAX_FOLDER_BYTES - full.data.len());
        let exact = ["Work", &leaf];
        paths.truncate(last - 1);
        paths.push(&exact);
        paths.push(&["Personal", "Travel"]);
        let packed = sample(&paths, &["Kyoto"]);
        assert_eq!(packed.offered, last);
        assert_eq!(packed.data.len(), MAX_FOLDER_BYTES);
        assert_eq!(packed.hints, 0);
        let shown: Vec<Value> = serde_json::from_str(&packed.data).expect("whole paths");
        assert_eq!(shown[last - 1], json!({"folder": last, "path": exact}));
        assert!(packed.numbered(last + 1).is_none());
        let longer = format!("{leaf}x");
        let over = ["Work", &longer];
        paths[last - 1] = &over;
        assert_eq!(sample(&paths, &[]).offered, last - 1);
    }

    #[test]
    fn at_most_so_many_folders_are_offered() {
        let rows = |count: i64| -> Vec<Row> {
            (1..=count)
                .map(|id| Row {
                    ids: vec![id],
                    titles: vec![format!("F{id}")],
                    members: Vec::new(),
                })
                .collect()
        };
        let limits = Limits {
            folders: 2,
            bytes: MAX_FOLDER_BYTES,
            members: 0,
        };
        let folders = Folders::fitting(rows(3), &limits).expect("folders");
        assert_eq!(
            folders.data,
            r#"[{"folder":1,"path":["F1"]},{"folder":2,"path":["F2"]}]"#
        );
        assert!(folders.numbered(2).is_some() && folders.numbered(3).is_none());
        assert_eq!(Folders::fitting(rows(0), &limits).expect("none").data, "[]");
    }

    #[test]
    fn folder_keywords_share_the_path_budget_and_never_replace_a_path() {
        let path = ["Work", "여행 \"계획\""];
        let paths = [path.as_slice(); 120];
        let candidates = sample(&paths, &["휴가 여권 오사카"]);
        assert!(candidates.data.len() <= MAX_FOLDER_BYTES);
        let (names, hints) = candidates
            .data
            .split_once("\nFolder topics: ")
            .expect("hints");
        assert_eq!(names, sample(&paths, &[]).data);
        let names: Vec<Value> = serde_json::from_str(names).expect("paths");
        assert_eq!(names.len(), paths.len());
        let hints: Vec<Value> = serde_json::from_str(hints).expect("hints");
        assert_eq!(candidates.hints, hints.len());
        assert!((1..names.len()).contains(&hints.len()));
        let expected = json!(["휴가", "여권", "오사카"]);
        for (i, hint) in hints.iter().enumerate() {
            assert_eq!(hint["folder"], names[i]["folder"]);
            let words = hint["topics"].as_array().expect("words");
            assert!(!words.is_empty());
            assert_eq!(words, &expected.as_array().expect("topics")[..words.len()]);
        }
    }
}
