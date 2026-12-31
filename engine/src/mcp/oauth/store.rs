//! Where MCP OAuth grants live, sealed with a key derived from the engine's
//! secret key.
//!
//! No token or other secret of a grant is ever stored in PostgreSQL. A
//! grant ([`Grant`]: access and refresh token, expiry, and what refreshing
//! needs) is one file `<AI home>/mcp-oauth/<generation>`, where the AI home
//! is [`CROFFLE_AI_HOME`](crate::home::HOME) or its standalone default
//! ([`home::root_from`]), both directories `0700` and the file `0600`,
//! replaced only by an atomic rename of a synced private temporary file.
//! The file is AES-256-GCM with a fresh random 96-bit nonce per write
//! (`0x02 ‖ nonce ‖ ciphertext ‖ tag`) under the key that
//! [`secrets`](crate::secrets) derives for [`DOMAIN`], with the server's ID
//! and URL and the generation as associated data, so a file opens only for
//! the grant it was written for. [`crate::integrations::vault`] keeps
//! provider keys in the same format in its own directory, with its own
//! derived key and leading associated data, so neither kind of file opens as
//! the other. Files of the earlier format (`0x01`, sealed directly under the
//! secret key) are resealed at startup by [`Vault::migrate`], the only code
//! that opens them.
//!
//! `croffle.mcp_oauth_grants` (migration `0033`) holds metadata only: per
//! server ID the grant's `generation` (32 random bytes as lowercase hex,
//! new on every sign-in, kept across refreshes, the file name and the
//! identity approvals are bound to), its `status`, and `updated_at`. A
//! grant is `reconnect` once it can no longer be used: the provider refused
//! a refresh, the access token expired or was rejected without a refresh
//! token, or its file is missing or does not open. Only a new sign-in
//! makes it usable again.
//!
//! Refreshing is single-flight: under a per-server refresh lock, [`access`]
//! refreshes a token that expires within [`AHEAD`] seconds, and every
//! concurrent caller then reads the result. The grant row is locked only to
//! store the result, so nothing else waits for a token endpoint. A refresh
//! never overwrites a newer sign-in or a removal (the generation is checked
//! under the row lock), and a transient failure keeps the current token
//! only until it expires.
//! Before the engine's keys are set up nothing is read or written and a
//! server with a grant is never used anonymously ([`Fault::Unavailable`]).
//!
//! Writers of grants ([`save`], [`remove`]) run in the caller's
//! transaction; the caller then calls [`discard`] for each file that may
//! have become unreferenced, which deletes it only when no row names it,
//! so an ambiguous commit never leaves a live grant without its file.
//! Files left by a crash or cancellation are swept by [`statuses`] once
//! they are older than [`ORPHAN_AGE`].

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, Permissions};
use std::io::{self, ErrorKind, Read as _, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::db::PgPool;
use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use rustix::fs::{Mode, OFlags};
use rustix::io::Errno;
use serde::Serialize;
use serde::de::DeserializeOwned;
use sqlx::{PgExecutor, Postgres, Transaction};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use super::provider::{self, Grant};
use crate::mcp::transport::Listed;
use crate::{Fault, home, secrets};

/// Directory of the grant files inside the AI home; never a profile name
/// (32 hex digits) or the shared working directory.
pub(crate) const DIR: &str = "mcp-oauth";
/// Prefix of a sealed file being written.
const TEMP_PREFIX: &str = ".tmp-";
/// Format version of a sealed file, its first byte: under a derived key.
const VERSION: u8 = 2;
/// The earlier format: directly under the secret key.
const LEGACY_VERSION: u8 = 1;
/// Leads the associated data of every sealed grant and names its key.
pub(crate) const DOMAIN: &[u8] = b"croffle.mcp.oauth.grant.v1";
/// Random bytes of a generation.
const GENERATION_BYTES: usize = 32;
/// Largest sealed file read.
const MAX_FILE_BYTES: u64 = 256 * 1024;
/// Seconds before expiry from which an access token is refreshed.
const AHEAD: i64 = 60;
/// First key of the per-server refresh lock (`pg_advisory_xact_lock(int,
/// int)`, a key space apart from the single-key locks used elsewhere).
const REFRESH_LOCK: i32 = 0x4d43_504f;
/// Age from which an unreferenced sealed file or temporary file is swept.
const ORPHAN_AGE: Duration = Duration::from_secs(15 * 60);
const CONNECTED: &str = "connected";
const RECONNECT: &str = "reconnect";

/// A grant installed by [`save`].
pub(crate) struct Installed {
    /// The new grant's generation; its file is written.
    pub(crate) generation: String,
    /// The generation it replaced, if any, for [`discard`] after commit.
    pub(crate) superseded: Option<String>,
}

/// Whether OAuth sign-in can be used: the engine's keys are set up and it
/// has a usable AI home.
pub(crate) fn enabled() -> bool {
    secrets::key(DOMAIN).is_some()
}

/// Installs `grant` as the grant of server `id` at `url`, under a new
/// generation whose file is written before this returns, waiting for any
/// refresh in flight. The superseded generation's file stays until
/// [`discard`]; on error no new file is left behind.
pub(crate) async fn save(
    pool: &PgPool,
    tx: &mut Transaction<'_, Postgres>,
    id: &str,
    url: &str,
    grant: &Grant,
) -> Result<Installed, Fault> {
    let vault = vault(pool)?;
    let generation = new_generation()?;
    vault.write(id, url, &generation, grant)?;
    let installed = install(tx, id, &generation).await;
    if installed.is_err() {
        vault.delete(&generation);
    }
    installed.map(|superseded| Installed {
        generation,
        superseded,
    })
}

/// Points server `id` at `generation`, returning the generation replaced.
async fn install(
    tx: &mut Transaction<'_, Postgres>,
    id: &str,
    generation: &str,
) -> Result<Option<String>, Fault> {
    // A concurrent first sign-in can win the insert; the row is then
    // there to lock on the next round.
    for _ in 0..3 {
        let current: Option<String> = sqlx::query_scalar(
            "SELECT generation FROM croffle.mcp_oauth_grants WHERE server_id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some(current) = current {
            sqlx::query(
                "UPDATE croffle.mcp_oauth_grants \
                 SET generation = $2, status = 'connected', updated_at = now() \
                 WHERE server_id = $1",
            )
            .bind(id)
            .bind(generation)
            .execute(&mut **tx)
            .await?;
            return Ok(Some(current));
        }
        let inserted = sqlx::query(
            "INSERT INTO croffle.mcp_oauth_grants (server_id, generation, status) \
             VALUES ($1, $2, 'connected') ON CONFLICT (workspace_id, server_id) DO NOTHING",
        )
        .bind(id)
        .bind(generation)
        .execute(&mut **tx)
        .await?
        .rows_affected();
        if inserted == 1 {
            return Ok(None);
        }
    }
    Err(Fault::Conflict)
}

/// Forgets the grant and any pending sign-in of server `id`, returning the
/// removed generation for [`discard`] after commit.
pub(crate) async fn remove(
    tx: &mut Transaction<'_, Postgres>,
    id: &str,
) -> Result<Option<String>, Fault> {
    let removed: Option<String> = sqlx::query_scalar(
        "DELETE FROM croffle.mcp_oauth_grants WHERE server_id = $1 RETURNING generation",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM croffle.mcp_oauth_pending WHERE server_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(removed)
}

/// Deletes the file of `generation` unless a grant row names it, after the
/// transaction that may have stopped naming it ended, however it ended.
/// Best effort: a file it cannot decide on is kept for the sweep.
pub(crate) async fn discard(pool: &PgPool, generation: &str) {
    let Ok(vault) = vault(pool) else {
        return;
    };
    if !valid_generation(generation) {
        return;
    }
    let referenced: Result<bool, sqlx::Error> = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.mcp_oauth_grants WHERE generation = $1)",
    )
    .bind(generation)
    .fetch_one(pool)
    .await;
    if let Ok(false) = referenced {
        vault.delete(generation);
    }
}

