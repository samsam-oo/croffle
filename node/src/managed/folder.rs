//! The protected home folder shared by both kinds of node, and checks for
//! ordinary folders from earlier desktop setups.
//!
//! The node's file tools can read and replace every file below the folder, so
//! a folder that reaches keys, settings, or programs would give the engine
//! more than files. The app checks the user's choice too; this check holds
//! whatever it passes on. The one exception is the user's home folder, by
//! its canonical path: it may be shared, but [`Home`] then keeps the file
//! tools away from what is not the user's own files.

use std::env;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use super::home::Home;
use crate::ops::Root;
use crate::paths::{STATE_ENV, own_files};

pub(super) const MISSING: &str = "the shared folder is missing or cannot be opened";
pub(super) const UNSAFE: &str = "the shared folder holds more than your home folder, reaches \
                                 settings or programs, or is a link; choose your home folder or \
                                 an ordinary one";

/// Where programs keep keys below the home folder. Hidden folders and the
/// like are refused by name too (see [`is_personal`]); these also count when
/// they are links to somewhere else.
pub(super) const CREDENTIALS: [&str; 13] = [
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".kube",
    ".docker",
    ".config",
    ".codex",
    ".claude",
    "Library/Application Support",
    "Library/Keychains",
    "AppData/Local",
    "AppData/Roaming",
];

/// Variables that move such folders, or name Windows' own. They only ever
/// rule out more folders.
const VARIABLES: [&str; 12] = [
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "GNUPGHOME",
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

/// More variables that name keys, settings, or programs. They count only in
/// a shared home folder: ones chosen earlier must stay usable.
const HOME_VARIABLES: [&str; 21] = [
    "XDG_STATE_HOME",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "KUBECONFIG",
    "AWS_CONFIG_FILE",
    "AWS_SHARED_CREDENTIALS_FILE",
    "AZURE_CONFIG_DIR",
    "CLOUDSDK_CONFIG",
    "GOOGLE_APPLICATION_CREDENTIALS",
    "DOCKER_CONFIG",
    "GH_CONFIG_DIR",
    "GIT_CONFIG_GLOBAL",
    "NETRC",
    "NPM_CONFIG_USERCONFIG",
    "PASSWORD_STORE_DIR",
    "PYTHONSTARTUP",
    "BASH_ENV",
    "CROFFLE_BROWSER_PROFILES",
    "CROFFLE_CUA_DRIVER",
    "CROFFLE_AGENT_BROWSER",
    "AGENT_BROWSER_EXECUTABLE_PATH",
];

/// Variables for folders that a home folder is beside or apart from.
const SYSTEM_VARIABLES: [&str; 4] = ["SystemRoot", "ProgramData", "ProgramFiles", "PUBLIC"];

/// Where the home folders of all users are.
#[cfg(unix)]
const HOMES: &[&str] = &["/Users", "/home"];
#[cfg(not(unix))]
const HOMES: &[&str] = &[];

/// Settings, programs, and devices of the system.
#[cfg(unix)]
const SYSTEM: &[&str] = &[
    "/Applications",
    "/Library",
    "/System",
    "/bin",
    "/dev",
    "/etc",
    "/opt/homebrew",
    "/proc",
    "/sbin",
    "/sys",
    "/usr",
];
#[cfg(not(unix))]
const SYSTEM: &[&str] = &[];

/// A standalone node always uses the protected home, even if the state
/// file, and so the node's other files beside it, was explicitly placed among
/// the user's ordinary files.
pub(crate) fn standalone_home(state: &Path) -> Result<Root, &'static str> {
    let home = canonical_home().map_err(|_| "could not locate the user's home folder")?;
    share_home(home, own_files(state.to_owned()))
        .map_err(|_| "the user's home folder cannot be opened or is unsafe to share")
}

/// The folder named by the desktop app, by its canonical path.
pub(super) fn check(folder: &Path) -> Result<Root, &'static str> {
    let home = canonical_home()?;
    if !is_exactly(folder, &home) {
        return check_in(folder, &home, protected()?).map(Root::new);
    }
    share_home(home, named(&[STATE_ENV]).flat_map(own_files))
}

