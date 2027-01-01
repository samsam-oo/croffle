//! The engine's one secret key and the keys derived from it.
//!
//! The root key is 32 random bytes written as 64 hex digits. It is
//! [`KEY_VAR`] when that is set and not empty, and is then never written
//! anywhere. Otherwise it is the file `<AI home>.secrets/engine.key`: beside
//! the AI home (`home::root_from`), never inside it, so a copy of the sealed
//! files alone opens nothing. Links in the path of their common parent are
//! resolved first, and neither the AI home, the directory, nor the file may
//! be a link itself. The directory is `0700` and the file `0600` with
//! exactly the 64 digits. The first start generates it, unless the
//! database already names sealed files: those need the key they were sealed
//! with, so a new one would only hide that it is missing.
//!
//! The root key itself seals nothing. Each purpose gets its own key by
//! HKDF-SHA256 over the domain that also leads the associated data of its
//! sealed files. [`initialize`] first lets `migration` bring sealed files
//! of earlier versions up to date, then publishes the derived keys for the
//! life of the process and forgets the root key.
//!
//! Everything here fails closed. A problem is logged with the next step to
//! take, never with a value or a path.

use std::ffi::OsString;
use std::fs::{self, DirBuilder, File, Metadata, Permissions};
use std::io::{self, ErrorKind, Read as _, Write as _};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::db::PgPool;
use aws_lc_rs::hkdf::{HKDF_SHA256, Salt};
use rustix::fs::{Mode, OFlags};
use tokio::sync::OnceCell;
use zeroize::Zeroizing;

use crate::nodes::browser::proxy;
use crate::{Fault, home, integrations, mcp, vault};

mod migration;

/// Name of the variable holding the root key: 64 hex digits (32 bytes).
/// Unset or empty, the engine keeps a generated one.
pub const KEY_VAR: &str = "CROFFLE_SECRET_KEY";

/// Appended to the name of the AI home to name the key's directory.
const DIR_SUFFIX: &str = ".secrets";
const FILE: &str = "engine.key";
/// Prefix of a key file being written.
const TEMP_PREFIX: &str = ".tmp-";
const KEY_BYTES: usize = 32;
const KEY_DIGITS: usize = KEY_BYTES * 2;
/// Separates these keys from any other use of the same root key.
const SALT: &[u8] = b"croffle.engine.secrets.v2";
/// The domain of the secrets of channel connections.
pub const CHANNEL_DOMAIN: &[u8] = b"croffle.channels.secrets.v1";
/// The domain of the push tokens of devices.
pub const NOTIFICATION_DOMAIN: &[u8] = b"croffle.notifications.token.v1";
/// The Web Push signing identity, separate from the sealing key.
pub const VAPID_DOMAIN: &[u8] = b"croffle.notifications.vapid.v1";
/// The domain from which guest engines derive room credentials.
pub const PEOPLE_DOMAIN: &[u8] = b"croffle.people.guest.v1";
/// Member workspaces have their own root under the immutable account ID.
const MEMBERS_DOMAIN: &[u8] = b"croffle.local.workspaces.v1";
/// A purpose separate from the original Vault's file encryption key.
pub(crate) const VAULT_ROTATION: &[u8] = b"croffle.vault.rotation.v1";
/// Directory of the sealed secrets of channel connections inside the AI home;
/// never a profile name of an AI account (32 hex digits).
pub const CHANNEL_DIR: &str = "channels";
/// Directory of the push tokens inside the AI home, likewise.
pub const NOTIFICATION_DIR: &str = "notifications";
/// The domain of every purpose that has a key.
const DOMAINS: [&[u8]; 10] = [
    mcp::oauth::store::DOMAIN,
    integrations::vault::DOMAIN,
    CHANNEL_DOMAIN,
    NOTIFICATION_DOMAIN,
    VAPID_DOMAIN,
    PEOPLE_DOMAIN,
    MEMBERS_DOMAIN,
    vault::DOMAIN,
    VAULT_ROTATION,
    proxy::DOMAIN,
];

