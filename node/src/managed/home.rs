//! The user's home folder as the shared folder.
//!
//! Unlike an ordinary folder, it also holds keys, settings, and programs.
//! [`Home::check`] keeps the file tools away from those and runs before
//! every read and write, on what the path really leads to: another letter
//! case, a short Windows name, or a link does not get around it. Links and
//! hard links are refused on top, as in every root (see [`crate::ops`]).
//!
//! It is a list of known places, not proof that nothing private is left, and
//! it limits only the file tools: a shell command or program reaches
//! whatever its user can.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use super::folder::{CREDENTIALS, MISSING, UNSAFE, chain, contains, id, is_local};

const PROTECTED: &str = "hidden files, settings, keys, and programs in the home folder are off \
                         limits";

/// Entries of the home folder with settings or programs, in lower case. The
/// last ones are for Windows, where such files need no dot.
const TOP: [&str; 8] = [
    "library",
    "appdata",
    "applications",
    "bin",
    "vimfiles",
    "_netrc",
    "_vimrc",
    "_gvimrc",
];

/// The home folder and what in it is off limits.
#[derive(Debug)]
pub(crate) struct Home {
    /// Canonical.
    path: PathBuf,
    /// Known places of keys, settings, and programs. They may be missing,
    /// links, or outside the home folder.
    places: Vec<PathBuf>,
}

impl Home {
    /// The canonical home folder `path`, unless it is in one of `places` or
    /// holds one of `system`, which no one's own home does.
    pub(super) fn new(
        path: PathBuf,
        mut places: Vec<PathBuf>,
        system: impl IntoIterator<Item = PathBuf>,
    ) -> Result<Self, &'static str> {
        if path.parent().is_none() || !is_local(&path) {
            return Err(UNSAFE);
        }
        let homes = chain(&path).map_err(|_| UNSAFE)?;
        for place in system {
            match fs::canonicalize(&place).and_then(|place| chain(&place)) {
                Ok(place) if !contains(&homes, &place) => {}
                Err(error) if is_absent(&error) => {}
                _ => return Err(UNSAFE),
            }
        }
        places.extend(CREDENTIALS.iter().chain(&TOP).map(|name| path.join(name)));
        for place in &places {
            if let Some(place) = find(place).map_err(|_| UNSAFE)?
                && id(&place).is_ok_and(|id| homes.contains(&id))
            {
                return Err(UNSAFE);
            }
        }
        fs::read_dir(&path).map_err(|_| MISSING)?;
        Ok(Self { path, places })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the file tools may use the file at `path`, which passed the
    /// checks every root has and need not exist.
    pub(crate) fn check(&self, path: &str) -> Result<(), &'static str> {
        // First as it was asked for, which tells nothing about the disk.
        if is_private(Path::new(path)) {
            return Err(PROTECTED);
        }
        let real = resolve(&self.path.join(path)).map_err(|error| match error.kind() {
            ErrorKind::NotFound => "not found",
            ErrorKind::NotADirectory => "not a directory",
            ErrorKind::PermissionDenied => "permission denied",
            _ => "file access failed",
        })?;
        let inside = real.strip_prefix(&self.path).map_err(|_| PROTECTED)?;
        if is_private(inside) || self.is_protected(&real).map_err(|_| PROTECTED)? {
            return Err(PROTECTED);
        }
        Ok(())
    }

    /// Whether the resolved path `real` is one of the known places, or in
    /// one. They are looked up anew, as they may come and go meanwhile.
    fn is_protected(&self, real: &Path) -> io::Result<bool> {
        let mut ids = Vec::new();
        for path in real.ancestors() {
            match id(path) {
                Ok(id) => ids.push(id),
                Err(error) if error.kind() == ErrorKind::NotFound && path == real => {}
                Err(error) => return Err(error),
            }
        }
        let holds = |place: &Path| {
            id(place).is_ok_and(|id| ids.contains(&id)) || is_named_after(real, place)
        };
        for place in &self.places {
            if find(place)?.is_some_and(|place| holds(&place)) {
                return Ok(true);
            }
        }
        Ok(self.linked()?.iter().any(|place| holds(place)))
    }

    /// Where the links lead that stand for settings: these are often kept
    /// together in an ordinary folder.
    fn linked(&self) -> io::Result<Vec<PathBuf>> {
        let mut found = Vec::new();
        let hidden = CREDENTIALS.iter().filter(|name| name.starts_with('.'));
        for folder in std::iter::once("").chain(hidden.copied()) {
            let directory = self.path.join(folder);
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(error) if is_absent(&error) => continue,
                Err(error) => return Err(error),
            };
            for entry in entries {
                let entry = entry?;
                if entry.file_type()?.is_symlink()
                    && (!folder.is_empty() || is_private(Path::new(&entry.file_name())))
                    // A link that leads nowhere has nothing to protect.
                    && let Ok(target) = fs::read_link(entry.path())
                    && let Ok(target) = resolve(&directory.join(target))
                {
                    found.push(target);
                }
            }
        }
        Ok(found)
    }
}

