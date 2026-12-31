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
/// of items now pinned, archived or hidden: none changes their placement.
const PARENTS: &str = concat!(
    "WITH hidden AS (SELECT id FROM croffle.archived_chat_folders) \
     SELECT 0 AS kind, s.id, s.folder_id FROM croffle.sessions s \
     WHERE NOT s.channel_only AND ($1 OR (NOT s.archived AND NOT s.hidden AND NOT s.pinned \
         AND NOT EXISTS (SELECT 1 FROM hidden WHERE id = s.folder_id) \
         AND (NOT s.is_primary OR s.folder_id IS NOT NULL OR s.title <> 'General' OR ",
    tree::activity!(),
    " > 0))) \
     UNION ALL \
     SELECT 1, f.id, f.parent_id FROM croffle.chat_folders f \
     WHERE $1 OR NOT EXISTS (SELECT 1 FROM hidden WHERE id = f.id) \
     UNION ALL \
     SELECT 2, r.roster_id, r.folder_id FROM croffle.roster_rooms r \
     WHERE $1 OR NOT EXISTS (SELECT 1 FROM hidden WHERE id = r.folder_id)",
);

/// Chats, folders and rooms can all share an ID.
type Parents = HashMap<Entry, Option<i64>>;

async fn parents(tx: &mut Transaction<'_, Postgres>, undo: bool) -> Result<Parents, Fault> {
    let mut rows = sqlx::query_as::<_, (Item, i64, Option<i64>)>(PARENTS)
        .bind(undo)
        .fetch(&mut **tx);
    let mut parents = HashMap::new();
    while let Some((kind, id, parent)) = rows.try_next().await? {
        parents.insert(Entry { kind, id }, parent);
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
    if !visible.keys().any(|entry| entry.kind == Item::Folder) {
        return Ok(Vec::new());
    }
    let mut order = tree::entries(tx, false).await?;
    let watched = filed
        .iter()
        .map(|&id| Entry {
            kind: Item::Chat,
            id,
        })
        .chain(made.iter().map(|&id| Entry {
            kind: Item::Folder,
            id,
        }))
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

/// Fill only each parent's own slots, folders first. Chats and shared
/// rooms stay interleaved in their original relative order.
fn plan(order: &[Entry], visible: &Parents, watched: &HashSet<Entry>) -> Vec<Placement> {
    let mut siblings: HashMap<Option<i64>, Vec<usize>> = HashMap::new();
    for (slot, entry) in order.iter().enumerate() {
        if let Some(&parent) = visible.get(entry) {
            siblings.entry(parent).or_default().push(slot);
        }
    }
    let mut placements = Vec::new();
    for (parent, slots) in siblings {
        let folders = slots.iter().filter(|&&i| order[i].kind == Item::Folder);
        let chats = slots.iter().filter(|&&i| order[i].kind != Item::Folder);
        for (&from, &to) in folders.chain(chats).zip(&slots) {
            let entry = order[from];
            if from != to || watched.contains(&entry) {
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
    let mut order = tree::entries(tx, false).await?;
    let current = parents(tx, true).await?;
    let len = order.len();
    for p in placements {
        if p.after >= len
            || order[len - 1 - p.after] != p.entry()
            || current.get(&p.entry()) != Some(&p.parent)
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