/// `connected` or `reconnect` per server with a grant; a server without
/// one is absent. Also sweeps orphaned grant files.
pub(crate) async fn statuses(pool: &PgPool) -> Result<HashMap<String, &'static str>, Fault> {
    let rows: Vec<(String, String, String)> =
        sqlx::query_as("SELECT server_id, generation, status FROM croffle.mcp_oauth_grants")
            .fetch_all(pool)
            .await?;
    let mut statuses = HashMap::with_capacity(rows.len());
    let mut referenced = HashSet::with_capacity(rows.len());
    for (id, generation, status) in rows {
        statuses.insert(id, status_name(&status)?);
        referenced.insert(generation);
    }
    if let Ok(vault) = vault(pool) {
        vault.sweep(&referenced);
    }
    Ok(statuses)
}

/// The generation of server `id`'s grant, `connected` or not; stable
/// across refreshes, new on every sign-in.
pub(crate) async fn generation(pool: &PgPool, id: &str) -> Result<Option<String>, Fault> {
    Ok(
        sqlx::query_scalar("SELECT generation FROM croffle.mcp_oauth_grants WHERE server_id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?,
    )
}

/// The access token to send to server `id` at `url`, refreshed when it
/// expires within [`AHEAD`] seconds. `None` only when the server has no
/// grant and none was `expected`. [`Fault::Unauthorized`] when the grant
/// is not the `expected` generation (also one that appeared or went away),
/// needs reconnecting, or turns out unusable now (then marked
/// `reconnect`); [`Fault::Unavailable`] without the grant key, on storage
/// errors, or when a transient refresh failure leaves only an expired
/// token.
pub(crate) async fn access(
    pool: &PgPool,
    id: &str,
    url: &str,
    expected: Option<&str>,
) -> Result<Option<Zeroizing<String>>, Fault> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT generation, status FROM croffle.mcp_oauth_grants WHERE server_id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    let Some((generation, status)) = row else {
        return match expected {
            None => Ok(None),
            Some(_) => Err(Fault::Unauthorized),
        };
    };
    usable(&generation, &status, expected)?;
    let vault = vault(pool)?;
    let Stored::Found(mut grant) = vault.read::<Grant>(id, url, &generation)? else {
        reconnect(pool, id, &generation).await?;
        return Err(Fault::Unauthorized);
    };
    if !due(&grant, AHEAD) {
        return Ok(Some(token_of(&mut grant)));
    }
    drop(grant);
    renew(pool, &vault, id, url, &generation).await.map(Some)
}

