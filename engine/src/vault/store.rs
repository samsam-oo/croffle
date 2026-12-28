//! Every writer holds the workspace's advisory lock. Only metadata enters
//! SQL. A fresh file is synced *before* its row is installed, and the old
//! one is deleted only after a confirmed commit. Cancellation, rollback or
//! an ambiguous commit may leave an orphan for the ordinary age-based sweep,
//! never a committed row pointing at an unwritten or prematurely deleted file.

use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;
use sqlx::{FromRow, PgPool, Postgres, Row, Transaction};

use super::keys::{Version, Workspace};
use super::values::Values;
use crate::mcp::oauth::store::{Stored, Vault};
use crate::{Fault, accounts, mcp};

const LOCK: i64 = i64::from_be_bytes(*b"crofvlt1");

pub(super) struct Files {
    workspace: Workspace,
    vault: Vault,
    version: i64,
}

impl Files {
    async fn load(workspace: Workspace, tx: &mut Transaction<'_, Postgres>) -> Result<Self, Fault> {
        let key = Version::current(tx).await?;
        Ok(Self {
            vault: workspace.vault(&key)?,
            workspace,
            version: key.version,
        })
    }

    pub(super) fn version(&self) -> i64 {
        self.version
    }

    pub(super) fn sweep(&self, referenced: &std::collections::HashSet<String>) {
        self.vault.sweep(referenced);
    }
}

// Both IDs are fixed-length hex and the kind is a closed database enum.
// Bind even the original account, which keeps its historical home and key.
pub(super) fn identity(account: &str, kind: &str, id: &str) -> String {
    format!("{account}:{kind}:{id}")
}

/// Startup precedes the account registry. The member ID comes from the
/// selected database, never the copy of the directory in a member database.
pub(crate) async fn check_files(
    pool: &PgPool,
    tx: &mut Transaction<'_, Postgres>,
    root: &[u8; 32],
    home: &Path,
) -> Result<(), Fault> {
    shared(tx).await?;
    let key = Version::current(tx).await?;
    let rows = sealed(tx).await?;
    if rows.is_empty() {
        return Ok(());
    }
    let account = match accounts::member_id(pool) {
        Some(id) => id,
        None => {
            sqlx::query_scalar("SELECT id FROM croffle.users WHERE is_primary")
                .fetch_one(&mut **tx)
                .await?
        }
    };
    let files = key.vault(Some(root), home.to_path_buf())?;
    for row in rows {
        let id = identity(&account, &row.kind, &row.id);
        files.check(
            &id,
            &row.metadata,
            row.generation.as_deref().ok_or(Fault::Unavailable)?,
        )?;
    }
    Ok(())
}

async fn sealed(tx: &mut Transaction<'_, Postgres>) -> Result<Vec<Entry>, Fault> {
    Ok(sqlx::query_as(
        "SELECT kind, id, metadata, generation FROM croffle.vault_entries \
         WHERE kind <> 'template' ORDER BY id FOR NO KEY UPDATE",
    )
    .fetch_all(&mut **tx)
    .await?)
}

pub(super) async fn lock(tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(LOCK)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Protect reads of a generation and its file together, not the remote call.
pub(super) async fn reader(
    pool: &PgPool,
    device: i64,
) -> Result<(Transaction<'static, Postgres>, Files), Fault> {
    let workspace = Workspace::for_pool(pool).await?;
    let mut tx = authorized(pool, device).await?;
    let files = Files::load(workspace, &mut tx).await?;
    Ok((tx, files))
}

pub(super) async fn authorized(
    pool: &PgPool,
    device: i64,
) -> Result<Transaction<'static, Postgres>, Fault> {
    let mut tx = pool.begin().await?;
    mcp::oauth::active(&mut tx, device).await?;
    shared(&mut tx).await?;
    Ok(tx)
}

pub(super) async fn shared(tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
    sqlx::query("SELECT pg_advisory_xact_lock_shared($1)")
        .bind(LOCK)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) fn parse<T: DeserializeOwned>(metadata: &str) -> Result<T, Fault> {
    serde_json::from_str(metadata).map_err(|_| Fault::Unavailable)
}

fn random<const N: usize>() -> Result<String, Fault> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| Fault::Unavailable)?;
    Ok(hex::encode(bytes))
}

#[derive(sqlx::FromRow)]
pub(super) struct Entry {
    kind: String,
    id: String,
    metadata: String,
    generation: Option<String>,
}

impl Entry {
    pub(super) async fn get(
        tx: &mut Transaction<'_, Postgres>,
        kind: &str,
        id: &str,
    ) -> Result<Self, Fault> {
        if id.len() != 32
            || !id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(Fault::Invalid);
        }
        sqlx::query_as("SELECT kind, id, metadata, generation FROM croffle.vault_index WHERE kind = $1 AND public_id = $2")
            .bind(kind).bind(id).fetch_optional(&mut **tx).await?.ok_or(Fault::Conflict)
    }

    /// Only for a link from an item's stored metadata, never a client ID.
    pub(super) async fn linked(
        tx: &mut Transaction<'_, Postgres>,
        id: &str,
    ) -> Result<(Self, String), Fault> {
        let row = sqlx::query("SELECT kind, id, metadata, generation, public_id FROM croffle.vault_index WHERE kind = 'provider' AND id = $1")
            .bind(id).fetch_optional(&mut **tx).await?.ok_or(Fault::Conflict)?;
        Ok((Self::from_row(&row)?, row.try_get("public_id")?))
    }

    pub(super) fn parse<T: DeserializeOwned>(&self) -> Result<T, Fault> {
        parse(&self.metadata)
    }

    pub(super) fn open(&self, files: &Files) -> Result<Values, Fault> {
        let generation = self.generation.as_deref().ok_or(Fault::Unavailable)?;
        let id = identity(&files.workspace.account, &self.kind, &self.id);
        match files.vault.read(&id, &self.metadata, generation)? {
            Stored::Found(values) => Ok(values),
            Stored::Lost => Err(Fault::Unavailable),
        }
    }
}

