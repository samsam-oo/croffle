//! Where the API keys of provider profiles live, sealed with a key derived
//! from the engine's secret key.
//!
//! A profile's key is one file `<AI home>/integrations/<generation>`, never
//! a PostgreSQL value, in the format and with the permissions of
//! [`store`](crate::mcp::oauth::store), under a sealing key that
//! [`secrets`](crate::secrets) derives for this purpose only. Its associated
//! data starts with a domain of its own and names the profile's ID,
//! provider, and generation, so a file opens only for the profile and
//! generation it was written for, and never as an OAuth grant.
//!
//! What is sealed as the key of a personal profile is the key with the
//! scope it was checked for, as [`provider`](super::provider) encodes them.
//!
//! A new or replaced key goes under a fresh generation: [`write()`] comes
//! before the transaction that names the generation in
//! `croffle.integration_profiles`, [`discard`] after it ended. A file left
//! by a crash in between is removed by [`sweep`].

use std::collections::HashSet;
use std::sync::OnceLock;

use sqlx::PgPool;
use zeroize::Zeroizing;

use super::Profile;
use crate::Fault;
use crate::mcp::oauth::store::{Stored, Vault};

/// Directory of the key files inside the AI home; never a profile name of
/// an AI account (32 hex digits).
pub(crate) const DIR: &str = "integrations";
/// Leads the associated data of every sealed key and names the sealing key.
pub(crate) const DOMAIN: &[u8] = b"croffle.integrations.key.v1";

/// Whether keys can be stored and read: the engine's keys are set up and it
/// has a usable AI home.
pub(crate) fn enabled() -> bool {
    vault().is_some()
}

/// Seals `key` as the key of `profile` at its generation, which must be
/// fresh: 64 lowercase hex digits no other key was written under.
/// [`Fault::Unavailable`] without a sealing key or on a storage error.
pub(crate) fn write(profile: &Profile, key: &str) -> Result<(), Fault> {
    seal(vault().ok_or(Fault::Unavailable)?, profile, key)
}

/// The key of `profile` at its generation. [`Fault::Unavailable`] whenever
/// it cannot be read, also when its file is missing or does not open: that
/// says nothing about the profile's accounts, so none may be marked for
/// reconnecting because of it.
pub(crate) fn read(profile: &Profile) -> Result<Zeroizing<String>, Fault> {
    open(vault().ok_or(Fault::Unavailable)?, profile)
}

/// Deletes the key file of `generation` unless a profile names it, after the
/// transaction that added, replaced, or removed it ended, however it ended.
/// Best effort: a file it cannot decide on is kept for [`sweep`].
pub(crate) async fn discard(pool: &PgPool, generation: &str) {
    let Some(vault) = vault() else {
        return;
    };
    let referenced: Result<bool, sqlx::Error> = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.integration_profiles WHERE generation = $1)",
    )
    .bind(generation)
    .fetch_one(pool)
    .await;
    if let Ok(false) = referenced {
        vault.delete(generation);
    }
}

/// Deletes key files no profile names once they are too old to belong to a
/// change in progress. Best effort: nothing is deleted when the profiles
/// cannot be read.
pub(crate) async fn sweep(pool: &PgPool) {
    let Some(vault) = vault() else {
        return;
    };
    let referenced: Result<Vec<String>, sqlx::Error> =
        sqlx::query_scalar("SELECT generation FROM croffle.integration_profiles")
            .fetch_all(pool)
            .await;
    if let Ok(referenced) = referenced {
        vault.sweep(&HashSet::from_iter(referenced));
    }
}

/// The vault of the key files, set up once per process; its absence before
/// the engine's keys are set up is not remembered.
fn vault() -> Option<&'static Vault> {
    static VAULT: OnceLock<Vault> = OnceLock::new();
    if let Some(vault) = VAULT.get() {
        return Some(vault);
    }
    let vault = Vault::from_env(DIR, DOMAIN)?;
    Some(VAULT.get_or_init(|| vault))
}

fn seal(vault: &Vault, profile: &Profile, key: &str) -> Result<(), Fault> {
    vault.write(&profile.id, &profile.provider, &profile.generation, &key)
}