/// Refreshes grant `generation` of server `id` unless a concurrent caller
/// already did. Callers queue on the server's refresh lock, which nothing
/// else takes, so sign-ins, removals, and registry changes never wait for
/// the token endpoint; the grant row is locked only briefly afterwards to
/// store the result, and only while the row still names `generation`.
async fn renew(
    pool: &PgPool,
    vault: &Vault,
    id: &str,
    url: &str,
    generation: &str,
) -> Result<Zeroizing<String>, Fault> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1, hashtext($2))")
        .bind(REFRESH_LOCK)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT generation, status FROM croffle.mcp_oauth_grants WHERE server_id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((current, status)) = row else {
        return Err(Fault::Unauthorized);
    };
    usable(&current, &status, Some(generation))?;
    let Stored::Found(mut grant) = vault.read::<Grant>(id, url, generation)? else {
        reconnect(&mut *tx, id, generation).await?;
        tx.commit().await?;
        return Err(Fault::Unauthorized);
    };
    if !due(&grant, AHEAD) {
        return Ok(token_of(&mut grant));
    }
    let expired = due(&grant, 0);
    if grant.refresh_token.is_none() {
        if !expired {
            return Ok(token_of(&mut grant));
        }
        reconnect(&mut *tx, id, generation).await?;
        tx.commit().await?;
        return Err(Fault::Unauthorized);
    }
    match provider::refresh(&grant, Listed::for_pool(pool)).await {
        Ok(mut fresh) => {
            // Removed or signed in again meanwhile: the result is dropped.
            let Some((current, status)) = locked(&mut tx, id).await? else {
                return Err(Fault::Unauthorized);
            };
            usable(&current, &status, Some(generation))?;
            vault.write(id, url, generation, &fresh)?;
            touch(&mut tx, id).await?;
            tx.commit().await?;
            Ok(token_of(&mut fresh))
        }
        Err(Fault::Unauthorized) => {
            reconnect(&mut *tx, id, generation).await?;
            tx.commit().await?;
            Err(Fault::Unauthorized)
        }
        Err(_) if !expired => Ok(token_of(&mut grant)),
        Err(_) => Err(Fault::Unavailable),
    }
}

/// Marks `token`, of grant `generation`, expired when it is exactly the
/// current access token of server `id` at `url` (compared in constant time),
/// so the next [`access`] refreshes or asks to reconnect. Any other token is
/// ignored: the grant was refreshed or replaced meanwhile, the latter maybe
/// for another URL.
pub(crate) async fn rejected(
    pool: &PgPool,
    id: &str,
    url: &str,
    generation: &str,
    token: &str,
) -> Result<(), Fault> {
    let vault = vault(pool)?;
    let mut tx = pool.begin().await?;
    let Some((current, status)) = locked(&mut tx, id).await? else {
        return Ok(());
    };
    if usable(&current, &status, Some(generation)).is_err() {
        return Ok(());
    }
    let Stored::Found(mut grant) = vault.read::<Grant>(id, url, generation)? else {
        reconnect(&mut *tx, id, generation).await?;
        return Ok(tx.commit().await?);
    };
    let current: bool = grant.access_token.as_bytes().ct_eq(token.as_bytes()).into();
    if !current {
        return Ok(());
    }
    grant.expires_at = Some(0);
    vault.write(id, url, generation, &grant)?;
    touch(&mut tx, id).await?;
    Ok(tx.commit().await?)
}

