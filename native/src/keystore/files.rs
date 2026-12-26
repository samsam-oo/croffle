//! The credential store of the Mac app: private files instead of the
//! keychain, which the app never opens.
//!
//! One file per entry, in a folder of its own in the user's Application
//! Support, which the linked node leaves out of every file access. The files
//! are not encrypted. Their permissions keep other accounts out, but not
//! other programs of the same account.
//!
//! Everything below the home folder is opened relative to the folder it is
//! in and never through a link. Errors carry no path.

use std::any::Any;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::{File, Metadata};
use std::io::{self, ErrorKind, Read as _, Write as _};
use std::os::unix::fs::MetadataExt as _;
use std::path::PathBuf;
use std::sync::Arc;

use keyring_core::api::{CredentialApi, CredentialStoreApi};
use keyring_core::{Credential, Entry, Error, Result};
use rustix::fs::{AtFlags, Mode, OFlags, fsync, mkdirat, openat, renameat, unlinkat};
use rustix::io::Errno;
use rustix::process::geteuid;
use sha2::{Digest as _, Sha256};
use zeroize::Zeroizing;

/// From the home folder to the files. The same under every bundle ID, as for
/// the saved server; see `config_dir`.
const FOLDERS: [&str; 4] = [
    "Library",
    "Application Support",
    "dev.croffle.client",
    "credentials",
];

/// Held while an entry changes, also by a copy of the app with another
/// bundle ID. Not the name of an entry, see [`file_name`].
const LOCK: &str = "lock";

/// Far more than the longest entry, a registration for notifications.
const MAX_BYTES: usize = 64 * 1024;

const PRIVATE_FOLDER: u32 = 0o700;
const PRIVATE_FILE: u32 = 0o600;

/// The files of the user whose home folder this is.
#[derive(Clone)]
pub(super) struct Store {
    home: PathBuf,
}

impl Store {
    pub(super) fn new(home: PathBuf) -> Self {
        Self { home }
    }

    /// The folder with the files, if only this user can open it. Without
    /// `create`, a missing one is an error of the kind `NotFound`.
    fn folder(&self, create: bool) -> io::Result<File> {
        // A missing home folder must not look like a missing entry.
        let mut folder = File::open(&self.home).map_err(|_| io::Error::other("no home folder"))?;
        for name in FOLDERS {
            if create {
                match mkdirat(&folder, name, Mode::RWXU) {
                    Ok(()) | Err(Errno::EXIST) => {}
                    Err(error) => return Err(error.into()),
                }
            }
            let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            folder = openat(&folder, name, flags, Mode::empty())?.into();
        }
        check(&folder.metadata()?, PRIVATE_FOLDER)?;
        Ok(folder)
    }
}

impl CredentialStoreApi for Store {
    fn vendor(&self) -> String {
        "croffle private files".to_owned()
    }

    fn id(&self) -> String {
        self.vendor()
    }

