//! The folder of a new chat, chosen by the helper in the answer that names
//! it. Not a small Organize: only the new chat can move, and only into a
//! folder that is there. No sorting, undo record, message sampling, local
//! matching or additional model call.

use sqlx::{PgExecutor, Postgres, Transaction};

use super::folders::{Folders, Limits};
use crate::Fault;
use crate::db::PgPool;

/// Every new chat pays for these, so fewer than for Organize, and none of
/// the titles in them.
const LIMITS: Limits = Limits {
    folders: 100,
    bytes: 4 * 1024,
    members: 0,
};

/// The existing folders the helper may choose from, by number.
pub(in crate::chat) struct Offer(Folders);

impl Offer {
    /// No folder's name leaves the engine for a chat that cannot be filed.
    pub(in crate::chat) async fn read(pool: &PgPool, session: i64) -> Result<Self, Fault> {
        Ok(Self(if waiting(pool, session).await? {
            Folders::existing(pool, &LIMITS).await?
        } else {
            Folders::fitting(Vec::new(), &LIMITS)?
        }))
    }

    /// The numbered paths as one line of JSON.
    pub(in crate::chat) fn json(&self) -> &str {
        &self.0.data
    }

    /// Files the chat into the folder `number`, unless there is none or the
    /// chat or anything on the folder's path was changed meanwhile. The
    /// caller holds the tree lock and the session row.
    pub(in crate::chat) async fn file(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        session: i64,
        number: usize,
    ) -> Result<(), Fault> {
        let Some(folder) = self.0.numbered(number) else {
            return Ok(());
        };
        if !waiting(&mut **tx, session).await? {
            return Ok(());
        }
        if let Some(folder) = folder.unchanged(tx).await? {
            sqlx::query("UPDATE croffle.sessions SET folder_id = $2 WHERE id = $1")
                .bind(session)
                .bind(folder)
                .execute(&mut **tx)
                .await?;
        }
        Ok(())
    }
}

/// Whether the chat still waits for its name where it was created. A row in
/// `chat_order` says nothing about that: moving any item writes one for all.
async fn waiting(db: impl PgExecutor<'_>, session: i64) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.sessions s WHERE s.id = $1 \
            AND s.auto_title AND NOT s.is_primary AND NOT s.connected_app \
            AND s.folder_id IS NULL AND NOT s.placed_by_hand \
            AND NOT s.pinned AND NOT s.archived AND NOT s.hidden AND NOT s.channel_only)",
    )
    .bind(session)
    .fetch_one(db)
    .await?)
}
