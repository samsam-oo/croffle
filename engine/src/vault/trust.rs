//! Standing consent to use one login on a site it isn't saved for. Only a
//! paired device's answer adds a record, in the transaction that dispatches
//! that answer. A record pins one revision and never follows an edit.
//!
//! Lock order: device, Vault file lock, control, this table, activity. The
//! table lock serializes new and revoked consent with automatic dispatch:
//! a second account can't appear, or the only one go, before it commits.

use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};

use super::{Field, Item, Login, access, store, validate_origin};
use crate::Fault;
use crate::ai::tools::schedule;

/// Per workspace, including records that no longer match any login.
const MAX_SITES: i64 = 256;

/// Serialized for the paired overview only, never for a bot.
#[derive(Serialize, sqlx::FromRow)]
pub(crate) struct Site {
    id: String,
    pub(crate) bot: i64,
    pub(crate) origin: String,
    pub(crate) name: String,
    source: String,
    #[serde(skip)]
    identity: String,
}

/// One-way: a live login's private locator must not be readable from SQL.
/// Lengths keep adjacent parts apart, and a missing one from an empty one.
fn digest(parts: &[Option<&str>]) -> String {
    let mut hash = Sha256::new();
    hash.update(b"croffle.vault.trust.v1");
    for part in parts {
        match part {
            Some(text) => {
                hash.update([1_u8]);
                hash.update((text.len() as u64).to_be_bytes());
                hash.update(text);
            }
            None => hash.update([0_u8]),
        }
    }
    hex::encode(hash.finalize())
}

/// Trust adds a site, never an approval: Ask items keep asking.
fn saved_identity(item: &Item, bot: i64, origin: &str) -> Result<String, Fault> {
    if item.approval != "auto" || !item.bots.contains(&bot) || item.origin == origin {
        return Err(Fault::Forbidden);
    }
    // The public ID already covers the metadata and any provider revision.
    Ok(digest(&[Some("saved"), Some(&item.id)]))
}

fn live_identity(login: &Login, bot: i64, origin: &str) -> Result<String, Fault> {
    let (destination, locator, title, username) = login.trust_identity()?;
    if destination != origin || !login.item.bots.contains(&bot) {
        return Err(Fault::Forbidden);
    }
    let revision = login.item.provider.as_deref().ok_or(Fault::Invalid)?;
    Ok(digest(&[
        Some("live"),
        Some(revision),
        Some(locator),
        Some(title),
        username,
    ]))
}

impl Site {
    fn new(
        bot: i64,
        origin: &str,
        name: &str,
        source: &str,
        identity: String,
    ) -> Result<Self, Fault> {
        validate_origin(origin)?;
        Ok(Self {
            id: store::random::<16>()?,
            bot,
            origin: origin.into(),
            name: name.into(),
            source: source.into(),
            identity,
        })
    }

    pub(crate) fn saved(item: &Item, bot: i64, origin: &str) -> Result<Self, Fault> {
        let identity = saved_identity(item, bot, origin)?;
        validate_origin(&item.origin)?;
        Self::new(bot, origin, &item.name, &item.origin, identity)
    }

    pub(crate) fn live(login: &Login, bot: i64, origin: &str) -> Result<Self, Fault> {
        let identity = live_identity(login, bot, origin)?;
        let source = match login.item.id.split_once(':') {
            Some(("op", _)) => "1Password",
            Some(("dcli", _)) => "Dashlane",
            _ => return Err(Fault::Invalid),
        };
        Self::new(bot, origin, &login.item.name, source, identity)
    }

    pub(crate) fn matches_saved(&self, item: &Item) -> bool {
        saved_identity(item, self.bot, &self.origin).is_ok_and(|id| id == self.identity)
    }

    pub(crate) fn matches_live(&self, login: &Login) -> bool {
        live_identity(login, self.bot, &self.origin).is_ok_and(|id| id == self.identity)
    }