type Key = Zeroizing<[u8; KEY_BYTES]>;

struct Keys {
    home: PathBuf,
    derived: [Key; DOMAINS.len()],
}

static KEYS: OnceCell<Keys> = OnceCell::const_new();

/// Loads or generates the root key, re-seals files of earlier versions, and
/// publishes the derived keys. Call it after the database migrations and
/// before serving. Once it succeeded, later calls do nothing; after an error
/// no key is available. The cause of an error is logged here.
pub async fn initialize(pool: &PgPool) -> Result<(), Fault> {
    KEYS.get_or_try_init(|| async {
        let home = home::root_from(|name| std::env::var_os(name))?;
        let root = load(std::env::var_os(KEY_VAR), &home, sealed(pool)).await?;
        if let Err(fault) = migration::migrate(pool, &root, &home).await {
            tracing::error!(
                config.variable = KEY_VAR,
                secrets.fault = fault.code(),
                next = "use the key this data was encrypted with: after an upgrade, set \
                        CROFFLE_SECRET_KEY to the exact old value of CROFFLE_MCP_OAUTH_KEY; if \
                        the key is right, check the database and the AI home, then retry",
                "encrypted data does not open with the secret key or cannot be updated"
            );
            return Err(fault);
        }
        let [
            grants,
            integrations,
            channels,
            notifications,
            vapid,
            people,
            members,
            vault,
            rotation,
            proxies,
        ] = DOMAINS;
        Ok(Keys {
            home,
            derived: [
                derive(&root, grants)?,
                derive(&root, integrations)?,
                derive(&root, channels)?,
                derive(&root, notifications)?,
                derive(&root, vapid)?,
                derive(&root, people)?,
                derive(&root, members)?,
                derive(&root, vault)?,
                derive(&root, rotation)?,
                derive(&root, proxies)?,
            ],
        })
    })
    .await?;
    Ok(())
}

/// The key of the purpose `domain`; `None` until [`initialize`] succeeded.
pub fn key(domain: &[u8]) -> Option<&'static [u8; KEY_BYTES]> {
    let index = DOMAINS.iter().position(|known| *known == domain)?;
    KEYS.get().map(|keys| &*keys.derived[index])
}

pub fn home() -> Option<&'static Path> {
    KEYS.get().map(|keys| keys.home.as_path())
}

/// Only the server-selected workspace supplies the account ID. The original
/// workspace never changes paths or keys, including after ownership transfer.
pub fn member_root(id: &str) -> Result<Key, Fault> {
    derive(
        key(MEMBERS_DOMAIN).ok_or(Fault::Unavailable)?,
        id.as_bytes(),
    )
}

/// Validate each member workspace's sealed files before the workspace
/// starts. In-process test states without engine keys cannot use vaults.
pub async fn check_member(pool: &PgPool) -> Result<(), Fault> {
    let Some(home) = home() else {
        return Ok(());
    };
    let id = crate::accounts::member_id(pool).ok_or(Fault::Invalid)?;
    let root = member_root(&id)?;
    migration::migrate(pool, &root, &home::member_home(home, &id)?).await
}

/// The key of the purpose `domain` under `root`.
pub fn derive(root: &[u8; KEY_BYTES], domain: &[u8]) -> Result<Key, Fault> {
    let mut key = Key::default();
    Salt::new(HKDF_SHA256, SALT)
        .extract(root)
        .expand(&[domain], HKDF_SHA256)
        .and_then(|okm| okm.fill(&mut key[..]))
        .map_err(|_| Fault::Unavailable)?;
    Ok(key)
}

/// Why there is no root key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Problem {
    /// [`KEY_VAR`] is malformed.
    Configured,
    /// The key file does not hold a key.
    Stored,
    /// The database names sealed files, but there is no key.
    Missing,
    /// The key file or its directory cannot be used or is not private.
    Storage,
}