/// Locks server `id`'s grant row, answering its generation and status.
async fn locked(
    tx: &mut Transaction<'_, Postgres>,
    id: &str,
) -> Result<Option<(String, String)>, Fault> {
    Ok(sqlx::query_as(
        "SELECT generation, status FROM croffle.mcp_oauth_grants WHERE server_id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?)
}

/// Records that the grant file of server `id` was rewritten.
async fn touch(tx: &mut Transaction<'_, Postgres>, id: &str) -> Result<(), Fault> {
    sqlx::query("UPDATE croffle.mcp_oauth_grants SET updated_at = now() WHERE server_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Marks grant `generation` of server `id` as needing a new sign-in; a
/// newer sign-in is left alone.
async fn reconnect(db: impl PgExecutor<'_>, id: &str, generation: &str) -> Result<(), Fault> {
    sqlx::query(
        "UPDATE croffle.mcp_oauth_grants SET status = 'reconnect', updated_at = now() \
         WHERE server_id = $1 AND generation = $2",
    )
    .bind(id)
    .bind(generation)
    .execute(db)
    .await?;
    Ok(())
}

/// A grant is used only as the `expected` generation and while connected.
fn usable(generation: &str, status: &str, expected: Option<&str>) -> Result<(), Fault> {
    if expected == Some(generation) && status == CONNECTED {
        Ok(())
    } else {
        Err(Fault::Unauthorized)
    }
}

fn status_name(status: &str) -> Result<&'static str, Fault> {
    match status {
        CONNECTED => Ok(CONNECTED),
        RECONNECT => Ok(RECONNECT),
        _ => Err(Fault::Unavailable),
    }
}

/// Whether `grant`'s access token expires within `ahead` seconds; one
/// without a known expiry never is.
fn due(grant: &Grant, ahead: i64) -> bool {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        });
    grant
        .expires_at
        .is_some_and(|at| at <= now.saturating_add(ahead))
}

/// Moves the access token out of `grant`, which zeroizes the rest.
fn token_of(grant: &mut Grant) -> Zeroizing<String> {
    Zeroizing::new(std::mem::take(&mut grant.access_token))
}

fn new_generation() -> Result<String, Fault> {
    let mut bytes = [0_u8; GENERATION_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| Fault::Unavailable)?;
    Ok(hex::encode(bytes))
}

/// Generations are generated, never taken from users; one names a file.
fn valid_generation(generation: &str) -> bool {
    generation.len() == GENERATION_BYTES * 2
        && generation
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn vault(pool: &PgPool) -> Result<Vault, Fault> {
    Vault::for_pool(pool, DIR, DOMAIN)
}

/// A sealed file read by [`Vault::read`].
pub(crate) enum Stored<T> {
    Found(T),
    /// Missing, or not written with this key and domain for this ID, scope,
    /// and generation.
    Lost,
}

/// Sealed files of one kind in their own directory under an AI home.
pub(crate) struct Vault {
    cipher: Cipher,
    /// The AI home.
    home: PathBuf,
    /// Directory name inside `home`.
    dir: &'static str,
    /// Leads the associated data of every file and names the key; unique
    /// per kind.
    domain: &'static [u8],
}

impl Vault {
    /// Every read, write and orphan sweep must use the workspace that
    /// owns the referencing rows, not a process-wide directory.
    pub(crate) fn for_pool(
        pool: &PgPool,
        dir: &'static str,
        domain: &'static [u8],
    ) -> Result<Self, Fault> {
        let home = secrets::home().ok_or(Fault::Unavailable)?;
        if let Some(id) = crate::accounts::member_id(pool) {
            let root = secrets::member_root(&id)?;
            return Self::new(&root, home::member_home(home, &id)?, dir, domain);
        }
        Self::from_key(
            secrets::key(domain).ok_or(Fault::Unavailable)?,
            home.to_path_buf(),
            dir,
            domain,
        )
    }

    /// The vault `dir` in `home` under the key derived from the secret key
    /// `root` for `domain`; `root` itself is not kept.
    pub(crate) fn new(
        root: &[u8; 32],
        home: PathBuf,
        dir: &'static str,
        domain: &'static [u8],
    ) -> Result<Self, Fault> {
        let key = secrets::derive(root, domain)?;
        Self::from_key(&key, home, dir, domain)
    }

    /// Use an already derived file key with the same format and AAD domain.
    pub(crate) fn from_key(
        key: &[u8; 32],
        home: PathBuf,
        dir: &'static str,
        domain: &'static [u8],
    ) -> Result<Self, Fault> {
        Ok(Self {
            cipher: Cipher::new(key)?,
            home,
            dir,
            domain,
        })
    }

    /// [`Vault::new`] with the secret key in hex.
    #[cfg(test)]
    pub(crate) fn at(root: &str, home: PathBuf, dir: &'static str, domain: &'static [u8]) -> Self {
        let mut key = [0_u8; 32];
        hex::decode_to_slice(root, &mut key).expect("valid key");
        Self::new(&key, home, dir, domain).expect("vault")
    }

    /// Brings the file of `generation`, written for `id` and `scope`, to the
    /// current format, for startup only. A file of the earlier format, sealed
    /// under the secret key `root`, is replaced atomically by its contents
    /// sealed under the derived key; one already current is only checked, so
    /// an interrupted migration can be run again. A missing file is left
    /// missing. Any other file fails with [`Fault::Invalid`] and stays as it
    /// is: it is damaged, or was sealed under another key or for something
    /// else.
    pub(crate) fn migrate(
        &self,
        id: &str,
        scope: &str,
        generation: &str,
        root: &[u8; 32],
    ) -> Result<(), Fault> {
        if !valid_generation(generation) {
            return Err(Fault::Invalid);
        }
        let dir = self.dir()?;
        let Some(sealed) = load(&dir, generation, false)? else {
            return Ok(());
        };
        let aad = aad(self.domain, id, scope, generation);
        if sealed.first() != Some(&LEGACY_VERSION) {
            return self.cipher.decrypt(VERSION, &aad, &sealed).map(drop);
        }
        let plain = Cipher::new(root)?.decrypt(LEGACY_VERSION, &aad, &sealed)?;
        replace(&dir, generation, &self.cipher.encrypt(&aad, plain)?)
    }

    /// Check a current-format file at startup. Unlike the older stores,
    /// user Vault entries never had a format sealed directly by the root.
    pub(crate) fn check(&self, id: &str, scope: &str, generation: &str) -> Result<(), Fault> {
        if !valid_generation(generation) {
            return Err(Fault::Invalid);
        }
        if let Some(sealed) = load(&self.dir()?, generation, true)? {
            let aad = aad(self.domain, id, scope, generation);
            self.cipher.decrypt(VERSION, &aad, &sealed).map(drop)?;
        }
        Ok(())
    }

    /// The vault's directory, created `0700` like the AI home if missing;
    /// both must be real directories closed to group and others.
    fn dir(&self) -> Result<PathBuf, Fault> {
        home::ensure_root(&self.home)?;
        let dir = self.home.join(self.dir);
        home::private_dir(&dir)?;
        Ok(dir)
    }

    /// Seals `value` as the file of `generation`, bound to `id` and `scope`,
    /// replacing it atomically.
    pub(crate) fn write(
        &self,
        id: &str,
        scope: &str,
        generation: &str,
        value: &impl Serialize,
    ) -> Result<(), Fault> {
        if !valid_generation(generation) {
            return Err(Fault::Invalid);
        }
        let dir = self.dir()?;
        let sealed = self
            .cipher
            .seal(&aad(self.domain, id, scope, generation), value)?;
        replace(&dir, generation, &sealed)
    }

    /// Opens the file of `generation` written for `id` and `scope`.
    pub(crate) fn read<T: DeserializeOwned>(
        &self,
        id: &str,
        scope: &str,
        generation: &str,
    ) -> Result<Stored<T>, Fault> {
        if !valid_generation(generation) {
            return Ok(Stored::Lost);
        }
        let sealed = match load(
            &self.dir()?,
            generation,
            self.domain == crate::vault::DOMAIN,
        ) {
            Ok(Some(sealed)) => sealed,
            Ok(None) | Err(Fault::Invalid) => return Ok(Stored::Lost),
            Err(fault) => return Err(fault),
        };
        Ok(self
            .cipher
            .open(&aad(self.domain, id, scope, generation), &sealed)
            .map_or(Stored::Lost, Stored::Found))
    }

    /// Deletes the file of `generation`, if any.
    pub(crate) fn delete(&self, generation: &str) {
        if !valid_generation(generation) {
            return;
        }
        let dir = self.home.join(self.dir);
        if home::owner_only(&self.home).is_err() || home::owner_only(&dir).is_err() {
            return;
        }
        match fs::remove_file(dir.join(generation)) {
            Ok(()) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(_) => tracing::warn!(dir = self.dir, "a sealed file could not be deleted"),
        }
    }

    /// Deletes files whose generation is not in `referenced` and temporary
    /// files, once older than [`ORPHAN_AGE`] (younger ones may belong to a
    /// change in progress).
    pub(crate) fn sweep(&self, referenced: &HashSet<String>) {
        let dir = self.home.join(self.dir);
        if home::owner_only(&self.home).is_err() || home::owner_only(&dir).is_err() {
            return;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            return;
        };
        let now = SystemTime::now();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let orphan = name.starts_with(TEMP_PREFIX)
                || (valid_generation(name) && !referenced.contains(name));
            let old = entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .and_then(|modified| now.duration_since(modified).ok())
                .is_some_and(|age| age >= ORPHAN_AGE);
            if orphan && old && fs::remove_file(dir.join(name)).is_err() {
                tracing::warn!(
                    dir = self.dir,
                    "an orphaned sealed file could not be deleted"
                );
            }
        }
    }
}

/// Open relative to the private directory. No links and no waiting for a
/// writer if the file was replaced by a pipe. Earlier stores also support
/// restored regular files whose original permissions were not preserved.
fn load(dir: &Path, generation: &str, private: bool) -> Result<Option<Vec<u8>>, Fault> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let folder = rustix::fs::open(dir, flags | OFlags::DIRECTORY, Mode::empty())
        .map_err(|_| Fault::Unavailable)?;
    let file =
        match rustix::fs::openat(&folder, generation, flags | OFlags::NONBLOCK, Mode::empty()) {
            Ok(file) => File::from(file),
            Err(Errno::NOENT) => return Ok(None),
            Err(Errno::LOOP) => return Err(Fault::Invalid),
            Err(_) => return Err(Fault::Unavailable),
        };
    let meta = file.metadata().map_err(|_| Fault::Unavailable)?;
    if !meta.is_file()
        || meta.len() > MAX_FILE_BYTES
        || (private && (meta.mode() & 0o7777 != 0o600 || meta.nlink() != 1))
    {
        return Err(Fault::Invalid);
    }
    let mut sealed = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut sealed)
        .map_err(|_| Fault::Unavailable)?;
    Ok(Some(sealed))
}

