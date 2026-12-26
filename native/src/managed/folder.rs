//! Whether the user's home folder may be shared.
//!
//! The linked node shares that folder and no other. It limits file access
//! only: commands can reach all that the user can. The node knows the home
//! folder by its canonical path and leaves the keys, settings, and programs in
//! it out of every file access. So it must be the folder of one user, and not
//! itself be in a place for such things. The node checks what it gets again.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use super::FOLDER;

/// Keeps the record below the Windows store's limit of 1280 characters.
const MAX_CHARS: usize = 512;

/// Where programs keep keys below the home folder. Any of these may be a link
/// to a folder that the home folder is in.
const CREDENTIALS: [&str; 14] = [
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".kube",
    ".docker",
    ".config",
    ".local",
    ".codex",
    ".claude",
    "Library/Application Support",
    "Library/Keychains",
    "AppData/Local",
    "AppData/Roaming",
];

/// Folders that hold keys wherever they are, such as in a backup.
const CREDENTIAL_NAMES: [&str; 6] = [".ssh", ".gnupg", ".aws", ".azure", ".kube", ".docker"];

/// Variables that move such folders, or name Windows' own. They can only rule
/// the home folder out.
const VARIABLES: [&str; 14] = [
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
    "GNUPGHOME",
    "CARGO_HOME",
    "CODEX_HOME",
    "CLAUDE_CONFIG_DIR",
    "APPDATA",
    "LOCALAPPDATA",
    "SystemRoot",
    "ProgramData",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
];

/// Settings, programs, and devices of the system.
const SYSTEM: &[&str] = if cfg!(unix) {
    &[
        "/Applications",
        "/Library",
        "/System",
        "/bin",
        "/dev",
        "/etc",
        "/opt",
        "/proc",
        "/sbin",
        "/sys",
        "/usr",
    ]
} else {
    &[]
};

/// Folders for the home folders of all users, or for files of all of them. On
/// Windows, `PUBLIC` names one.
const SHARED: &[&str] = if cfg!(unix) {
    &["/Users", "/Users/Shared", "/home"]
} else {
    &[]
};

/// The path of `home` without links, if it may be shared. `program` is the
/// bundled node.
pub(super) fn usable_home(home: &Path, program: &Path) -> Result<String, &'static str> {
    let places = VARIABLES
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from);
    usable_home_in(home, program, places)
}

fn usable_home_in(
    home: &Path,
    program: &Path,
    places: impl IntoIterator<Item = PathBuf>,
) -> Result<String, &'static str> {
    let home = fs::canonicalize(home).map_err(|_| FOLDER)?;
    if holds_more_than_one_home(&home) {
        return Err(FOLDER);
    }
    let programs = [Some(program.to_owned()), std::env::current_exe().ok()];
    let protected = places
        .into_iter()
        .filter(|path| path.is_absolute())
        .chain(SYSTEM.iter().map(PathBuf::from))
        // Replacing the app's programs would run code.
        .chain(programs.iter().flatten().filter_map(|path| installed(path)));
    check(&home, protected)
}

/// Whether the canonical `home` cannot be the folder of one user, as when a
/// variable is set wrong: parts of the system or the folders of other users
/// are in it.
fn holds_more_than_one_home(home: &Path) -> bool {
    let public = if cfg!(windows) {
        std::env::var_os("PUBLIC").map(PathBuf::from)
    } else {
        None
    };
    SYSTEM
        .iter()
        .chain(SHARED)
        .map(PathBuf::from)
        .chain(public)
        .filter_map(|path| fs::canonicalize(path).ok())
        .any(|path| path.starts_with(home))
}

/// What the app was installed as: its bundle on macOS, else the directory of
/// its programs.
fn installed(program: &Path) -> Option<PathBuf> {
    // A link would lead to the programs elsewhere.
    let program = fs::canonicalize(program).unwrap_or_else(|_| program.to_owned());
    let directory = program.parent()?;
    let bundle = directory
        .ends_with("Contents/MacOS")
        .then(|| directory.ancestors().nth(2))
        .flatten();
    Some(bundle.unwrap_or(directory).to_owned())
}

/// The canonical `home` as the user knows it, unless it is in one of the
/// `protected` places or in one for keys. That such places are in it is fine:
/// the node leaves them out.
fn check(
    home: &Path,
    protected: impl IntoIterator<Item = PathBuf>,
) -> Result<String, &'static str> {
    let shown = plain(home).ok_or(FOLDER)?;
    if home.parent().is_none()
        || shown.encode_utf16().count() > MAX_CHARS
        || shown.chars().any(char::is_control)
        || home
            .ancestors()
            .filter_map(Path::file_name)
            .any(|name| is_credentials(&name.to_string_lossy()))
    {
        return Err(FOLDER);
    }
    // The home folder itself and everything above it.
    let folders: Vec<Id> = home
        .ancestors()
        .map(id)
        .collect::<io::Result<_>>()
        .map_err(|_| FOLDER)?;
    let credentials = CREDENTIALS.iter().map(|name| home.join(name));
    for path in credentials.chain(protected) {
        let path = match fs::canonicalize(path) {
            Ok(path) => path,
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                continue;
            }
            Err(_) => return Err(FOLDER),
        };
        if folders.contains(&id(&path).map_err(|_| FOLDER)?) {
            return Err(FOLDER);
        }
    }
    // On macOS this may ask the user for access, now rather than at the
    // first task. Fails for anything but a folder.
    fs::read_dir(home).map_err(|_| FOLDER)?;
    Ok(shown)
}