impl Problem {
    /// Logs the problem with what to do about it.
    fn report(self) -> Fault {
        let (error, next, fault) = match self {
            Self::Configured => (
                "CROFFLE_SECRET_KEY is not 64 hex digits",
                "set it to exactly 64 hex digits, for example from `openssl rand -hex 32`; if \
                 encrypted data is already stored, it must be the key of that data",
                Fault::Invalid,
            ),
            Self::Stored => (
                "the stored secret key is damaged",
                "restore engine.key in the directory named like the AI home plus `.secrets` \
                 from a backup, or set CROFFLE_SECRET_KEY to the same key",
                Fault::Invalid,
            ),
            Self::Missing => (
                "encrypted data is stored, but its secret key is missing",
                "after an upgrade, rename CROFFLE_MCP_OAUTH_KEY to CROFFLE_SECRET_KEY and keep \
                 its exact value; otherwise restore engine.key in the directory named like the \
                 AI home plus `.secrets`; do not generate a new key",
                Fault::Invalid,
            ),
            Self::Storage => (
                "the secret key cannot be stored or read safely",
                "the AI home must not be a symbolic link; the directory beside it with the same \
                 name plus `.secrets` must be a real, writable directory of the engine's user \
                 with mode 0700, and engine.key in it a regular file with mode 0600; or set \
                 CROFFLE_SECRET_KEY",
                Fault::Unavailable,
            ),
        };
        tracing::error!(
            config.variable = KEY_VAR,
            error,
            next,
            "no usable secret key"
        );
        fault
    }
}

/// The root key: `value` if configured, else the one stored beside `home`,
/// else, unless `sealed` finds sealed files, a new one stored there.
async fn load(
    value: Option<OsString>,
    home: &Path,
    sealed: impl Future<Output = Result<bool, Fault>>,
) -> Result<Key, Fault> {
    if let Some(root) = configured(value).map_err(Problem::report)? {
        return Ok(root);
    }
    // Asked before the key file is looked for: an engine starting at the
    // same time stores its key before it seals anything, so files found
    // here without a key really have none.
    let sealed = sealed.await?;
    stored(home, sealed).map_err(Problem::report)
}

/// The presence of another workspace precludes generating a replacement
/// key: its sealed files belong to a separate workspace.
async fn sealed(pool: &PgPool) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.mcp_oauth_grants) \
         OR EXISTS (SELECT 1 FROM croffle.integration_profiles) \
         OR EXISTS (SELECT 1 FROM croffle.channel_connections) \
         OR EXISTS (SELECT 1 FROM croffle.notifications) \
         OR EXISTS (SELECT 1 FROM croffle.vault_entries) \
         OR EXISTS (SELECT 1 FROM croffle.bot_records \
             WHERE browser_proxy_generation IS NOT NULL) \
         OR EXISTS (SELECT 1 FROM croffle.users WHERE NOT is_primary)",
    )
    .fetch_one(pool)
    .await?)
}

/// The key of a [`KEY_VAR`] value; Compose passes an unset one as empty.
fn configured(value: Option<OsString>) -> Result<Option<Key>, Problem> {
    let value = Zeroizing::new(value.map(OsString::into_vec).unwrap_or_default());
    if value.is_empty() {
        return Ok(None);
    }
    parse(&value).map(Some).ok_or(Problem::Configured)
}

/// A key of exactly 64 hex digits.
fn parse(text: &[u8]) -> Option<Key> {
    let mut key = Key::default();
    // Refuses any other length too.
    hex::decode_to_slice(text, &mut key[..]).ok()?;
    Some(key)
}