/// Makes `sealed` the file of `generation` in `dir` by an atomic rename of a
/// synced private temporary file.
fn replace(dir: &Path, generation: &str, sealed: &[u8]) -> Result<(), Fault> {
    let mut file = tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .permissions(Permissions::from_mode(0o600))
        .tempfile_in(dir)
        .map_err(|_| Fault::Unavailable)?;
    file.write_all(sealed).map_err(|_| Fault::Unavailable)?;
    file.as_file().sync_all().map_err(|_| Fault::Unavailable)?;
    file.persist(dir.join(generation))
        .map_err(|_| Fault::Unavailable)?;
    File::open(dir)
        .and_then(|dir| dir.sync_all())
        .map_err(|_| Fault::Unavailable)
}

/// The associated data binding a sealed file to its kind (`domain`), ID,
/// scope (a grant's server URL), and generation; each field is
/// length-prefixed so no two inputs share it.
fn aad(domain: &[u8], id: &str, scope: &str, generation: &str) -> Vec<u8> {
    let mut aad =
        Vec::with_capacity(domain.len() + 3 * 8 + id.len() + scope.len() + generation.len());
    aad.extend_from_slice(domain);
    for field in [id, scope, generation] {
        let len = u64::try_from(field.len()).unwrap_or(u64::MAX);
        aad.extend_from_slice(&len.to_be_bytes());
        aad.extend_from_slice(field.as_bytes());
    }
    aad
}

/// AES-256-GCM with a random nonce per seal.
struct Cipher(RandomizedNonceKey);

impl Cipher {
    fn new(key: &[u8; 32]) -> Result<Self, Fault> {
        RandomizedNonceKey::new(&AES_256_GCM, key)
            .map(Self)
            .map_err(|_| Fault::Unavailable)
    }

