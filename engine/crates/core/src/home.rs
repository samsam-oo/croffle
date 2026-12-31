//! The AI home: the directory with the profile of every AI account and, in
//! directories of their own, the sealed files of the engine.

use std::ffi::OsString;
use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::Fault;

/// Absolute directory holding the account profiles.
pub const HOME: &str = "CROFFLE_AI_HOME";

pub(crate) fn root_from(lookup: impl Fn(&str) -> Option<OsString>) -> Result<PathBuf, Fault> {
    if let Some(dir) = lookup(HOME) {
        let dir = PathBuf::from(dir);
        return if dir.is_absolute() {
            Ok(dir)
        } else {
            Err(Fault::Invalid)
        };
    }
    let absolute = |name| {
        lookup(name)
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
    };
    if let Some(data) = absolute("XDG_DATA_HOME") {
        return Ok(data.join("croffle").join("ai"));
    }
    if let Some(home) = absolute("HOME") {
        return Ok(home.join(".local/share/croffle/ai"));
    }
    std::env::current_dir()
        .map(|dir| dir.join(".croffle-ai"))
        .map_err(|_| Fault::Unavailable)
}

/// Profile directory names are generated, never taken from users.
pub(crate) fn valid_dir_name(dir: &str) -> bool {
    dir.len() == 32
        && dir
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Never a primary CLI's profile (bare hex) or one of its vaults. Check
/// both directory components before any member can read, erase or sweep.
pub(crate) fn member_home(root: &Path, id: &str) -> Result<PathBuf, Fault> {
    if !valid_dir_name(id) {
        return Err(Fault::Invalid);
    }
    ensure_root(root)?;
    let home = root.join(format!("user-{id}"));
    private_dir(&home)?;
    Ok(home)
}

pub(crate) fn ensure_root(root: &Path) -> Result<(), Fault> {
    if !root.is_absolute() {
        return Err(Fault::Invalid);
    }
    match fs::symlink_metadata(root) {
        Err(err) if err.kind() == ErrorKind::NotFound => DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(root)
            .map_err(|_| Fault::Unavailable)?,
        Err(_) => return Err(Fault::Unavailable),
        Ok(_) => {}
    }
    owner_only(root)
}

/// Creates `dir` as `0700` if missing, then checks it.
pub(crate) fn private_dir(dir: &Path) -> Result<(), Fault> {
    match DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
        Err(_) => return Err(Fault::Unavailable),
    }
    owner_only(dir)
}

/// A real directory (not a link) closed to group and others.
pub(crate) fn owner_only(dir: &Path) -> Result<(), Fault> {
    let meta = fs::symlink_metadata(dir).map_err(|_| Fault::Unavailable)?;
    if meta.is_dir() && meta.permissions().mode() & 0o077 == 0 {
        Ok(())
    } else {
        Err(Fault::Unavailable)
    }
}