/// The directory of the key file, the sibling of the AI home `home`, with
/// the links of their parent's path resolved; `None` without that parent.
/// An AI home that is a link is refused: it could lead to a directory that
/// contains the sibling.
fn directory(home: &Path) -> Result<Option<PathBuf>, Problem> {
    let (Some(parent), Some(name)) = (home.parent(), home.file_name()) else {
        return Err(Problem::Storage);
    };
    let parent = match parent.canonicalize() {
        Ok(parent) => parent,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Problem::Storage),
    };
    if metadata(&parent.join(name))?.is_some_and(|home| !home.is_dir()) {
        return Err(Problem::Storage);
    }
    let mut name = name.to_owned();
    name.push(DIR_SUFFIX);
    Ok(Some(parent.join(name)))
}

/// The key stored beside `home`, or a new one unless `sealed` files need the
/// missing one.
fn stored(home: &Path, sealed: bool) -> Result<Key, Problem> {
    if let Some(dir) = directory(home)?
        && let Some(root) = read(&dir)?
    {
        return Ok(root);
    }
    if sealed {
        return Err(Problem::Missing);
    }
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(home.parent().ok_or(Problem::Storage)?)
        .map_err(|_| Problem::Storage)?;
    create(&directory(home)?.ok_or(Problem::Storage)?)
}

/// The key stored in `dir`; `None` when the directory or file is missing.
fn read(dir: &Path) -> Result<Option<Key>, Problem> {
    if metadata(dir)?.is_none() {
        return Ok(None);
    }
    home::owner_only(dir).map_err(|_| Problem::Storage)?;
    let path = dir.join(FILE);
    let Some(named) = metadata(&path)? else {
        return Ok(None);
    };
    // Checked before opening, which would follow a link or wait on a pipe.
    if !private_file(&named) {
        return Err(Problem::Storage);
    }
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let mut file =
        File::from(rustix::fs::open(&path, flags, Mode::empty()).map_err(|_| Problem::Storage)?);
    let opened = file.metadata().map_err(|_| Problem::Storage)?;
    if !private_file(&opened) || (opened.dev(), opened.ino()) != (named.dev(), named.ino()) {
        return Err(Problem::Storage);
    }
    if opened.len() != KEY_DIGITS as u64 {
        return Err(Problem::Stored);
    }
    let mut text = Zeroizing::new([0_u8; KEY_DIGITS]);
    file.read_exact(&mut text[..])
        .map_err(|_| Problem::Storage)?;
    parse(&text[..]).map(Some).ok_or(Problem::Stored)
}

/// Stores a new key in `dir` and returns the key that is there afterwards:
/// of engines starting at the same time one stores its key and all use it.
/// The key is on disk before this returns, so nothing is ever sealed with
/// one that a crash could lose.
fn create(dir: &Path) -> Result<Key, Problem> {
    let parent = dir.parent().ok_or(Problem::Storage)?;
    home::private_dir(dir).map_err(|_| Problem::Storage)?;
    let created = write(dir).map_err(|_| Problem::Storage)?;
    sync(dir).map_err(|_| Problem::Storage)?;
    match sync(parent) {
        Ok(()) => {}
        // A parent the engine may only pass through already held `dir`.
        Err(err) if err.kind() == ErrorKind::PermissionDenied => {}
        Err(_) => return Err(Problem::Storage),
    }
    let root = read(dir)?.ok_or(Problem::Storage)?;
    if created {
        tracing::info!("generated the secret key; back it up apart from AI data");
    }
    Ok(root)
}

/// Writes a new random key file, complete and synced before it gets its
/// name; `false` when another one was there first, which is kept.
fn write(dir: &Path) -> io::Result<bool> {
    let mut root = Key::default();
    getrandom::fill(&mut root[..]).map_err(|_| io::Error::from(ErrorKind::Other))?;
    let mut text = Zeroizing::new([0_u8; KEY_DIGITS]);
    hex::encode_to_slice(&root[..], &mut text[..]).map_err(io::Error::other)?;
    let mut file = tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .permissions(Permissions::from_mode(0o600))
        .tempfile_in(dir)?;
    file.write_all(&text[..])?;
    file.as_file().sync_all()?;
    match file.persist_noclobber(dir.join(FILE)) {
        Ok(_) => Ok(true),
        Err(err) if err.error.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(err.error),
    }
}