    /// The caller holds the answering device's lock. Repeating a consent
    /// keeps the existing record, even when the list is full.
    pub(crate) async fn remember(&self, tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
        sqlx::query("LOCK TABLE croffle.vault_trusted_sites IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut **tx)
            .await?;
        // The foreign key alone would accept a deleted bot.
        sqlx::query_scalar::<_, i32>("SELECT 1 FROM croffle.bots WHERE id = $1 FOR KEY SHARE")
            .bind(self.bot)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(Fault::Forbidden)?;
        let (count, known): (i64, bool) = sqlx::query_as(
            "SELECT count(*), \
                 COALESCE(bool_or(bot = $1 AND origin = $2 AND identity = $3), false) \
             FROM croffle.vault_trusted_sites",
        )
        .bind(self.bot)
        .bind(&self.origin)
        .bind(&self.identity)
        .fetch_one(&mut **tx)
        .await?;
        if known {
            return Ok(());
        }
        if count >= MAX_SITES {
            return Err(Fault::Limited);
        }
        sqlx::query(
            "INSERT INTO croffle.vault_trusted_sites (id, bot, origin, identity, name, source) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&self.id)
        .bind(self.bot)
        .bind(&self.origin)
        .bind(&self.identity)
        .bind(&self.name)
        .bind(&self.source)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    /// Pin this record through dispatch, still the only one for its bot
    /// and origin. A stale second record also means the user must choose.
    pub(crate) async fn recheck(&self, tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
        match pin(tx, self.bot, &self.origin).await?.as_slice() {
            [(id, identity)] if *id == self.id && *identity == self.identity => Ok(()),
            _ => Err(Fault::Conflict),
        }
    }
}

/// At most two records: enough to tell none, one and several apart.
async fn pin(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    origin: &str,
) -> Result<Vec<(String, String)>, Fault> {
    // Automatic dispatches share this; adding and revoking wait for them.
    sqlx::query("LOCK TABLE croffle.vault_trusted_sites IN SHARE MODE")
        .execute(&mut **tx)
        .await?;
    Ok(sqlx::query_as(
        "SELECT id, identity FROM croffle.vault_trusted_sites \
         WHERE bot = $1 AND origin = $2 LIMIT 2",
    )
    .bind(bot)
    .bind(origin)
    .fetch_all(&mut **tx)
    .await?)
}

/// For an automatic exact match, which any trust for this site makes
/// ambiguous. Pins the absence through dispatch.
pub(crate) async fn recheck_empty(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    origin: &str,
) -> Result<(), Fault> {
    if pin(tx, bot, origin).await?.is_empty() {
        Ok(())
    } else {
        Err(Fault::Conflict)
    }
}

/// A saved exact match may appear while a trusted login is being read. The
/// caller holds the shared Vault lock, so none can be added after this.
pub(crate) async fn require_no_exact(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    origin: &str,
    fields: &[Field],
) -> Result<(), Fault> {
    let items = access::eligible_in(tx, bot, origin).await?;
    if items
        .iter()
        .any(|item| access::permitted(item, fields, false))
    {
        return Err(Fault::Conflict);
    }
    Ok(())
}

/// Every record for this site, including stale ones the caller must not skip.
pub(crate) async fn for_origin(pool: &PgPool, bot: i64, origin: &str) -> Result<Vec<Site>, Fault> {
    Ok(sqlx::query_as(
        "SELECT id, bot, origin, name, source, identity FROM croffle.vault_trusted_sites \
         WHERE bot = $1 AND origin = $2 ORDER BY created_at, id",
    )
    .bind(bot)
    .bind(origin)
    .fetch_all(pool)
    .await?)
}

pub(super) async fn list(tx: &mut Transaction<'_, Postgres>) -> Result<Vec<Site>, Fault> {
    Ok(sqlx::query_as(
        "SELECT id, bot, origin, name, source, identity FROM croffle.vault_trusted_sites \
         ORDER BY created_at, id",
    )
    .fetch_all(&mut **tx)
    .await?)
}

/// Needs neither an unlocked Vault nor its files or readers. The delete's
/// own table lock waits for any dispatch that already pinned the record.
pub(super) async fn revoke(pool: &PgPool, device: i64, id: &str) -> Result<(), Fault> {
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Fault::Invalid);
    }
    let mut tx = pool.begin().await?;
    schedule::lock_devices(&mut tx, &[device]).await?;
    let deleted = sqlx::query("DELETE FROM croffle.vault_trusted_sites WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if deleted.rows_affected() != 1 {
        return Err(Fault::Conflict);
    }
    Ok(tx.commit().await?)
}

#[cfg(test)]
mod tests;