fn canonical_home() -> Result<PathBuf, &'static str> {
    env::home_dir()
        .filter(|home| home.is_absolute())
        .ok_or(UNSAFE)?
        .canonicalize()
        .map_err(|_| UNSAFE)
}

fn protected() -> Result<impl Iterator<Item = PathBuf>, &'static str> {
    let program = env::current_exe().map_err(|_| UNSAFE)?;
    let program = program.canonicalize().map_err(|_| UNSAFE)?;
    Ok(named(&VARIABLES)
        .chain(SYSTEM.iter().map(PathBuf::from))
        // Replacing the app's programs would run code.
        .chain(program.parent().map(Path::to_owned)))
}

fn share_home(
    home: PathBuf,
    state: impl IntoIterator<Item = PathBuf>,
) -> Result<Root, &'static str> {
    let places = protected()?
        .chain(state)
        .chain(named(&HOME_VARIABLES))
        .chain(programs_in(&home))
        .collect();
    let apart = SYSTEM
        .iter()
        .map(PathBuf::from)
        .chain(HOMES.iter().map(PathBuf::from))
        .chain(named(&SYSTEM_VARIABLES));
    Home::new(home, places, apart).map(Root::home)
}

/// The absolute paths in the environment `variables`, some of which may hold
/// a list.
fn named(variables: &[&str]) -> impl Iterator<Item = PathBuf> {
    variables
        .iter()
        .filter_map(env::var_os)
        .flat_map(|value| {
            let mut paths: Vec<_> = env::split_paths(&value).collect();
            // A single path may contain the separator.
            paths.push(PathBuf::from(value));
            paths
        })
        .filter(|path| path.is_absolute())
}

/// The folders in the canonical `home` from which programs are run by name.
fn programs_in(home: &Path) -> Vec<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path)
        .filter(|folder| folder.is_absolute() && is_local(folder))
        .filter_map(|folder| fs::canonicalize(folder).ok())
        .filter(|folder| folder.starts_with(home))
        .collect()
}

/// Whether `folder` is spelled just like the `canonical` path, on Windows
/// also without its prefix `\\?\`. Any other way to it may be a link.
fn is_exactly(folder: &Path, canonical: &Path) -> bool {
    let plain = canonical
        .to_str()
        .and_then(|path| path.strip_prefix(r"\\?\"));
    folder.as_os_str() == canonical.as_os_str()
        || plain.is_some_and(|path| folder.as_os_str() == path)
}

fn check_in(
    folder: &Path,
    home: &Path,
    protected: impl IntoIterator<Item = PathBuf>,
) -> Result<PathBuf, &'static str> {
    if !folder.is_absolute() {
        return Err(UNSAFE);
    }
    let metadata = fs::symlink_metadata(folder).map_err(|_| MISSING)?;
    // On Windows a junction counts as a link here as well.
    if metadata.is_symlink() {
        return Err(UNSAFE);
    }
    if !metadata.is_dir() {
        return Err(MISSING);
    }
    let root = fs::canonicalize(folder).map_err(|_| MISSING)?;
    if root.parent().is_none() || !is_local(&root) {
        return Err(UNSAFE);
    }
    let folders = chain(&root).map_err(|_| UNSAFE)?;
    let home = fs::canonicalize(home).map_err(|_| UNSAFE)?;
    let homes = chain(&home).map_err(|_| UNSAFE)?;
    if contains(&folders, &homes) {
        return Err(UNSAFE);
    }
    // How many levels below the home folder, if it is there at all.
    if let Some(depth) = folders.iter().position(|id| Some(id) == homes.first()) {
        let mut names: Vec<_> = root
            .ancestors()
            .take(depth)
            .filter_map(Path::file_name)
            .map(|name| name.to_string_lossy())
            .collect();
        let first = names.pop().unwrap_or_default();
        if is_personal(&first, names.pop().as_deref()) {
            return Err(UNSAFE);
        }
    }
    let credentials = CREDENTIALS.iter().map(|name| home.join(name));
    for path in credentials.chain(protected) {
        let path = match fs::canonicalize(path) {
            Ok(path) => path,
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                continue;
            }
            Err(_) => return Err(UNSAFE),
        };
        let other = chain(&path).map_err(|_| UNSAFE)?;
        if contains(&folders, &other) || contains(&other, &folders) {
            return Err(UNSAFE);
        }
    }
    // On macOS this may ask the user for access, now rather than at the
    // first task.
    fs::read_dir(&root).map_err(|_| MISSING)?;
    Ok(root)
}

