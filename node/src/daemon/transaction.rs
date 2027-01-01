//! Crash-recoverable executable replacement. All entries live in a private
//! directory on the executable's filesystem; the old inode stays linked until
//! an authenticated reconnect commits the replacement.
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::client::read_private;

pub(super) struct Workspace {
    pub exe: PathBuf,
    pub directory: PathBuf,
    _lock: File,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    target: String,
    committed: bool,
    old_device: u64,
    old_inode: u64,
}

fn problem(error: impl std::fmt::Display) -> String {
    format!("could not safely replace the node executable: {error}")
}

fn owned(metadata: &fs::Metadata, mask: u32) -> bool {
    metadata.uid() == rustix::process::getuid().as_raw() && metadata.mode() & mask == 0
}

fn sync(directory: &Path) -> Result<(), String> {
    File::open(directory)
        .and_then(|file| file.sync_all())
        .map_err(problem)
}

impl Workspace {
    pub fn open(exe: PathBuf) -> Result<Self, String> {
        let parent = exe.parent().ok_or("executable has no parent directory")?;
        let metadata = fs::symlink_metadata(&exe).map_err(problem)?;
        let parent_metadata = fs::symlink_metadata(parent).map_err(problem)?;
        if !exe.is_absolute()
            || fs::canonicalize(&exe).map_err(problem)? != exe
            || !metadata.is_file()
            || !owned(&metadata, 0o7022)
            || metadata.mode() & 0o500 != 0o500
            || !parent_metadata.is_dir()
            || !owned(&parent_metadata, 0o022)
        {
            return Err("the executable and its directory must be real, user-owned and not writable by others".to_owned());
        }
        let directory = crate::paths::beside(&exe, ".update");
        match fs::DirBuilder::new().mode(0o700).create(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(problem(error)),
        }
        let metadata = fs::symlink_metadata(&directory).map_err(problem)?;
        if !metadata.is_dir() || !owned(&metadata, 0o077) {
            return Err("the update directory is not private to its owner".to_owned());
        }
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(directory.join("lock"))
            .map_err(problem)?;
        lock.try_lock().map_err(problem)?;
        Ok(Self {
            exe,
            directory,
            _lock: lock,
        })
    }

    fn journal(&self) -> PathBuf {
        self.directory.join("journal")
    }
    fn backup(&self) -> PathBuf {
        self.directory.join("backup")
    }

    /// Reconcile an interrupted parent before starting any node child.
    pub fn recover(&self) -> Result<Option<(String, String)>, String> {
        let recovered = self.recover_transaction()?;
        // Downloads abandoned by a killed child must not prevent an explicit
        // retry. Remove only this publisher's staged names and journal temp.
        for entry in fs::read_dir(&self.directory).map_err(problem)? {
            let entry = entry.map_err(problem)?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name == "journal.new" || name.starts_with("croffle-node-") {
                let metadata = fs::symlink_metadata(entry.path()).map_err(problem)?;
                if !metadata.is_file() || !owned(&metadata, 0o022) || metadata.nlink() != 1 {
                    return Err(
                        "an abandoned update file has unsafe ownership, permissions or links"
                            .to_owned(),
                    );
                }
                fs::remove_file(entry.path()).map_err(problem)?;
            }
        }
        sync(&self.directory)?;
        Ok(recovered)
    }

    fn recover_transaction(&self) -> Result<Option<(String, String)>, String> {
        let journal = match read_private(&self.journal(), 4096) {
            Ok(bytes) => Some(serde_json::from_slice::<Journal>(&bytes).map_err(problem)?),
            Err(crate::client::Refused::Missing) => None,
            Err(_) => return Err("the update journal is not a private regular file".to_owned()),
        };
        if let Some(journal) = journal {
            if journal.committed {
                self.cleanup();
                return Ok(None);
            }
            // A previous rollback may have atomically restored the old inode
            // before crashing while removing its journal.
            match fs::symlink_metadata(self.backup()) {
                Ok(_) => self.rollback()?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    let restored = fs::symlink_metadata(&self.exe).map_err(problem)?;
                    if !restored.is_file()
                        || restored.dev() != journal.old_device
                        || restored.ino() != journal.old_inode
                    {
                        return Err(
                            "the interrupted update has no intact rollback executable".to_owned()
                        );
                    }
                    fs::remove_file(self.journal()).map_err(problem)?;
                    sync(&self.directory)?;
                }
                Err(error) => return Err(problem(error)),
            }
            return Ok(Some((
                journal.target,
                "the daemon stopped before authenticated reconnect; restored the previous version"
                    .to_owned(),
            )));
        }
        match fs::symlink_metadata(self.backup()) {
            Ok(backup) => {
                let current = fs::symlink_metadata(&self.exe).map_err(problem)?;
                if !backup.is_file()
                    || backup.dev() != current.dev()
                    || backup.ino() != current.ino()
                {
                    return Err(
                        "an unexplained executable backup requires operator review".to_owned()
                    );
                }
                fs::remove_file(self.backup()).map_err(problem)?;
                sync(&self.directory)?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(problem(error)),
        }
        Ok(None)
    }