    /// [`Cipher::encrypt`] of `value` as JSON, which only ever exists in one
    /// zeroized buffer of its exact size.
    fn seal(&self, aad: &[u8], value: &impl Serialize) -> Result<Vec<u8>, Fault> {
        let mut size = Count(0);
        serde_json::to_writer(&mut size, value).map_err(|_| Fault::Unavailable)?;
        let mut buffer = Zeroizing::new(Vec::with_capacity(size.0 + AES_256_GCM.tag_len()));
        serde_json::to_writer(&mut *buffer, value).map_err(|_| Fault::Unavailable)?;
        self.encrypt(aad, buffer)
    }

    /// `VERSION ‖ nonce ‖ ciphertext ‖ tag` of the plaintext in `buffer`,
    /// which needs spare capacity for the tag so that it is never moved.
    fn encrypt(&self, aad: &[u8], mut buffer: Zeroizing<Vec<u8>>) -> Result<Vec<u8>, Fault> {
        let nonce = self
            .0
            .seal_in_place_append_tag(Aad::from(aad), &mut *buffer)
            .map_err(|_| Fault::Unavailable)?;
        let nonce: &[u8; NONCE_LEN] = nonce.as_ref();
        let mut sealed = Vec::with_capacity(1 + NONCE_LEN + buffer.len());
        sealed.push(VERSION);
        sealed.extend_from_slice(nonce);
        sealed.extend_from_slice(&buffer);
        Ok(sealed)
    }

    /// The value [`Cipher::seal`] sealed with this key and `aad`;
    /// [`Fault::Invalid`] for anything else.
    fn open<T: DeserializeOwned>(&self, aad: &[u8], sealed: &[u8]) -> Result<T, Fault> {
        let plain = self.decrypt(VERSION, aad, sealed)?;
        serde_json::from_slice(&plain).map_err(|_| Fault::Invalid)
    }

    /// The plaintext of a file of format `version` sealed with this key and
    /// `aad`, with spare capacity for the tag; [`Fault::Invalid`] for
    /// anything else.
    fn decrypt(&self, version: u8, aad: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Fault> {
        let Some((&first, rest)) = sealed.split_first() else {
            return Err(Fault::Invalid);
        };
        if first != version || rest.len() < NONCE_LEN + AES_256_GCM.tag_len() {
            return Err(Fault::Invalid);
        }
        let (nonce, ciphertext) = rest.split_at(NONCE_LEN);
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| Fault::Invalid)?;
        let mut buffer = Zeroizing::new(ciphertext.to_vec());
        let len = self
            .0
            .open_in_place(nonce, Aad::from(aad), &mut buffer[..])
            .map_err(|_| Fault::Invalid)?
            .len();
        buffer.truncate(len);
        Ok(buffer)
    }
}

/// Counts the bytes written to it.
struct Count(usize);