pub(super) struct Writer {
    pub tx: Transaction<'static, Postgres>,
    pub files: Files,
}

impl Writer {
    pub(super) async fn begin(pool: &PgPool, device: i64) -> Result<Self, Fault> {
        let workspace = Workspace::for_pool(pool).await?;
        let mut tx = pool.begin().await?;
        mcp::oauth::active(&mut tx, device).await?;
        lock(&mut tx).await?;
        let files = Files::load(workspace, &mut tx).await?;
        Ok(Self { tx, files })
    }

    pub(super) async fn bots(&mut self, bots: &mut Vec<i64>) -> Result<(), Fault> {
        *bots = mcp::bots(&mut self.tx, Some(std::mem::take(bots)))
            .await?
            .ok_or(Fault::Invalid)?;
        Ok(())
    }

    /// Translate a public revision ID to its row under the lock. A stale
    /// revision is never treated as a request to create a new entry.
    pub(super) async fn prepare(
        &mut self,
        kind: &str,
        id: &str,
        limit: i64,
    ) -> Result<(String, Option<Entry>), Fault> {
        if !id.is_empty() {
            let old = Entry::get(&mut self.tx, kind, id).await?;
            let id = if kind == "template" {
                random::<16>()?
            } else {
                old.id.clone()
            };
            return Ok((id, Some(old)));
        }
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM croffle.vault_entries WHERE kind = $1")
                .bind(kind)
                .fetch_one(&mut *self.tx)
                .await?;
        if count >= limit {
            return Err(Fault::Limited);
        }
        Ok((random::<16>()?, None))
    }

    pub(super) async fn unlinked(&mut self, id: &str) -> Result<(), Fault> {
        let linked: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.vault_entries WHERE kind = 'item' AND metadata::jsonb ->> 'provider' = $1)")
            .bind(id).fetch_one(&mut *self.tx).await?;
        if linked { Err(Fault::Conflict) } else { Ok(()) }
    }

    pub(super) async fn save(
        mut self,
        kind: &str,
        id: &str,
        metadata: &impl Serialize,
        values: Option<&impl Serialize>,
        old: Option<Entry>,
    ) -> Result<(), Fault> {
        let metadata = serde_json::to_string(metadata).map_err(|_| Fault::Unavailable)?;
        let generation = if let Some(values) = values {
            let generation = random::<32>()?;
            let binding = identity(&self.files.workspace.account, kind, id);
            self.files
                .vault
                .write(&binding, &metadata, &generation, values)?;
            Some(generation)
        } else {
            None
        };
        if let Some(previous) = &old {
            sqlx::query(
                "UPDATE croffle.vault_entries SET id = $2, metadata = $3, generation = $4 WHERE id = $1",
            )
            .bind(&previous.id)
            .bind(id)
            .bind(metadata)
            .bind(generation)
            .execute(&mut *self.tx)
            .await?;
        } else {
            sqlx::query("INSERT INTO croffle.vault_entries (id, metadata, generation, kind) VALUES ($1, $2, $3, $4)")
                .bind(id).bind(metadata).bind(generation).bind(kind).execute(&mut *self.tx).await?;
        }
        self.commit(old).await
    }

    /// Stage only new generations. In particular, never replace a live file
    /// in place: on any failure the old key and every old file must agree.
    pub(super) async fn rotate(mut self) -> Result<(), Fault> {
        let key = Version::advance(&mut self.tx, self.files.version).await?;
        let next = self.files.workspace.vault(&key)?;
        let rows = sealed(&mut self.tx).await?;
        for entry in &rows {
            let generation = random::<32>()?;
            let binding = identity(&self.files.workspace.account, &entry.kind, &entry.id);
            next.write(
                &binding,
                &entry.metadata,
                &generation,
                &entry.open(&self.files)?.0,
            )?;
            let updated =
                sqlx::query("UPDATE croffle.vault_entries SET generation = $2 WHERE id = $1")
                    .bind(&entry.id)
                    .bind(generation)
                    .execute(&mut *self.tx)
                    .await?;
            if updated.rows_affected() != 1 {
                return Err(Fault::Unavailable);
            }
        }
        self.tx.commit().await?;
        for generation in rows.into_iter().filter_map(|entry| entry.generation) {
            self.files.vault.delete(&generation);
        }
        Ok(())
    }

    pub(super) async fn delete(mut self, kind: &str, id: &str) -> Result<(), Fault> {
        let old = Entry::get(&mut self.tx, kind, id).await?;
        if kind == "provider" {
            self.unlinked(&old.id).await?;
        }
        sqlx::query("DELETE FROM croffle.vault_entries WHERE id = $1")
            .bind(&old.id)
            .execute(&mut *self.tx)
            .await?;
        self.commit(Some(old)).await
    }

    async fn commit(self, old: Option<Entry>) -> Result<(), Fault> {
        self.tx.commit().await?;
        if let Some(generation) = old.and_then(|entry| entry.generation) {
            self.files.vault.delete(&generation);
        }
        Ok(())
    }
}