fn is_credentials(name: &str) -> bool {
    CREDENTIAL_NAMES
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
}

/// The canonical `path` as the user knows it: on Windows without the prefix
/// `\\?\`. `None` for a network share there, whose paths cannot be compared,
/// and for a path that is not Unicode.
fn plain(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    #[cfg(windows)]
    let text = {
        use std::path::{Component, Prefix};
        match path.components().next()? {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::VerbatimDisk(_) => text.strip_prefix(r"\\?\")?,
                Prefix::Disk(_) => text,
                _ => return None,
            },
            _ => return None,
        }
    };
    Some(text.to_owned())
}

/// What tells directories apart. On Unix not the path, as one directory may
/// have several: in another letter case, through a firmlink, or bind-mounted.
#[cfg(unix)]
type Id = (u64, u64);

/// Canonical Windows paths have the case and long names of the disk.
#[cfg(not(unix))]
type Id = PathBuf;

#[cfg(unix)]
fn id(path: &Path) -> io::Result<Id> {
    use std::os::unix::fs::MetadataExt as _;
    let metadata = fs::metadata(path)?;
    Ok((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn id(path: &Path) -> io::Result<Id> {
    Ok(path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A home folder `me` in an otherwise empty directory, whose canonical
    /// path is returned as well.
    fn home() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let directory = tempfile::tempdir().expect("directory");
        let around = directory.path().canonicalize().expect("canonical");
        let home = make(around.join("me"));
        (directory, around, home)
    }

    fn make(path: PathBuf) -> PathBuf {
        fs::create_dir_all(&path).expect("directory");
        path
    }

    /// The canonical `home` as it is shared.
    fn shared(home: &Path) -> Result<String, &'static str> {
        Ok(plain(home).expect("local path"))
    }

    #[test]
    fn the_home_folder_may_hold_keys_and_the_app() {
        let (_directory, around, home) = home();
        for name in CREDENTIALS {
            make(home.join(name));
        }
        let programs = make(home.join("Applications/croffle.app/Contents/MacOS"));
        let program = programs.join("croffle-node");
        fs::write(&program, "").expect("program");
        // Windows usually puts the test's temporary folder inside the real
        // LOCALAPPDATA. The simulated profile has its own AppData instead.
        let local = home.join("AppData/Local");
        assert_eq!(usable_home_in(&home, &program, [local]), shared(&home));
        assert_eq!(usable_home_in(&home, &program, [around]), Err(FOLDER));
    }

    #[test]
    fn a_home_folder_that_is_not_one_users_own_is_refused() {
        let (_directory, around, home) = home();
        let program = around.join("app/croffle-node");
        let root = home.ancestors().last().expect("root");
        let reserved = SHARED.iter().chain(SYSTEM).map(Path::new);
        for wrong in std::iter::once(root).chain(reserved) {
            assert_eq!(usable_home(wrong, &program), Err(FOLDER), "{wrong:?}");
        }
    }

    #[test]
    fn a_home_folder_in_a_protected_place_is_refused() {
        let (_directory, around, home) = home();
        for protected in [&around, &home] {
            let checked = check(&home, [protected.clone()]);
            assert_eq!(checked, Err(FOLDER), "{protected:?}");
        }
        let beside = make(around.join("beside"));
        assert_eq!(check(&home, [beside]), shared(&home));

        let backup = make(around.join("backup/.AWS/me"));
        assert_eq!(check(&backup, []), Err(FOLDER));

        let bundle = around.join("croffle.app");
        let program = make(bundle.join("Contents/MacOS")).join("croffle-node");
        fs::write(&program, "").expect("program");
        let inside = make(bundle.join("Contents/Resources/me"));
        assert_eq!(usable_home_in(&inside, &program, []), Err(FOLDER));
    }

    #[test]
    fn only_an_existing_folder_is_usable() {
        let (_directory, around, home) = home();
        let program = around.join("app/croffle-node");
        let file = home.join("file");
        fs::write(&file, "").expect("file");
        for wrong in [home.join("missing"), file] {
            assert_eq!(usable_home(&wrong, &program), Err(FOLDER), "{wrong:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_cannot_be_stored_or_shown_is_refused() {
        let (_directory, around, _home) = home();
        let long = "a".repeat(200);
        for name in [format!("{long}/{long}/{long}"), "me\n".to_owned()] {
            let home = make(around.join(name));
            assert_eq!(check(&home, []), Err(FOLDER), "{home:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_do_not_hide_what_is_shared() {
        use std::os::unix::fs::symlink;

        let (_directory, around, home) = home();
        let program = around.join("app/croffle-node");
        // Shared by its real path.
        let link = around.join("link");
        symlink(&home, &link).expect("link");
        assert_eq!(usable_home(&link, &program), shared(&home));

        // Programs keep their keys around the home folder.
        symlink(&around, home.join(".config")).expect("link");
        assert_eq!(usable_home(&home, &program), Err(FOLDER));
    }
}