    pub fn candidate_metadata(&self, candidate: &Path) -> Result<fs::Metadata, String> {
        if candidate.parent() != Some(self.directory.as_path())
            || candidate.file_name().is_none_or(|name| {
                ["backup", "journal", "journal.new", "lock"]
                    .iter()
                    .any(|reserved| name == *reserved)
            })
        {
            return Err(
                "the verified candidate is outside the private update directory".to_owned(),
            );
        }
        let directory = fs::symlink_metadata(&self.directory).map_err(problem)?;
        if !directory.is_dir() || !owned(&directory, 0o077) {
            return Err("the update directory is not private to its owner".to_owned());
        }
        let metadata = fs::symlink_metadata(candidate).map_err(problem)?;
        if !metadata.is_file() || !owned(&metadata, 0o022) || metadata.nlink() != 1 {
            return Err(
                "the verified candidate has unsafe ownership, permissions or links".to_owned(),
            );
        }
        Ok(metadata)
    }

    pub fn discard(&self, candidate: &Path) -> Result<(), String> {
        self.candidate_metadata(candidate)?;
        fs::remove_file(candidate).map_err(problem)
    }

    pub fn install(&self, candidate: &Path, target: &str) -> Result<(), String> {
        let metadata = self.candidate_metadata(candidate)?;
        let current = fs::symlink_metadata(&self.exe).map_err(problem)?;
        if !owned(&metadata, 0o077)
            || !current.is_file()
            || !owned(&current, 0o7022)
            || current.nlink() != 1
            || current.mode() & 0o500 != 0o500
        {
            return Err(
                "the executable or verified candidate has unsafe ownership, permissions or links"
                    .to_owned(),
            );
        }
        // Never truncate or follow an old backup/journal entry.
        fs::hard_link(&self.exe, self.backup()).map_err(problem)?;
        if let Err(error) = self.write_journal(
            &Journal {
                target: target.to_owned(),
                committed: false,
                old_device: current.dev(),
                old_inode: current.ino(),
            },
            false,
        ) {
            let _ = fs::remove_file(self.backup());
            return Err(error);
        }
        let replace = (|| {
            let file = File::open(candidate).map_err(problem)?;
            file.set_permissions(fs::Permissions::from_mode(current.mode() & 0o755))
                .map_err(problem)?;
            file.sync_all().map_err(problem)?;
            fs::rename(candidate, &self.exe).map_err(problem)?;
            sync(self.exe.parent().expect("checked executable parent"))
        })();
        if let Err(error) = replace {
            self.rollback()?;
            return Err(error);
        }
        Ok(())
    }

    fn write_journal(&self, journal: &Journal, replace: bool) -> Result<(), String> {
        let path = if replace {
            self.directory.join("journal.new")
        } else {
            self.journal()
        };
        let bytes = serde_json::to_vec(journal).map_err(problem)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(problem)?;
        let written = file
            .write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(problem);
        if let Err(error) = written {
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        if replace && let Err(error) = fs::rename(&path, self.journal()) {
            let _ = fs::remove_file(&path);
            return Err(problem(error));
        }
        sync(&self.directory)
    }

    fn read_journal(&self) -> Result<Journal, String> {
        let bytes = read_private(&self.journal(), 4096)
            .map_err(|_| "the update journal is not a private regular file".to_owned())?;
        serde_json::from_slice(&bytes).map_err(problem)
    }

    pub fn commit(&self, target: &str) -> Result<(), String> {
        let mut journal = self.read_journal()?;
        if journal.target != target {
            return Err("the authenticated target does not match the update journal".to_owned());
        }
        journal.committed = true;
        self.write_journal(&journal, true)?;
        self.cleanup();
        Ok(())
    }

    fn cleanup(&self) {
        // A committed journal is enough for the next parent to retry cleanup.
        match fs::remove_file(self.backup()) {
            Ok(()) => {
                let _ = fs::remove_file(self.journal());
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let _ = fs::remove_file(self.journal());
            }
            Err(_) => {}
        }
        let _ = sync(&self.directory);
    }

    pub fn rollback(&self) -> Result<(), String> {
        let journal = self.read_journal()?;
        let metadata = fs::symlink_metadata(self.backup()).map_err(problem)?;
        if !metadata.is_file()
            || !owned(&metadata, 0o7022)
            || metadata.dev() != journal.old_device
            || metadata.ino() != journal.old_inode
        {
            return Err("the rollback executable does not match the saved original".to_owned());
        }
        let current = fs::symlink_metadata(&self.exe).map_err(problem)?;
        if current.dev() == metadata.dev() && current.ino() == metadata.ino() {
            // rename(old, old-hardlink) is a successful no-op on Unix.
            // An interrupted pre-swap transaction must release that link.
            fs::remove_file(self.backup()).map_err(problem)?;
        } else {
            fs::rename(self.backup(), &self.exe).map_err(problem)?;
        }
        sync(self.exe.parent().expect("checked executable parent"))?;
        sync(&self.directory)?;
        fs::remove_file(self.journal()).map_err(problem)?;
        sync(&self.directory)
    }
}
