//! The first-message helper can file the new chat with related saved titles.
//! No other-chat bodies, second helper, local matching or sorting. Every move
//! has an independent undo with its exact previous parent.

use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};

use super::folders::{Destination, Folders, Limits};
use super::{PLACEHOLDERS, record_automatic};
use crate::Fault;
use crate::chat::tree;
use crate::db::PgPool;

const LIMITS: Limits = Limits {
    folders: 100,
    bytes: 4 * 1024,
    members: 0,
};
const MAX_MATCHES: i64 = 64;
const MAX_MATCH_BYTES: usize = 8 * 1024;

/// Both source and destination ancestry matter: a chat in an archived branch
/// is not visible, even if the chat itself is not archived. These arrays also
/// capture a source's identity, title and parent for the locked recheck.
macro_rules! snapshot {
    () => {
        "WITH RECURSIVE visible(id, ids, titles) AS ( \
             SELECT id, ARRAY[id], ARRAY[title] FROM croffle.chat_folders \
             WHERE parent_id IS NULL AND NOT archived \
             UNION ALL \
             SELECT f.id, v.ids || f.id, v.titles || f.title FROM croffle.chat_folders f \
             JOIN visible v ON f.parent_id = v.id \
             WHERE NOT f.archived AND cardinality(v.ids) < 8 \
         ) SELECT s.id, s.title, s.folder_id, \
             coalesce(v.ids, '{}') AS parents, coalesce(v.titles, '{}') AS parent_titles \
         FROM croffle.sessions s LEFT JOIN visible v ON v.id = s.folder_id \
         WHERE (s.folder_id IS NULL OR v.id IS NOT NULL) \
             AND NOT s.is_primary AND NOT s.connected_app AND NOT s.placed_by_hand \
             AND NOT s.pinned AND NOT s.archived AND NOT s.hidden AND NOT s.channel_only "
    };
}

const WAITING: &str = concat!(snapshot!(), "AND s.id = $1 AND s.auto_title");
const RECHECK: &str = concat!(
    snapshot!(),
    "AND s.id = ANY ($1) AND s.auto_title = (s.id = $2) \
     ORDER BY s.id FOR NO KEY UPDATE OF s"
);
const MATCHES: &str = concat!(
    snapshot!(),
    "AND s.id <> $1 AND NOT s.auto_title AND lower(s.title) <> ALL ($2) \
     ORDER BY s.id DESC LIMIT $3"
);

#[derive(sqlx::FromRow, PartialEq)]
struct Snapshot {
    id: i64,
    title: String,
    folder_id: Option<i64>,
    parents: Vec<i64>,
    parent_titles: Vec<String>,
}

/// A bad filing answer never spoils a good title. Parse it independently,
/// without guessing destinations, accepting IDs, or salvaging partial JSON.
#[derive(Debug, PartialEq)]
pub(in crate::chat) struct Selection {
    folder: Option<usize>,
    new_folder: Option<String>,
    chats: Vec<usize>,
}

impl Selection {
    pub(in crate::chat) fn read(object: &Value) -> Option<Self> {
        let object = object.as_object()?;
        if object
            .keys()
            .any(|key| !matches!(key.as_str(), "title" | "folder" | "new_folder" | "chats"))
        {
            return None;
        }
        let folder = match object.get("folder") {
            None | Some(Value::Null) => None,
            Some(value) => Some(usize::try_from(value.as_u64()?).ok()?),
        };
        let new_folder = match object.get("new_folder") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_str()?.to_owned()),
        };
        if folder.is_some() == new_folder.is_some() || folder == Some(0) {
            return None;
        }
        let mut chats = Vec::new();
        if let Some(value) = object.get("chats") {
            for value in value.as_array()? {
                let chat = usize::try_from(value.as_u64()?).ok()?;
                if chat == 0 || chats.contains(&chat) {
                    return None;
                }
                chats.push(chat);
            }
        }
        Some(Self {
            folder,
            new_folder,
            chats,
        })
    }
}

pub(in crate::chat) struct Offer {
    folders: Folders,
    opening: Option<Snapshot>,
    matches: Vec<Snapshot>,
    data: String,
}

