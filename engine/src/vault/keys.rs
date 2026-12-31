//! Load the active key under the same lock as its generations. Only the
//! workspace's fixed purpose keys are cached by the engine, never the active
//! version. A restart or another process observes the same committed switch.

use std::path::PathBuf;

use crate::db::PgPool;
use sqlx::{Postgres, Transaction};

use super::{DIR, DOMAIN};
use crate::mcp::oauth::store::Vault;
use crate::{Fault, accounts, home, secrets};

pub(super) struct Workspace {
    pub account: String,
    member: bool,
}

impl Workspace {
    // Resolve the directory binding before taking a connection for the
    // transaction: the original account's ID may itself need that pool.
    pub(super) async fn for_pool(pool: &PgPool) -> Result<Self, Fault> {
        let binding = accounts::for_pool(pool).ok_or(Fault::Unavailable)?;
        let account = binding.id().await?;
        let member = match accounts::member_id(pool) {
            Some(id) if !binding.is_primary() && id == account => true,
            None if binding.is_primary() => false,
            _ => return Err(Fault::Unavailable),
        };
        Ok(Self { account, member })
    }

    pub(super) fn vault(&self, key: &Version) -> Result<Vault, Fault> {
        let home = secrets::home().ok_or(Fault::Unavailable)?;
        if self.member {
            let root = secrets::member_root(&self.account)?;
            key.vault(Some(&root), home::member_home(home, &self.account)?)
        } else {
            key.vault(None, home.to_path_buf())
        }
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct Version {
    pub version: i64,
    salt: Vec<u8>,
}

impl Version {
    pub(super) async fn current(tx: &mut Transaction<'_, Postgres>) -> Result<Self, Fault> {
        Ok(
            sqlx::query_as("SELECT version, salt FROM croffle.vault_key WHERE singleton")
                .fetch_one(&mut **tx)
                .await?,
        )
    }

    /// A retry after rollback gets an independent key even though it
    /// reuses the version number. No part of the change is published yet.
    pub(super) async fn advance(
        tx: &mut Transaction<'_, Postgres>,
        previous: i64,
    ) -> Result<Self, Fault> {
        let mut salt = [0; 32];
        getrandom::fill(&mut salt).map_err(|_| Fault::Unavailable)?;
        Ok(sqlx::query_as(
            "UPDATE croffle.vault_key SET version = version + 1, salt = $1 \
             WHERE singleton AND version = $2 RETURNING version, salt",
        )
        .bind(&salt[..])
        .bind(previous)
        .fetch_one(&mut **tx)
        .await?)
    }

    /// Startup and members have the workspace root. For the original
    /// account at runtime, only the two purpose keys survive startup.
    /// The legacy AES key must not be an ancestor of any later key.
    pub(super) fn vault(&self, root: Option<&[u8; 32]>, home: PathBuf) -> Result<Vault, Fault> {
        let domain = match (self.version, self.salt.len()) {
            (1, 0) => DOMAIN,
            (2.., 32) => secrets::VAULT_ROTATION,
            _ => return Err(Fault::Unavailable),
        };
        let derived;
        let base = if let Some(root) = root {
            derived = secrets::derive(root, domain)?;
            &*derived
        } else {
            secrets::key(domain).ok_or(Fault::Unavailable)?
        };
        if self.version == 1 {
            return Vault::from_key(base, home, DIR, DOMAIN);
        }
        // Fixed-width HKDF info under the dedicated Vault rotation domain.
        let mut info = [0; 40];
        info[..8].copy_from_slice(&self.version.to_be_bytes());
        info[8..].copy_from_slice(&self.salt);
        let key = secrets::derive(base, &info)?;
        Vault::from_key(&key, home, DIR, DOMAIN)
    }
}