/// Whether the entry `first` of the home folder, or `second` in it, is where
/// programs keep keys and settings rather than the user's own files.
fn is_personal(first: &str, second: Option<&str>) -> bool {
    /// Folders in `~/Library` that hold cloud drives.
    const DRIVES: [&str; 2] = ["CloudStorage", "Mobile Documents"];
    let drive =
        second.is_some_and(|name| DRIVES.iter().any(|drive| name.eq_ignore_ascii_case(drive)));
    first.starts_with('.')
        || first.eq_ignore_ascii_case("AppData")
        || (first.eq_ignore_ascii_case("Library") && !drive)
}

/// Whether the canonical `path` is on a drive of this computer rather than
/// on a network share or a device, whose paths cannot be compared.
#[cfg(windows)]
pub(super) fn is_local(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    )
}

#[cfg(not(windows))]
pub(super) fn is_local(_: &Path) -> bool {
    true
}

/// What tells directories apart. On Unix not the path, as one directory may
/// have several: in another letter case, through a firmlink, or bind-mounted.
#[cfg(unix)]
pub(super) type Id = (u64, u64);

/// Canonical Windows paths have the case and long names of the disk.
#[cfg(not(unix))]
pub(super) type Id = PathBuf;

#[cfg(unix)]
pub(super) fn id(path: &Path) -> io::Result<Id> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::metadata(path)?;
    Ok((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
pub(super) fn id(path: &Path) -> io::Result<Id> {
    Ok(path.to_owned())
}

/// The canonical `path` itself and everything above it, in that order.
pub(super) fn chain(path: &Path) -> io::Result<Vec<Id>> {
    path.ancestors().map(id).collect()
}

/// Whether the folder of the chain `outer` is that of `inner` or above it.
pub(super) fn contains(outer: &[Id], inner: &[Id]) -> bool {
    outer.first().is_some_and(|id| inner.contains(id))
}

#[cfg(test)]
mod tests {
    use super::{MISSING, UNSAFE, check_in, is_exactly};
    use std::fs;
    use std::path::{Path, PathBuf};

    /// A home folder `me` with an empty `parent` around it.
    fn home() -> (tempfile::TempDir, PathBuf) {
        let parent = tempfile::tempdir().expect("tempdir");
        let home = parent.path().join("me");
        fs::create_dir(&home).expect("home");
        (parent, home)
    }

    fn make(path: PathBuf) -> PathBuf {
        fs::create_dir_all(&path).expect("directory");
        path
    }

    fn checked(folder: &Path, home: &Path) -> Result<PathBuf, &'static str> {
        check_in(folder, home, [])
    }

    #[test]
    fn ordinary_folders_are_accepted_by_their_canonical_path() {
        let (parent, home) = home();
        make(home.join(".ssh"));
        for folder in [
            home.join("croffle-work"),
            home.join("Documents/notes"),
            home.join("code/project/.config"),
            home.join("Library/CloudStorage/drive"),
            home.join("Library/Mobile Documents/docs"),
            parent.path().join("shared"),
        ] {
            let folder = make(folder);
            assert_eq!(
                checked(&folder, &home),
                Ok(folder.canonicalize().expect("canonical")),
                "{folder:?}"
            );
        }
        let around = make(home.join("a")).join("../croffle-work");
        assert_eq!(
            checked(&around, &home),
            Ok(home.join("croffle-work").canonicalize().expect("canonical"))
        );
    }

    #[test]
    fn home_and_what_programs_keep_there_are_refused() {
        let (parent, home) = home();
        for folder in [
            home.clone(),
            parent.path().to_owned(),
            home.ancestors().last().expect("root").to_owned(),
            home.join(".ssh"),
            home.join(".config/croffle"),
            home.join(".unknown/deep/folder"),
            home.join("Library"),
            home.join("Library/Application Support/croffle"),
            home.join("library/Preferences"),
            home.join("AppData/Local/croffle"),
            home.join("appdata/Other"),
        ] {
            let folder = make(folder);
            assert_eq!(checked(&folder, &home), Err(UNSAFE), "{folder:?}");
        }
        let inside = make(home.join("work")).join("..");
        assert_eq!(checked(&inside, &home), Err(UNSAFE));
        assert_eq!(checked(Path::new("work"), &home), Err(UNSAFE));
        assert_eq!(checked(&home.join("work"), &home.join("gone")), Err(UNSAFE));
    }

    #[test]
    fn only_the_canonical_spelling_is_the_home_folder() {
        let home = Path::new("/Users/me");
        assert!(is_exactly(home, home));
        for other in [
            "/Users/me/",
            "/users/me",
            "/Users/me/.",
            "/Users/me/a/..",
            "/Users",
        ] {
            assert!(!is_exactly(Path::new(other), home), "{other}");
        }
        let verbatim = Path::new(r"\\?\C:\Users\me");
        assert!(is_exactly(verbatim, verbatim));
        assert!(is_exactly(Path::new(r"C:\Users\me"), verbatim));
        assert!(!is_exactly(Path::new(r"C:\Users\ME"), verbatim));
        assert!(!is_exactly(Path::new(r"\\.\C:\Users\me"), verbatim));
    }

    #[test]
    fn protected_folders_are_refused_from_both_sides() {
        let (parent, home) = home();
        let tools = make(parent.path().join("tools/bin"));
        let inside = make(tools.join("plugins"));
        let beside = make(parent.path().join("tools/work"));
        let above = parent.path().join("tools");
        let gone = parent.path().join("gone");
        let check = |folder: &Path| check_in(folder, &home, [gone.clone(), tools.clone()]);
        for folder in [&tools, &inside, &above] {
            assert_eq!(check(folder), Err(UNSAFE), "{folder:?}");
        }
        assert!(check(&beside).is_ok());
    }

    #[test]
    fn missing_folders_and_files_are_refused() {
        let (_parent, home) = home();
        let file = home.join("file");
        fs::write(&file, "x").expect("file");
        assert_eq!(checked(&file, &home), Err(MISSING));
        assert_eq!(checked(&home.join("gone"), &home), Err(MISSING));
    }

    #[cfg(unix)]
    #[test]
    fn links_hide_nothing() {
        use std::os::unix::fs::symlink;
        let (parent, home) = home();
        // A link itself, even to a good folder.
        let work = make(home.join("work"));
        let link = home.join("link");
        symlink(&work, &link).expect("symlink");
        assert_eq!(checked(&link, &home), Err(UNSAFE));
        // A path through a link into a refused folder.
        make(home.join(".config/app"));
        let through = home.join("through");
        symlink(home.join(".config"), &through).expect("symlink");
        assert_eq!(checked(&through.join("app"), &home), Err(UNSAFE));
        // Keys kept elsewhere, linked from their usual place.
        let dotfiles = make(parent.path().join("dotfiles"));
        let keys = make(dotfiles.join("keys"));
        symlink(&keys, home.join(".ssh")).expect("symlink");
        for folder in [&dotfiles, &keys] {
            assert_eq!(checked(folder, &home), Err(UNSAFE), "{folder:?}");
        }
        // The home folder reached through another path.
        let alias = parent.path().join("alias");
        symlink(&home, &alias).expect("symlink");
        assert_eq!(checked(&home, &alias), Err(UNSAFE));
        assert!(checked(&alias.join("work"), &home).is_ok());
    }
}
