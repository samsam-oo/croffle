//! A one-time stable partition of each visible sibling list, in its own
//! slots of the shared order. A later drag is still free to mix the kinds.

use std::collections::{HashMap, HashSet};

use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};

use crate::Fault;
use crate::chat::tree::{self, Entry, Item};

/// For ordering, omit what the explorer hides (including untouched primary
/// chats) and the separate pinned list. For undo ($1), check parents even
/// of items now pinned or archived: neither changes their placement.
const PARENTS: &str = concat!(
    "WITH hidden AS (SELECT id FROM croffle.archived_chat_folders) \
     SELECT false, s.id, s.folder_id FROM croffle.sessions s \
     WHERE NOT s.channel_only AND ($1 OR (NOT s.archived AND NOT s.pinned \
         AND NOT EXISTS (SELECT 1 FROM hidden WHERE id = s.folder_id) \
         AND (NOT s.is_primary OR s.folder_id IS NOT NULL OR s.title <> 'General' OR ",
    tree::activity!(),
    " > 0))) \
     UNION ALL \
     SELECT true, f.id, f.parent_id FROM croffle.chat_folders f \
     WHERE $1 OR NOT EXISTS (SELECT 1 FROM hidden WHERE id = f.id)",
);

/// Folder flag and ID: a chat and a folder can share a number.
type Key = (bool, i64);
type Parents = HashMap<Key, Option<i64>>;

fn key(entry: Entry) -> Key {
    (entry.kind == Item::Folder, entry.id)
}

async fn parents(tx: &mut Transaction<'_, Postgres>, undo: bool) -> Result<Parents, Fault> {
    let mut rows = sqlx::query_as::<_, (bool, i64, Option<i64>)>(PARENTS)
        .bind(undo)
        .fetch(&mut **tx);
    let mut parents = HashMap::new();
    while let Some((folder, id, parent)) = rows.try_next().await? {
        parents.insert((folder, id), parent);
    }
    Ok(parents)
}

/// Positions count from the end: newly created items come first, so they
/// neither invalidate the undo nor lose their place when it is applied.
#[derive(Serialize, Deserialize)]
pub(super) struct Placement {
    kind: Item,
    id: i64,
    parent: Option<i64>,
    before: usize,
    after: usize,
}

impl Placement {
    fn entry(&self) -> Entry {
        Entry {
            kind: self.kind,
            id: self.id,
        }
    }
}

/// Work from the order *after* filing, when new folders and the parents of
/// the filed chats are known. Track the filed chats and new folders even if
/// already in place: a drag of one of them must also prevent its undo.
pub(super) async fn arrange(
    tx: &mut Transaction<'_, Postgres>,
    filed: &[i64],
    made: &[i64],
) -> Result<Vec<Placement>, Fault> {
    let visible = parents(tx, false).await?;
    if !visible.keys().any(|&(folder, _)| folder) {
        return Ok(Vec::new());
    }
    let mut order = tree::entries(tx).await?;
    let watched: HashSet<Key> = filed
        .iter()
        .map(|&id| (false, id))
        .chain(made.iter().map(|&id| (true, id)))
        .collect();
    let placements = plan(&order, &visible, &watched);
    if placements.iter().any(|p| p.before != p.after) {
        let len = order.len();
        for p in &placements {
            order[len - 1 - p.after] = p.entry();
        }
        tree::save_order(tx, &order).await?;
    }
    Ok(placements)
}

/// Read each parent's slots twice, folders then chats. Only slots of that
/// parent can be filled, and each kind keeps its original relative order.
fn plan(order: &[Entry], visible: &Parents, watched: &HashSet<Key>) -> Vec<Placement> {
    let mut siblings: HashMap<Option<i64>, Vec<usize>> = HashMap::new();
    for (slot, &entry) in order.iter().enumerate() {
        if let Some(&parent) = visible.get(&key(entry)) {
            siblings.entry(parent).or_default().push(slot);
        }
    }
    let mut placements = Vec::new();
    for (parent, slots) in siblings {
        let of_kind = |kind| {
            slots
                .iter()
                .copied()
                .filter(move |&i| order[i].kind == kind)
        };
        let sorted = of_kind(Item::Folder).chain(of_kind(Item::Chat));
        for (from, &to) in sorted.zip(&slots) {
            let entry = order[from];
            if from != to || watched.contains(&key(entry)) {
                placements.push(Placement {
                    kind: entry.kind,
                    id: entry.id,
                    parent,
                    before: order.len() - 1 - from,
                    after: order.len() - 1 - to,
                });
            }
        }
    }
    placements
}

/// Validate every affected slot and parent before overwriting any of them.
/// Leave unrelated rows in place. Older records only undo the filing.
pub(super) async fn restore(
    tx: &mut Transaction<'_, Postgres>,
    placements: &[Placement],
) -> Result<(), Fault> {
    if placements.is_empty() {
        return Ok(());
    }
    let mut order = tree::entries(tx).await?;
    let current = parents(tx, true).await?;
    let len = order.len();
    for p in placements {
        if p.after >= len
            || order[len - 1 - p.after] != p.entry()
            || current.get(&key(p.entry())) != Some(&p.parent)
        {
            return Err(Fault::Conflict);
        }
    }
    if placements.iter().any(|p| p.before != p.after) {
        for p in placements {
            order[len - 1 - p.before] = p.entry();
        }
        tree::save_order(tx, &order).await?;
    }
    Ok(())
}