    fn build(
        &self,
        service: &str,
        user: &str,
        modifiers: Option<&HashMap<&str, &str>>,
    ) -> Result<Entry> {
        if modifiers.is_some_and(|modifiers| !modifiers.is_empty()) {
            return Err(Error::NotSupportedByStore("modifiers".to_owned()));
        }
        Ok(Entry::new_with_credential(Arc::new(PrivateFile {
            store: self.clone(),
            name: file_name(service, user),
        })))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// One entry, which exists if its file does.
struct PrivateFile {
    store: Store,
    name: String,
}

impl PrivateFile {
    fn read(&self) -> io::Result<Vec<u8>> {
        let folder = self.store.folder(false)?;
        // Nonblocking, so that a pipe in place of the file cannot hang this.
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let mut file = File::from(openat(&folder, &self.name, flags, Mode::empty())?);
        let metadata = file.metadata()?;
        check(&metadata, PRIVATE_FILE)?;
        let length = usize::try_from(metadata.len())
            .ok()
            .filter(|length| *length <= MAX_BYTES);
        // No links to it, but none left either if it is replaced right now.
        let (true, true, Some(length)) = (metadata.is_file(), metadata.nlink() <= 1, length) else {
            return Err(ErrorKind::InvalidData.into());
        };
        // Of the final size, so that growing leaves no copy behind.
        let mut secret = Zeroizing::new(vec![0_u8; length]);
        file.read_exact(&mut secret)?;
        Ok(std::mem::take(&mut *secret))
    }

    /// Replaces the file as a whole, or leaves it as it was.
    fn write(&self, secret: &[u8]) -> io::Result<()> {
        let folder = self.store.folder(true)?;
        let _changing = lock(&folder)?;
        let new = self.unfinished();
        // From a save that was interrupted.
        remove(&folder, &new)?;
        let written = write_new(&folder, &new, secret)
            .and_then(|()| Ok(renameat(&folder, &new, &folder, &self.name)?));
        if written.is_err() {
            let _ = remove(&folder, &new);
        }
        written?;
        Ok(fsync(&folder)?)
    }

    /// Removes the file, whatever it is by now; whether there was one.
    fn delete(&self) -> io::Result<bool> {
        let folder = self.store.folder(false)?;
        let _changing = lock(&folder)?;
        remove(&folder, &self.unfinished())?;
        let existed = remove(&folder, &self.name)?;
        fsync(&folder)?;
        Ok(existed)
    }

    /// The name of the file while it is written. Not the name of another
    /// entry, as those have no `~`.
    fn unfinished(&self) -> String {
        format!("{}~", self.name)
    }
}

impl CredentialApi for PrivateFile {
    fn set_secret(&self, secret: &[u8]) -> Result<()> {
        if secret.len() > MAX_BYTES {
            return Err(failure(ErrorKind::InvalidInput.into()));
        }
        self.write(secret).map_err(failure)
    }

    fn get_secret(&self) -> Result<Vec<u8>> {
        self.read().map_err(failure)
    }

    fn delete_credential(&self) -> Result<()> {
        match self.delete() {
            Ok(true) => Ok(()),
            Ok(false) => Err(Error::NoEntry),
            Err(error) => Err(failure(error)),
        }
    }

    fn get_credential(&self) -> Result<Option<Arc<Credential>>> {
        self.get_secret().map(Zeroizing::new)?;
        Ok(None)
    }

    fn get_specifiers(&self) -> Option<(String, String)> {
        None
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn failure(error: io::Error) -> Error {
    if error.kind() == ErrorKind::NotFound {
        Error::NoEntry
    } else {
        Error::NoStorageAccess(Box::new(error))
    }
}

/// The name of an entry's file: a digest in hexadecimal, since an origin can
/// be longer than a file name. Another way to name them would lose what is
/// stored.
fn file_name(service: &str, account: &str) -> String {
    let digest: [u8; 32] = Sha256::digest(format!("{service}\0{account}")).into();
    let mut name = String::with_capacity(2 * digest.len());
    for byte in digest {
        let _ = write!(name, "{byte:02x}");
    }
    name
}

/// Refuses what is not this user's, or what others may use.
fn check(metadata: &Metadata, mode: u32) -> io::Result<()> {
    if metadata.uid() == geteuid().as_raw() && metadata.mode() & 0o777 == mode {
        Ok(())
    } else {
        Err(ErrorKind::PermissionDenied.into())
    }
}

/// Waits for other changes; they may come after this one once the returned
/// file is dropped.
fn lock(folder: &File) -> io::Result<File> {
    let flags = OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let file = File::from(openat(folder, LOCK, flags, Mode::RUSR | Mode::WUSR)?);
    file.lock()?;
    Ok(file)
}

fn write_new(folder: &File, name: &str, secret: &[u8]) -> io::Result<()> {
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut file = File::from(openat(folder, name, flags, Mode::RUSR | Mode::WUSR)?);
    file.write_all(secret)?;
    file.sync_all()
}

/// Removes the file, or a link itself; whether there was one.
fn remove(folder: &File, name: &str) -> io::Result<bool> {
    match unlinkat(folder, name, AtFlags::empty()) {
        Ok(()) => Ok(true),
        Err(Errno::NOENT) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, Permissions};
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    use std::path::Path;
    use std::thread;

    use tempfile::TempDir;

    use super::*;

    const KEY: &str = "croffle device key";
    const NODE: &str = "croffle node key";
    const ORIGIN: &str = "https://engine.example.com";
    /// The file of [`KEY`] for [`ORIGIN`], also in later versions.
    const FILE: &str = "66057aeb5dcb5e904d60cfd32ecf129d9692dbfeade91fe0e31f35cc6e7ac1c7";

    /// The entry as the app finds it after a start.
    fn entry(home: &TempDir, service: &str, account: &str) -> Entry {
        Store::new(home.path().to_owned())
            .build(service, account, None)
            .expect("entry")
    }

    fn folder(home: &TempDir) -> PathBuf {
        home.path().join(FOLDERS.iter().collect::<PathBuf>())
    }

    /// A home folder with one entry, and the file of that entry.
    fn saved() -> (TempDir, PathBuf) {
        let home = tempfile::tempdir().expect("directory");
        entry(&home, KEY, ORIGIN)
            .set_password("secret")
            .expect("save");
        let file = folder(&home).join(FILE);
        assert!(file.is_file());
        (home, file)
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).expect("metadata").mode() & 0o777
    }

    fn set_mode(path: &Path, mode: u32) {
        fs::set_permissions(path, Permissions::from_mode(mode)).expect("permissions");
    }

    fn is_missing<T>(result: Result<T>) -> bool {
        matches!(result, Err(Error::NoEntry))
    }

    #[test]
    fn an_entry_outlives_the_app_until_it_is_cleared() {
        let home = tempfile::tempdir().expect("directory");
        assert!(is_missing(entry(&home, KEY, ORIGIN).get_password()));
        assert!(is_missing(entry(&home, KEY, ORIGIN).delete_credential()));
        // Only saving creates anything.
        assert_eq!(fs::read_dir(home.path()).expect("home").count(), 0);

        for secret in ["a longer first secret", "second"] {
            entry(&home, KEY, ORIGIN)
                .set_password(secret)
                .expect("save");
            let stored = entry(&home, KEY, ORIGIN).get_password().expect("load");
            assert_eq!(stored, secret);
        }
        entry(&home, KEY, ORIGIN)
            .delete_credential()
            .expect("clear");
        assert!(is_missing(entry(&home, KEY, ORIGIN).get_password()));
    }

    #[test]
    fn only_the_user_can_open_the_files() {
        let (home, file) = saved();
        assert_eq!(mode(&folder(&home)), PRIVATE_FOLDER);
        assert_eq!(mode(&file), PRIVATE_FILE);
        let mut names: Vec<_> = fs::read_dir(folder(&home))
            .expect("folder")
            .map(|item| item.expect("file").file_name())
            .collect();
        names.sort();
        // No unfinished file is left behind.
        assert_eq!(names, [FILE, LOCK]);
    }

    #[test]
    fn services_and_origins_do_not_share_an_entry() {
        let home = tempfile::tempdir().expect("directory");
        // Longer than a file name may be, and different only at the end.
        let long = format!("https://{}example.com", "engine.".repeat(100));
        let long_with_port = format!("{long}:8443");
        let entries = [
            (KEY, ORIGIN),
            (NODE, ORIGIN),
            (KEY, "http://engine.example.com"),
            (KEY, "https://engine.example.com:8443"),
            (KEY, long.as_str()),
            (KEY, long_with_port.as_str()),
            (NODE, long.as_str()),
            (KEY, "../../../../outside"),
            ("ab", "c"),
            ("a", "bc"),
        ];
        let password = |number: usize| format!("secret {number}");
        for (number, (service, account)) in entries.iter().enumerate() {
            entry(&home, service, account)
                .set_password(&password(number))
                .expect("save");
        }
        assert_eq!(fs::read_dir(home.path()).expect("home").count(), 1);
        for (number, (service, account)) in entries.iter().enumerate() {
            let own = entry(&home, service, account);
            assert_eq!(own.get_password().expect("load"), password(number));
            own.delete_credential().expect("clear");
            assert!(is_missing(own.get_password()));
        }
    }

    #[test]
    fn an_interrupted_save_neither_blocks_nor_outlives_the_entry() {
        let (home, file) = saved();
        let mut unfinished = file.clone().into_os_string();
        unfinished.push("~");
        let unfinished = PathBuf::from(unfinished);
        let own = entry(&home, KEY, ORIGIN);

        fs::write(&unfinished, "sec").expect("write");
        assert_eq!(own.get_password().expect("load"), "secret");
        own.set_password("next").expect("save");
        assert_eq!(own.get_password().expect("load"), "next");
        assert!(!unfinished.exists());

        fs::write(&unfinished, "sec").expect("write");
        own.delete_credential().expect("clear");
        assert!(!unfinished.exists() && !file.exists());
    }

    #[test]
    fn a_file_that_is_not_private_is_an_error() {
        type Change = fn(&Path, &Path);
        let changes: [(&str, Change); 6] = [
            ("others can read it", |file, _| set_mode(file, 0o644)),
            ("a link", |file, aside| {
                fs::rename(file, aside).expect("move");
                symlink(aside, file).expect("link");
            }),
            ("a link to nothing", |file, aside| {
                fs::remove_file(file).expect("remove");
                symlink(aside, file).expect("link");
            }),
            ("a second name", |file, aside| {
                fs::hard_link(file, aside).expect("link");
            }),
            ("a folder", |file, _| {
                fs::remove_file(file).expect("remove");
                fs::create_dir(file).expect("folder");
                set_mode(file, PRIVATE_FILE);
            }),
            ("too long", |file, _| {
                fs::write(file, vec![b'a'; MAX_BYTES + 1]).expect("write");
            }),
        ];
        for (case, change) in changes {
            let (home, file) = saved();
            change(&file, &home.path().join("aside"));
            let error = entry(&home, KEY, ORIGIN)
                .get_password()
                .expect_err("not private");
            assert!(matches!(error, Error::NoStorageAccess(_)), "{case}");
            let shown = format!("{error} {error:?}");
            let path = home.path().to_str().expect("path");
            assert!(!shown.contains(path) && !shown.contains(ORIGIN), "{case}");
        }
    }

    #[test]
    fn saving_and_clearing_do_not_follow_a_link() {
        let (home, file) = saved();
        let aside = home.path().join("aside");
        fs::write(&aside, "not ours").expect("write");
        let relink = || {
            fs::remove_file(&file).expect("remove");
            symlink(&aside, &file).expect("link");
        };

        relink();
        let own = entry(&home, KEY, ORIGIN);
        own.set_password("next").expect("save");
        assert_eq!(own.get_password().expect("load"), "next");
        assert_eq!(mode(&file), PRIVATE_FILE);

        relink();
        own.delete_credential().expect("clear");
        assert!(is_missing(own.get_password()));
        assert_eq!(fs::read_to_string(&aside).expect("read"), "not ours");
    }

    #[test]
    fn a_folder_that_is_open_or_a_link_is_never_used() {
        let refused = |home: &TempDir, case: &str| {
            let own = entry(home, KEY, ORIGIN);
            for result in [
                own.get_password().map(drop),
                own.set_password("next"),
                own.delete_credential(),
            ] {
                assert!(matches!(result, Err(Error::NoStorageAccess(_))), "{case}");
            }
        };

        let (home, file) = saved();
        set_mode(&folder(&home), 0o755);
        refused(&home, "others can list it");
        assert_eq!(fs::read_to_string(&file).expect("read"), "secret");

        // Each folder on the way, not only the last.
        for depth in 1..=FOLDERS.len() {
            let (home, _file) = saved();
            let path = home
                .path()
                .join(FOLDERS[..depth].iter().collect::<PathBuf>());
            let aside = home.path().join("aside");
            fs::rename(&path, &aside).expect("move");
            symlink(&aside, &path).expect("link");
            refused(&home, FOLDERS[depth - 1]);
        }

        let gone = tempfile::tempdir().expect("directory");
        fs::remove_dir(gone.path()).expect("remove");
        refused(&gone, "no home folder");
    }

    #[test]
    fn readers_see_whole_secrets_while_two_apps_save() {
        let (home, _file) = saved();
        let secrets = ["a".repeat(4096), "b".repeat(64)];
        entry(&home, KEY, ORIGIN)
            .set_password(&secrets[0])
            .expect("save");
        thread::scope(|scope| {
            for secret in &secrets {
                let own = entry(&home, KEY, ORIGIN);
                scope.spawn(move || {
                    for _ in 0..20 {
                        own.set_password(secret).expect("save");
                    }
                });
            }
            let own = entry(&home, KEY, ORIGIN);
            for _ in 0..200 {
                let stored = own.get_password().expect("load");
                assert!(secrets.contains(&stored));
            }
        });
    }
}