fn sync(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

/// The metadata of `path` itself, not of a link's target.
fn metadata(path: &Path) -> Result<Option<Metadata>, Problem> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Problem::Storage),
    }
}

fn private_file(meta: &Metadata) -> bool {
    meta.is_file() && meta.mode() & 0o7777 == 0o600
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::sync::Barrier;

    use tempfile::TempDir;

    use super::*;

    const KEY: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

    fn root() -> Key {
        Zeroizing::new(std::array::from_fn(|index| {
            u8::try_from(index).expect("small")
        }))
    }

    /// A private place for an AI home, and its key directory (not created).
    fn place() -> (TempDir, PathBuf, PathBuf) {
        let place = tempfile::tempdir().expect("temp dir");
        let home = place.path().join("ai");
        let dir = beside(&home);
        (place, home, dir)
    }

    fn beside(home: &Path) -> PathBuf {
        directory(home).expect("usable").expect("parent")
    }

    fn mode(path: &Path) -> u32 {
        fs::symlink_metadata(path).expect("metadata").mode() & 0o7777
    }

    /// Stores `text` as the key file with `mode`.
    fn put(dir: &Path, text: &[u8], mode: u32) -> PathBuf {
        home::private_dir(dir).expect("dir");
        let path = dir.join(FILE);
        fs::write(&path, text).expect("write");
        fs::set_permissions(&path, Permissions::from_mode(mode)).expect("chmod");
        path
    }

    #[test]
    fn derived_keys_are_fixed_and_differ_by_purpose_and_root() {
        // Computed independently: HKDF-SHA256 (RFC 5869) of the bytes 0..32.
        for (domain, expected) in [
            (
                &b"croffle.mcp.oauth.grant.v1"[..],
                "eabf87c5b47dbf1910d4e49f35539e7660b19472e1942f360dfe0e763d3649e8",
            ),
            (
                &b"croffle.integrations.key.v1"[..],
                "d26be1eaa1078b26174181ad23e942396c19790e7673ede2dc66d728790ce468",
            ),
            (
                &b"croffle.channels.secrets.v1"[..],
                "5f1c092f0918f8597aa4411fd680ba3dff9bad3d8678171ca2d4129db8220b46",
            ),
            (
                &b"croffle.notifications.token.v1"[..],
                "fdfecc1d68b310674850b874945872407753be9a201198d981e1d3bc2ab9b665",
            ),
        ] {
            assert!(DOMAINS.contains(&domain));
            let key = derive(&root(), domain).expect("derive");
            assert_eq!(hex::encode(&key[..]), expected);
            let other = derive(&[7; KEY_BYTES], domain).expect("derive");
            assert_ne!(key, other);
        }
    }

    #[test]
    fn configured_keys_are_exactly_64_hex_digits() {
        assert_eq!(configured(None), Ok(None));
        assert_eq!(configured(Some(OsString::new())), Ok(None));
        for good in [KEY.to_owned(), KEY.to_uppercase()] {
            assert_eq!(configured(Some(good.into())), Ok(Some(root())));
        }
        for bad in [
            KEY[..62].to_owned(),
            KEY[..63].to_owned(),
            format!("{KEY}00"),
            format!("{KEY}\n"),
            format!(" {}", &KEY[..63]),
            format!("{}g", &KEY[..63]),
            " ".to_owned(),
        ] {
            assert_eq!(
                configured(Some(bad.clone().into())),
                Err(Problem::Configured),
                "{bad:?}"
            );
        }
        assert_eq!(
            configured(Some(OsString::from_vec(vec![0xff; KEY_DIGITS]))),
            Err(Problem::Configured)
        );
    }

    #[test]
    fn the_key_lives_beside_the_ai_home() {
        let place = tempfile::tempdir().expect("temp dir");
        let parent = place.path().canonicalize().expect("path");
        for (home, dir) in [
            ("ai", "ai.secrets"),
            ("ai/", "ai.secrets"),
            (".croffle-ai", ".croffle-ai.secrets"),
        ] {
            assert_eq!(directory(&parent.join(home)), Ok(Some(parent.join(dir))));
        }
        assert_eq!(directory(&parent.join("missing").join("ai")), Ok(None));
        assert_eq!(directory(Path::new("/")), Err(Problem::Storage));
    }

    #[test]
    fn links_never_put_the_key_inside_the_ai_home() {
        let (place, home, dir) = place();
        // Beside the AI home as reached through a linked parent.
        let linked = place.path().join("linked");
        symlink(place.path(), &linked).expect("link");
        assert_eq!(beside(&linked.join("ai")), dir);

        // An AI home linking to the directory that holds the link itself.
        symlink(place.path(), &home).expect("link");
        for sealed in [false, true] {
            assert_eq!(stored(&home, sealed), Err(Problem::Storage));
        }
        assert!(!dir.exists());

        // A dangling parent is not created through its link.
        let target = place.path().join("elsewhere");
        let dangling = place.path().join("dangling");
        symlink(&target, &dangling).expect("link");
        assert_eq!(stored(&dangling.join("ai"), false), Err(Problem::Storage));
        assert!(!target.exists());
    }

    #[tokio::test]
    async fn a_configured_key_wins_and_is_never_stored() {
        let (_place, home, dir) = place();
        // A database that cannot answer does not matter.
        let loaded = load(Some(KEY.into()), &home, async { Err(Fault::Unavailable) }).await;
        assert_eq!(loaded, Ok(root()));
        assert!(!dir.exists());

        // Also over a stored key, and an invalid one never falls back to it.
        let path = put(&dir, "7".repeat(KEY_DIGITS).as_bytes(), 0o600);
        let loaded = load(Some(KEY.into()), &home, async { Ok(true) }).await;
        assert_eq!(loaded, Ok(root()));
        assert_eq!(
            fs::read(path).expect("read"),
            "7".repeat(KEY_DIGITS).as_bytes()
        );
        let refused = load(Some("not-a-key".into()), &home, async { Ok(false) }).await;
        assert_eq!(refused, Err(Fault::Invalid));
    }

    #[tokio::test]
    async fn a_generated_key_is_private_and_kept() {
        let place = tempfile::tempdir().expect("temp dir");
        let home = place.path().join("data").join("croffle").join("ai");
        let first = load(None, &home, async { Ok(false) }).await.expect("new");
        let dir = beside(&home);
        assert_ne!(first, Key::default());
        assert!(!home.exists(), "the AI home is not touched");
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join(FILE)), 0o600);
        assert_eq!(
            fs::read(dir.join(FILE)).expect("read"),
            hex::encode(&first[..]).as_bytes()
        );
        assert_eq!(fs::read_dir(&dir).expect("list").count(), 1);

        for sealed in [false, true] {
            let again = load(Some(OsString::new()), &home, async { Ok(sealed) }).await;
            assert_eq!(again.as_ref(), Ok(&first));
        }
    }

    #[tokio::test]
    async fn no_key_is_generated_for_files_sealed_with_another() {
        let (_place, home, dir) = place();
        assert_eq!(stored(&home, true), Err(Problem::Missing));
        assert_eq!(
            load(None, &home, async { Ok(true) }).await,
            Err(Fault::Invalid)
        );
        assert!(!dir.exists());
        // Nor when the database cannot tell.
        let unknown = load(None, &home, async { Err(Fault::Unavailable) }).await;
        assert_eq!(unknown, Err(Fault::Unavailable));
        assert!(!dir.exists());
        // An empty directory, such as a fresh volume, is no key either.
        home::private_dir(&dir).expect("dir");
        assert_eq!(stored(&home, true), Err(Problem::Missing));
        assert_eq!(fs::read_dir(&dir).expect("list").count(), 0);
    }

    #[test]
    fn engines_starting_together_share_one_key() {
        const ENGINES: usize = 16;
        let (_place, home, dir) = place();
        let start = Barrier::new(ENGINES);
        let keys: Vec<Key> = std::thread::scope(|scope| {
            let engines: Vec<_> = (0..ENGINES)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        stored(&home, false).expect("key")
                    })
                })
                .collect();
            engines
                .into_iter()
                .map(|engine| engine.join().expect("engine"))
                .collect()
        });
        assert!(keys.iter().all(|key| *key == keys[0]));
        assert_eq!(stored(&home, true).as_ref(), Ok(&keys[0]));
        assert_eq!(
            fs::read_dir(&dir).expect("list").count(),
            1,
            "temp file left"
        );
    }

    #[test]
    fn creating_never_replaces_a_key() {
        let (_place, _, dir) = place();
        let path = put(&dir, KEY.as_bytes(), 0o600);
        // As if the file appeared after it was looked for.
        assert_eq!(create(&dir), Ok(root()));
        assert_eq!(fs::read(path).expect("read"), KEY.as_bytes());
        assert_eq!(fs::read_dir(&dir).expect("list").count(), 1);
    }

    #[test]
    fn a_damaged_key_file_is_refused_and_kept() {
        let (_place, home, dir) = place();
        for bad in [
            String::new(),
            KEY[..63].to_owned(),
            format!("{KEY}\n"),
            format!("{}g", &KEY[..63]),
        ] {
            let path = put(&dir, bad.as_bytes(), 0o600);
            for sealed in [false, true] {
                assert_eq!(stored(&home, sealed), Err(Problem::Stored), "{bad:?}");
            }
            assert_eq!(fs::read(path).expect("read"), bad.as_bytes());
        }
    }

    #[test]
    fn shared_or_linked_key_files_are_refused() {
        let (place, home, dir) = place();
        for mode in [0o640, 0o604, 0o644, 0o700] {
            put(&dir, KEY.as_bytes(), mode);
            assert_eq!(stored(&home, false), Err(Problem::Storage), "{mode:o}");
        }
        let path = put(&dir, KEY.as_bytes(), 0o600);
        assert_eq!(stored(&home, false), Ok(root()));

        let target = place.path().join("elsewhere");
        fs::rename(&path, &target).expect("move");
        symlink(&target, &path).expect("link");
        assert_eq!(stored(&home, false), Err(Problem::Storage));
        // A dangling link is not a missing key that may be created.
        fs::remove_file(&target).expect("remove");
        assert_eq!(stored(&home, false), Err(Problem::Storage));
        assert!(!target.exists());

        fs::remove_file(&path).expect("unlink");
        fs::create_dir(&path).expect("directory");
        assert_eq!(stored(&home, false), Err(Problem::Storage));
    }

    #[test]
    fn a_shared_or_linked_key_directory_is_refused() {
        let (place, home, dir) = place();
        put(&dir, KEY.as_bytes(), 0o600);
        fs::set_permissions(&dir, Permissions::from_mode(0o750)).expect("chmod");
        assert_eq!(stored(&home, false), Err(Problem::Storage));
        fs::set_permissions(&dir, Permissions::from_mode(0o700)).expect("chmod");
        assert_eq!(stored(&home, false), Ok(root()));

        let target = place.path().join("elsewhere");
        fs::rename(&dir, &target).expect("move");
        symlink(&target, &dir).expect("link");
        assert_eq!(stored(&home, false), Err(Problem::Storage));
        fs::remove_dir_all(&target).expect("remove");
        assert_eq!(stored(&home, false), Err(Problem::Storage));
        assert!(!target.exists());

        fs::remove_file(&dir).expect("unlink");
        fs::write(&dir, KEY).expect("file");
        assert_eq!(stored(&home, false), Err(Problem::Storage));
    }
}