impl Write for Count {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 += buf.len();
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs::DirBuilder;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};

    use serde_json::{Value, json};

    use super::*;

    const KEY: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
    const OTHER_KEY: &str = "ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100";
    const ID: &str = "0123456789abcdef0123456789abcdef";
    const URL: &str = "https://mcp.example.test/mcp";
    /// Generation of [`LEGACY`].
    const LEGACY_GENERATION: &str =
        "1111111111111111111111111111111111111111111111111111111111111111";
    /// A file of the earlier format for [`ID`], [`URL`], and
    /// [`LEGACY_GENERATION`], sealed directly under [`KEY`] by another
    /// AES-GCM implementation:
    /// `{"access_token":"access-abc","expires_at":1}`.
    const LEGACY: &str = "01a0a1a2a3a4a5a6a7a8a9aaab9d3a1d4e26ae71cc3d11e8b86214e2e452cd3a73\
                          f7c43141fd6c45a453891079a21f359adc7d32497da635b550b2677b46daf5e887\
                          cc380f16f23f1a";

    fn root(key: &str) -> [u8; 32] {
        let mut root = [0_u8; 32];
        hex::decode_to_slice(key, &mut root).expect("valid key");
        root
    }

    fn cipher(key: &str) -> Cipher {
        Cipher::new(&root(key)).expect("valid key")
    }

    fn vault(home: PathBuf) -> Vault {
        Vault::at(KEY, home, DIR, DOMAIN)
    }

    /// Puts [`LEGACY`] in `vault`, answering its path and bytes.
    fn plant_legacy(vault: &Vault) -> (PathBuf, Vec<u8>) {
        let path = vault.dir().expect("dir").join(LEGACY_GENERATION);
        let bytes = hex::decode(LEGACY).expect("hex");
        fs::write(&path, &bytes).expect("plant");
        (path, bytes)
    }

    fn aad(id: &str, url: &str, generation: &str) -> Vec<u8> {
        super::aad(DOMAIN, id, url, generation)
    }

    fn generation() -> String {
        new_generation().expect("random")
    }

    fn secret() -> Value {
        json!({"access_token": "access-abc", "refresh_token": "refresh-xyz", "expires_at": 1})
    }

    #[test]
    fn a_legacy_file_is_resealed_once_with_its_contents() {
        let home = tempfile::tempdir().expect("temp dir");
        let vault = vault(home.path().join("ai"));
        let (path, legacy) = plant_legacy(&vault);
        // Only the migration opens the earlier format.
        assert!(matches!(
            vault.read::<Value>(ID, URL, LEGACY_GENERATION),
            Ok(Stored::Lost)
        ));

        vault
            .migrate(ID, URL, LEGACY_GENERATION, &root(KEY))
            .expect("migrate");
        let resealed = fs::read(&path).expect("read");
        assert_eq!(resealed[0], VERSION);
        assert_ne!(resealed[1..=NONCE_LEN], legacy[1..=NONCE_LEN]);
        assert_eq!(fs::metadata(&path).expect("file").mode() & 0o777, 0o600);
        let dir = path.parent().expect("dir");
        assert_eq!(fs::read_dir(dir).expect("list").count(), 1, "temp file");
        assert!(matches!(
            vault.read::<Value>(ID, URL, LEGACY_GENERATION),
            Ok(Stored::Found(value))
                if value == json!({"access_token": "access-abc", "expires_at": 1})
        ));

        // A restart finds nothing left to do.
        vault
            .migrate(ID, URL, LEGACY_GENERATION, &root(KEY))
            .expect("migrate again");
        assert_eq!(fs::read(&path).expect("read"), resealed);
    }

    #[test]
    fn migrating_refuses_a_wrong_key_and_leaves_the_file() {
        let home = tempfile::tempdir().expect("temp dir");
        let vault = vault(home.path().join("ai"));
        let other = Vault::at(OTHER_KEY, home.path().join("ai"), DIR, DOMAIN);
        let (path, legacy) = plant_legacy(&vault);
        assert_eq!(
            other.migrate(ID, URL, LEGACY_GENERATION, &root(OTHER_KEY)),
            Err(Fault::Invalid)
        );
        assert_eq!(fs::read(&path).expect("read"), legacy);

        // Also once the file is current.
        vault
            .migrate(ID, URL, LEGACY_GENERATION, &root(KEY))
            .expect("migrate");
        let resealed = fs::read(&path).expect("read");
        assert_eq!(
            other.migrate(ID, URL, LEGACY_GENERATION, &root(OTHER_KEY)),
            Err(Fault::Invalid)
        );
        assert_eq!(fs::read(&path).expect("read"), resealed);
    }

    #[test]
    fn migrating_refuses_damaged_and_foreign_files() {
        let home = tempfile::tempdir().expect("temp dir");
        let vault = vault(home.path().join("ai"));
        let (path, legacy) = plant_legacy(&vault);
        let migrate = |id, url| vault.migrate(id, url, LEGACY_GENERATION, &root(KEY));
        assert_eq!(
            migrate("1123456789abcdef0123456789abcdef", URL),
            Err(Fault::Invalid)
        );
        assert_eq!(
            migrate(ID, "https://mcp.example.test/other"),
            Err(Fault::Invalid)
        );
        assert_eq!(fs::read(&path).expect("read"), legacy);

        migrate(ID, URL).expect("migrate");
        let current = fs::read(&path).expect("read");
        let mut damaged = vec![Vec::new(), vec![LEGACY_VERSION], vec![VERSION]];
        for bytes in [&legacy, &current] {
            for index in [0, 1, 1 + NONCE_LEN, bytes.len() - 1] {
                // 0x03 turns either version byte into the other.
                let mut changed = bytes.clone();
                changed[index] ^= 0x03;
                damaged.push(changed);
            }
            damaged.push(bytes[..bytes.len() - 1].to_vec());
        }
        for bytes in damaged {
            fs::write(&path, &bytes).expect("damage");
            assert_eq!(migrate(ID, URL), Err(Fault::Invalid), "{bytes:02x?}");
            assert_eq!(fs::read(&path).expect("read"), bytes);
        }
    }

    #[test]
    fn migrating_leaves_a_missing_file_missing() {
        let home = tempfile::tempdir().expect("temp dir");
        let vault = vault(home.path().join("ai"));
        assert_eq!(
            vault.migrate(ID, URL, LEGACY_GENERATION, &root(KEY)),
            Ok(())
        );
        assert!(matches!(
            vault.read::<Value>(ID, URL, LEGACY_GENERATION),
            Ok(Stored::Lost)
        ));
    }

    #[test]
    fn each_kind_has_its_own_key() {
        let grants = vault(PathBuf::from("/unused"));
        let keys = Vault::at(
            KEY,
            PathBuf::from("/unused"),
            crate::integrations::vault::DIR,
            crate::integrations::vault::DOMAIN,
        );
        // Even with the same associated data, and never the secret key itself.
        let aad = aad(ID, URL, &generation());
        let sealed = grants.cipher.seal(&aad, &secret()).expect("seal");
        assert!(grants.cipher.open::<Value>(&aad, &sealed).is_ok());
        assert!(keys.cipher.open::<Value>(&aad, &sealed).is_err());
        assert!(cipher(KEY).open::<Value>(&aad, &sealed).is_err());
    }

    #[test]
    fn seal_round_trips_with_a_fresh_nonce_each_time() {
        let cipher = cipher(KEY);
        let aad = aad(ID, URL, &generation());
        let first = cipher.seal(&aad, &secret()).expect("seal");
        let second = cipher.seal(&aad, &secret()).expect("seal");
        assert_eq!(first[0], VERSION);
        assert_ne!(first[1..=NONCE_LEN], second[1..=NONCE_LEN]);
        assert_ne!(first, second);
        let plain = serde_json::to_vec(&secret()).expect("json");
        assert_eq!(
            first.len(),
            1 + NONCE_LEN + plain.len() + AES_256_GCM.tag_len()
        );
        assert!(
            !first
                .windows(b"access-abc".len())
                .any(|w| w == b"access-abc"),
            "plaintext leaked"
        );
        for sealed in [first, second] {
            let value: Value = cipher.open(&aad, &sealed).expect("open");
            assert_eq!(value, secret());
        }
    }

    #[test]
    fn opening_needs_the_same_key_server_url_and_generation() {
        let cipher = cipher(KEY);
        let generation = generation();
        let sealed = cipher
            .seal(&aad(ID, URL, &generation), &secret())
            .expect("seal");
        let other = new_generation().expect("random");
        for wrong in [
            aad("1123456789abcdef0123456789abcdef", URL, &generation),
            aad(ID, "https://mcp.example.test/mcp/", &generation),
            aad(ID, URL, &other),
            // The same bytes split differently between fields.
            aad(
                &format!("{ID}h"),
                "ttps://mcp.example.test/mcp",
                &generation,
            ),
        ] {
            assert!(cipher.open::<Value>(&wrong, &sealed).is_err());
        }
        assert!(
            Cipher::new(&root(OTHER_KEY))
                .expect("key")
                .open::<Value>(&aad(ID, URL, &generation), &sealed)
                .is_err()
        );
    }

    #[test]
    fn any_corrupted_or_truncated_file_fails_closed() {
        let cipher = cipher(KEY);
        let aad = aad(ID, URL, &generation());
        let sealed = cipher.seal(&aad, &secret()).expect("seal");
        for index in 0..sealed.len() {
            for flip in [0x01, 0x80] {
                let mut damaged = sealed.clone();
                damaged[index] ^= flip;
                assert!(
                    cipher.open::<Value>(&aad, &damaged).is_err(),
                    "byte {index}"
                );
            }
        }
        for len in 0..sealed.len() {
            assert!(
                cipher.open::<Value>(&aad, &sealed[..len]).is_err(),
                "len {len}"
            );
        }
        let mut longer = sealed.clone();
        longer.push(0);
        assert!(cipher.open::<Value>(&aad, &longer).is_err());
        // A valid seal of something that is not the expected type.
        let text = cipher.seal(&aad, &"not a grant").expect("seal");
        assert!(cipher.open::<Vec<u8>>(&aad, &text).is_err());
    }

    #[test]
    fn vault_files_are_private_atomic_and_bound() {
        let home = tempfile::tempdir().expect("temp dir");
        let vault = vault(home.path().join("ai"));
        let generation = generation();
        vault.write(ID, URL, &generation, &secret()).expect("write");
        let dir = home.path().join("ai").join(DIR);
        let path = dir.join(&generation);
        assert_eq!(
            fs::metadata(home.path().join("ai")).expect("root").mode() & 0o777,
            0o700
        );
        assert_eq!(fs::metadata(&dir).expect("dir").mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&path).expect("file").mode() & 0o777, 0o600);
        assert_eq!(
            fs::read_dir(&dir).expect("list").count(),
            1,
            "temp file left"
        );

        let replaced = json!({"access_token": "access-new"});
        vault
            .write(ID, URL, &generation, &replaced)
            .expect("rewrite");
        assert!(matches!(
            vault.read::<Value>(ID, URL, &generation),
            Ok(Stored::Found(value)) if value == replaced
        ));
        assert_eq!(fs::read_dir(&dir).expect("list").count(), 1);

        assert!(matches!(
            vault.read::<Value>(ID, "https://mcp.example.test/other", &generation),
            Ok(Stored::Lost)
        ));
        let mut bytes = fs::read(&path).expect("read");
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        fs::write(&path, &bytes).expect("corrupt");
        assert!(matches!(
            vault.read::<Value>(ID, URL, &generation),
            Ok(Stored::Lost)
        ));

        vault.delete(&generation);
        assert!(!path.exists());
        assert!(matches!(
            vault.read::<Value>(ID, URL, &generation),
            Ok(Stored::Lost)
        ));
    }

    #[test]
    fn generations_never_escape_the_directory() {
        let home = tempfile::tempdir().expect("temp dir");
        let vault = vault(home.path().to_path_buf());
        for bad in [
            "../x".to_owned(),
            String::new(),
            "A".repeat(64),
            "0".repeat(63),
            format!("{}/", "0".repeat(63)),
        ] {
            assert!(vault.write(ID, URL, &bad, &secret()).is_err(), "{bad:?}");
            assert!(matches!(
                vault.read::<Value>(ID, URL, &bad),
                Ok(Stored::Lost)
            ));
        }
        assert!(valid_generation(&generation()));
    }

    #[test]
    fn a_shared_grant_directory_is_refused() {
        let home = tempfile::tempdir().expect("temp dir");
        let vault = vault(home.path().to_path_buf());
        fs::set_permissions(home.path(), Permissions::from_mode(0o700)).expect("chmod");
        DirBuilder::new()
            .mode(0o755)
            .create(home.path().join(DIR))
            .expect("dir");
        fs::set_permissions(home.path().join(DIR), Permissions::from_mode(0o755)).expect("chmod");
        assert!(vault.write(ID, URL, &generation(), &secret()).is_err());
    }
}