fn open(vault: &Vault, profile: &Profile) -> Result<Zeroizing<String>, Fault> {
    match vault.read(&profile.id, &profile.provider, &profile.generation)? {
        Stored::Found(key) => Ok(Zeroizing::new(key)),
        Stored::Lost => Err(Fault::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::mcp::oauth::store;

    const SEALING: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
    const OTHER_SEALING: &str = "ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100";
    const KEY: &str = "not-a-real-project-key";

    fn vault(sealing: &str, home: &Path) -> Vault {
        Vault::at(sealing, home.join("ai"), DIR, DOMAIN)
    }

    fn profile(id: char, generation: char) -> Profile {
        Profile {
            id: id.to_string().repeat(32),
            name: "Home".to_owned(),
            provider: "composio".to_owned(),
            generation: generation.to_string().repeat(64),
            user_id: "user".to_owned(),
        }
    }

    #[test]
    fn a_key_opens_only_for_its_profile_generation_and_sealing_key() {
        let home = tempfile::tempdir().expect("temp dir");
        let keys = vault(SEALING, home.path());
        let owner = profile('a', '1');
        seal(&keys, &owner, KEY).expect("write");

        let renamed = Profile {
            name: "Work".to_owned(),
            ..owner.clone()
        };
        assert_eq!(open(&keys, &renamed).expect("read").as_str(), KEY);

        let dir = home.path().join("ai").join(DIR);
        let path = dir.join(&owner.generation);
        let meta = fs::metadata(&path).expect("file");
        assert_eq!(meta.mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&dir).expect("dir").mode() & 0o777, 0o700);
        let sealed = fs::read(&path).expect("sealed");
        assert!(
            !sealed.windows(KEY.len()).any(|w| w == KEY.as_bytes()),
            "plaintext on disk"
        );

        // The same file presented as another profile's or generation's.
        let (stranger, replaced) = (profile('b', '1'), profile('a', '2'));
        fs::copy(&path, dir.join(&replaced.generation)).expect("copy");
        for other in [&stranger, &replaced] {
            assert_eq!(open(&keys, other), Err(Fault::Unavailable));
        }
        let rekeyed = vault(OTHER_SEALING, home.path());
        assert_eq!(open(&rekeyed, &owner), Err(Fault::Unavailable));
        // A wrong sealing key leaves the file for the right one.
        assert_eq!(open(&keys, &owner).expect("read").as_str(), KEY);
    }

    #[test]
    fn a_legacy_key_is_resealed_only_as_a_provider_key() {
        // `KEY` as JSON for the profile below in the earlier format, sealed
        // directly under `SEALING` by another AES-GCM implementation.
        let legacy = hex::decode(
            "01b0b1b2b3b4b5b6b7b8b9babbbb3b35dfc1ac962d2299fb8fbd2fe7a8e15f3dff7e4bf6\
             17835b6984f6323f713a72419667c5e2e8",
        )
        .expect("hex");
        let mut root = [0_u8; 32];
        hex::decode_to_slice(SEALING, &mut root).expect("root");
        let home = tempfile::tempdir().expect("temp dir");
        let keys = vault(SEALING, home.path());
        let owner = profile('a', '1');
        seal(&keys, &owner, "placeholder").expect("write");
        let path = home.path().join("ai").join(DIR).join(&owner.generation);
        fs::write(&path, &legacy).expect("plant");
        assert_eq!(open(&keys, &owner), Err(Fault::Unavailable));

        // Neither format migrates as a grant, even in the same directory.
        let grants = Vault::at(SEALING, home.path().join("ai"), DIR, store::DOMAIN);
        let migrate =
            |vault: &Vault| vault.migrate(&owner.id, &owner.provider, &owner.generation, &root);
        assert_eq!(migrate(&grants), Err(Fault::Invalid));
        assert_eq!(fs::read(&path).expect("read"), legacy);

        migrate(&keys).expect("migrate");
        assert_eq!(open(&keys, &owner).expect("read").as_str(), KEY);
        assert_eq!(migrate(&grants), Err(Fault::Invalid));
        assert_eq!(open(&keys, &owner).expect("read").as_str(), KEY);
    }

    #[test]
    fn replacing_a_key_keeps_the_old_one_until_it_is_deleted() {
        let home = tempfile::tempdir().expect("temp dir");
        let keys = vault(SEALING, home.path());
        let (old, new) = (profile('a', '1'), profile('a', '2'));
        seal(&keys, &old, "old-key").expect("write");
        seal(&keys, &new, "new-key").expect("write");
        assert_eq!(open(&keys, &old).expect("read").as_str(), "old-key");
        keys.delete(&old.generation);
        assert_eq!(open(&keys, &old), Err(Fault::Unavailable));
        assert_eq!(open(&keys, &new).expect("read").as_str(), "new-key");
    }

    #[test]
    fn keys_and_grants_never_open_as_each_other() {
        let home = tempfile::tempdir().expect("temp dir");
        let keys = vault(SEALING, home.path());
        let owner = profile('a', '1');
        seal(&keys, &owner, KEY).expect("write");
        // Same directory and secret key, only the domain differs.
        let grants = Vault::at(SEALING, home.path().join("ai"), DIR, store::DOMAIN);
        assert_eq!(open(&grants, &owner), Err(Fault::Unavailable));
        seal(&grants, &owner, KEY).expect("write");
        assert_eq!(open(&keys, &owner), Err(Fault::Unavailable));
    }

    #[test]
    fn a_sweep_removes_only_old_unreferenced_keys() {
        let home = tempfile::tempdir().expect("temp dir");
        let keys = vault(SEALING, home.path());
        let [used, orphan, fresh] = ['1', '2', '3'].map(|generation| profile('a', generation));
        for profile in [&used, &orphan, &fresh] {
            seal(&keys, profile, KEY).expect("write");
        }
        let dir = home.path().join("ai").join(DIR);
        let old = SystemTime::now() - Duration::from_secs(24 * 60 * 60);
        for profile in [&used, &orphan] {
            File::open(dir.join(&profile.generation))
                .and_then(|file| file.set_modified(old))
                .expect("age");
        }
        keys.sweep(&HashSet::from([used.generation.clone()]));
        assert!(open(&keys, &used).is_ok());
        assert_eq!(open(&keys, &orphan), Err(Fault::Unavailable));
        assert!(open(&keys, &fresh).is_ok(), "a change in progress");
    }
}