impl Offer {
    pub(in crate::chat) async fn read(pool: &PgPool, session: i64) -> Result<Self, Fault> {
        let opening: Option<Snapshot> = sqlx::query_as(WAITING)
            .bind(session)
            .fetch_optional(pool)
            .await?;
        let folders = if opening.is_some() {
            Folders::existing(pool, &LIMITS).await?
        } else {
            Folders::fitting(Vec::new(), &LIMITS)?
        };
        let mut matches = Vec::new();
        let mut data = String::from("[");
        if opening.is_some() {
            let rows: Vec<Snapshot> = sqlx::query_as(MATCHES)
                .bind(session)
                .bind(PLACEHOLDERS)
                .bind(MAX_MATCHES)
                .fetch_all(pool)
                .await?;
            for row in rows {
                if tree::checked(&row.title).is_err()
                    || row.parent_titles.iter().any(|t| tree::checked(t).is_err())
                {
                    continue;
                }
                let encoded = json!({"chat": matches.len() + 1, "title": row.title}).to_string();
                let comma = usize::from(!matches.is_empty());
                if data.len() + comma + encoded.len() + 1 > MAX_MATCH_BYTES {
                    break;
                }
                if comma > 0 {
                    data.push(',');
                }
                data.push_str(&encoded);
                matches.push(row);
            }
        }
        data.push(']');
        Ok(Self {
            folders,
            opening,
            matches,
            data,
        })
    }

    pub(in crate::chat) fn json(&self) -> &str {
        &self.folders.data
    }

    pub(in crate::chat) fn matches(&self) -> &str {
        &self.data
    }

    /// The caller holds the tree lock and opening session; it checks the
    /// sending device before committing.
    /// Reject a stale group whole: it must not become a one-chat new folder.
    pub(in crate::chat) async fn file(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        selection: &Selection,
    ) -> Result<(), Fault> {
        let Some(opening) = &self.opening else {
            return Ok(());
        };
        let mut selected = Vec::with_capacity(selection.chats.len() + 1);
        selected.push(opening);
        for &number in &selection.chats {
            let Some(row) = number.checked_sub(1).and_then(|n| self.matches.get(n)) else {
                return Ok(());
            };
            selected.push(row);
        }
        // A session's bots are immutable. Recheck the mutable fields and
        // source ancestry in stable lock order, including group retirement.
        selected.sort_unstable_by_key(|row| row.id);
        let ids: Vec<i64> = selected.iter().map(|row| row.id).collect();
        let mut rows = sqlx::query_as::<_, Snapshot>(RECHECK)
            .bind(&ids)
            .bind(opening.id)
            .fetch(&mut **tx);
        for &expected in &selected {
            if rows.try_next().await?.as_ref() != Some(expected) {
                return Ok(());
            }
        }
        drop(rows);
        let (folder, made_title) = if let Some(number) = selection.folder {
            let Some(folder) = self.folders.numbered(number) else {
                return Ok(());
            };
            let Some(folder) = folder.unchanged(tx).await? else {
                return Ok(());
            };
            (folder, None)
        } else if let Some(title) = selection.new_folder.as_deref() {
            if selected.len() < 2 || title.chars().count() > 40 {
                return Ok(());
            }
            let Ok(Some(Destination::New(title))) = self.folders.new_title(title) else {
                return Ok(());
            };
            // Catch duplicates created or renamed while the model was working,
            // including archived folders and paths outside the prompt budget.
            let taken: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM croffle.chat_folders WHERE lower(title) = lower($1))",
            )
            .bind(&title)
            .fetch_one(&mut **tx)
            .await?;
            if taken {
                return Ok(());
            }
            let folder = match tree::create_folder(tx, &title).await {
                Ok(folder) => folder,
                Err(Fault::Limited) => return Ok(()),
                Err(fault) => return Err(fault),
            };
            (folder, Some(title))
        } else {
            return Ok(());
        };
        let moved: Vec<_> = selected
            .into_iter()
            .filter(|row| row.folder_id != Some(folder))
            .collect();
        if moved.is_empty() {
            return Ok(());
        }
        let chats: Vec<i64> = moved.iter().map(|row| row.id).collect();
        let previous: Vec<Option<i64>> = moved.iter().map(|row| row.folder_id).collect();
        sqlx::query("UPDATE croffle.sessions SET folder_id = $2 WHERE id = ANY ($1)")
            .bind(&chats)
            .bind(folder)
            .execute(&mut **tx)
            .await?;
        record_automatic(tx, &chats, &previous, folder, made_title.as_deref()).await
    }
}