/// The canonical `path`. Of one that does not exist, only its folder has to.
fn resolve(path: &Path) -> io::Result<PathBuf> {
    match (fs::canonicalize(path), path.parent(), path.file_name()) {
        (Err(error), Some(folder), Some(name)) if error.kind() == ErrorKind::NotFound => {
            Ok(fs::canonicalize(folder)?.join(name))
        }
        (resolved, ..) => resolved,
    }
}

/// Whether `path` is `place`, which may still have to be created, or a copy
/// or lock beside that file, such as `node.state.1.tmp`.
fn is_named_after(path: &Path, place: &Path) -> bool {
    let name = place.as_os_str().as_encoded_bytes();
    path.as_os_str()
        .as_encoded_bytes()
        .split_at_checked(name.len())
        .is_some_and(|(start, rest)| {
            start.eq_ignore_ascii_case(name)
                && (rest.is_empty() || rest[0] == b'.' && place.is_file())
        })
}

/// [`resolve`] for a place that need not be there.
fn find(place: &Path) -> io::Result<Option<PathBuf>> {
    match resolve(place) {
        Ok(place) => Ok(Some(place)),
        Err(error) if is_absent(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether the user's own programs cannot find anything there either.
fn is_absent(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::PermissionDenied
    )
}

/// Whether `path`, relative to the home folder, has a name that stands for
/// settings, keys, or programs.
fn is_private(path: &Path) -> bool {
    let mut names = path.iter().map(OsStr::to_string_lossy);
    let mut folder = String::new();
    let mut top = true;
    names.any(|name| {
        let name = name.to_ascii_lowercase();
        let private = name.trim_start_matches(is_ignored).starts_with('.')
            || name.ends_with(".app")
            || top && (TOP.contains(&name.as_str()) || name.starts_with("ntuser."))
            // PowerShell runs the profiles there. OneDrive may move Documents.
            || folder == "documents" && matches!(name.as_str(), "powershell" | "windowspowershell");
        top = false;
        folder = name;
        private
    })
}

/// Characters that HFS+ leaves out when it compares names.
fn is_ignored(c: char) -> bool {
    matches!(
        c,
        '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{206a}'..='\u{206f}' | '\u{feff}'
    )
}

#[cfg(test)]
mod tests {
    use super::{Home, PROTECTED, UNSAFE};
    use crate::ops::{Root, read, read_bytes, write};
    use std::fs;
    use std::path::{Path, PathBuf};

    /// An empty home folder `me`, by its canonical path, in a directory of
    /// its own.
    fn home() -> (tempfile::TempDir, PathBuf) {
        let around = tempfile::tempdir().expect("tempdir");
        let home = around.path().canonicalize().expect("canonical").join("me");
        fs::create_dir(&home).expect("home");
        (around, home)
    }

    fn root(home: &Path, places: &[PathBuf]) -> Root {
        Root::home(Home::new(home.to_owned(), places.to_vec(), []).expect("home folder"))
    }

    fn put(path: PathBuf) -> PathBuf {
        fs::create_dir_all(path.parent().expect("parent")).expect("folder");
        fs::write(&path, "secret").expect("file");
        path
    }

    /// Checks that no file operation reaches `path`, whether it is there.
    async fn refused(root: &Root, path: &str) {
        assert_eq!(read(root, path).await, Err(PROTECTED), "{path}");
        assert_eq!(read_bytes(root, path, 0, 1).await, Err(PROTECTED), "{path}");
        assert_eq!(write(root, path, "x").await, Err(PROTECTED), "{path}");
    }

    #[tokio::test]
    async fn bot_import_cannot_list_hidden_or_protected_home_sources() {
        let (_around, home) = home();
        let private = home.join("private");
        let root = root(&home, std::slice::from_ref(&private));
        for folder in [".hermes", ".openclaw", "Library", "private"] {
            put(home.join(folder).join("SOUL.md"));
            assert_eq!(
                crate::ops::list_bot_import(&root, folder, false).await,
                Err(PROTECTED)
            );
        }
    }

    #[tokio::test]
    async fn ordinary_files_are_read_and_written() {
        let (_around, home) = home();
        let root = root(&home, &[]);
        for path in [
            "notes.txt",
            "Documents/report.md",
            "code/library/bin/tool.rs",
            "code/applications/application.txt",
        ] {
            put(home.join(path));
            assert_eq!(read(&root, path).await, Ok("secret".to_owned()), "{path}");
            assert_eq!(
                read_bytes(&root, path, 1, 2).await,
                Ok((b"ec".to_vec(), 6)),
                "{path}"
            );
            write(&root, path, "new").await.expect("overwrite");
            assert_eq!(fs::read(home.join(path)).expect("file"), b"new", "{path}");
        }
        write(&root, "Documents/new.md", "x").await.expect("create");
        assert_eq!(read(&root, "missing.txt").await, Err("not found"));
        assert_eq!(write(&root, "missing/a", "x").await, Err("not found"));
        assert_eq!(read(&root, "notes.txt/a").await, Err("not a directory"));
    }

    #[tokio::test]
    async fn settings_keys_and_programs_are_off_limits() {
        let (_around, home) = home();
        let root = root(&home, &[]);
        for path in [
            ".zshrc",
            ".ssh/id_ed25519",
            "code/project/.env",
            "code/project/.git/hooks/pre-commit",
            "Library/LaunchAgents/a.plist",
            "Library/CloudStorage/drive/a.txt",
            "LIBRARY/a.txt",
            "AppData/Roaming/a.txt",
            "Applications/croffle.app/Contents/MacOS/croffle",
            "Desktop/croffle.app/Contents/MacOS/croffle",
            "Desktop/Other.APP/Contents/Info.plist",
            "bin/tool",
            "NTUSER.DAT",
            "_netrc",
            "Documents/PowerShell/profile.ps1",
            "OneDrive/Documents/WindowsPowerShell/profile.ps1",
            "\u{200c}.zshenv",
        ] {
            refused(&root, path).await;
            let file = put(home.join(path));
            refused(&root, path).await;
            assert_eq!(fs::read(file).expect("file"), b"secret", "{path}");
        }
    }

    #[tokio::test]
    async fn known_places_are_off_limits_wherever_they_are() {
        let (_around, home) = home();
        let kept = put(home.join("work/keys/token"));
        let file = home.join("work/kube.yaml");
        let root = root(&home, &[home.join("work/keys"), file]);
        refused(&root, "work/keys/token").await;
        refused(&root, "work/keys/new").await;
        // Not there yet, and then it is.
        refused(&root, "work/kube.yaml").await;
        refused(&root, "work/Kube.yaml").await;
        put(home.join("work/kube.yaml"));
        refused(&root, "work/kube.yaml").await;
        refused(&root, "work/kube.yaml.1.tmp").await;
        assert_eq!(fs::read(kept).expect("file"), b"secret");
        write(&root, "work/other", "x").await.expect("beside it");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn links_reveal_and_reach_nothing() {
        use std::os::unix::fs::symlink;
        let (_around, home) = home();
        let root = root(&home, &[]);
        put(home.join(".ssh/id"));
        put(home.join("dotfiles/zshrc"));
        put(home.join("dotfiles/fish/config.fish"));
        put(home.join("dotfiles/README"));
        fs::create_dir(home.join(".config")).expect("folder");
        // Settings kept in an ordinary folder, one of them not there.
        symlink("dotfiles/zshrc", home.join(".zshrc")).expect("link");
        symlink("dotfiles/profile", home.join(".profile")).expect("link");
        symlink("../dotfiles/fish", home.join(".config/fish")).expect("link");
        symlink(".loop", home.join(".loop")).expect("link");
        refused(&root, "dotfiles/zshrc").await;
        refused(&root, "dotfiles/profile").await;
        refused(&root, "dotfiles/fish/config.fish").await;
        assert!(!home.join("dotfiles/profile").exists());
        assert_eq!(
            read(&root, "dotfiles/README").await,
            Ok("secret".to_owned())
        );
        // Harmless names that lead to a hidden folder, and out of the home.
        symlink(".ssh", home.join("keys")).expect("link");
        symlink("/", home.join("disk")).expect("link");
        refused(&root, "keys/id").await;
        refused(&root, "disk/etc/hosts").await;
        // Every other link stays refused as in any root.
        symlink("dotfiles", home.join("plain")).expect("link");
        assert_eq!(
            read(&root, "plain/README").await,
            Err("symlinks are not allowed")
        );
        fs::hard_link(home.join(".ssh/id"), home.join("id")).expect("hard link");
        assert_eq!(
            read(&root, "id").await,
            Err("files with several hard links are not allowed")
        );
        assert!(write(&root, "id", "x").await.is_err());
        assert_eq!(fs::read(home.join(".ssh/id")).expect("file"), b"secret");
    }

    /// The names alone must not decide it.
    #[cfg(windows)]
    #[tokio::test]
    async fn short_names_do_not_get_around_it() {
        let (_around, home) = home();
        let root = root(&home, &[]);
        put(home.join(".sshkeys/id"));
        // A volume may be set not to make short names.
        if home.join("SSHKEY~1").exists() {
            refused(&root, "SSHKEY~1/id").await;
            refused(&root, "SSHKEY~1/new").await;
        }
    }

    #[test]
    fn a_home_that_is_not_one_users_own_is_refused() {
        let (around, home) = home();
        let new = |path: &Path, places: &[PathBuf], system: &[PathBuf]| {
            Home::new(path.to_owned(), places.to_vec(), system.to_vec()).err()
        };
        let around = around.path().canonicalize().expect("canonical");
        let disk = home.ancestors().last().expect("root");
        assert_eq!(new(&home, &[home.join("tools")], &[]), None);
        assert_eq!(new(disk, &[], &[]), Some(UNSAFE));
        for place in [&home, &around] {
            let places = std::slice::from_ref(place);
            assert_eq!(new(&home, places, &[]), Some(UNSAFE), "{place:?}");
        }
        let inside = std::slice::from_ref(&home);
        assert_eq!(new(&around, &[], inside), Some(UNSAFE));
        assert_eq!(new(&home, &[], &[around, home.join("missing")]), None);
    }
}
