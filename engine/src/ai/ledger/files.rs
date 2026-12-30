//! Opens files a CLI keeps in its own profile. The engine takes counts and
//! model names from them, and nothing else leaves their readers.

use std::fs::{self, File};
use std::path::{Component, Path, PathBuf};

use rustix::fs::{Mode, OFlags};

/// The regular file `inner` of the profile `home`; `None` if it is not there
/// or any step on the way is a link.
pub(in crate::ai) fn open(home: &Path, inner: &Path) -> Option<File> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let mut at = rustix::fs::open(home, flags | OFlags::DIRECTORY, Mode::empty()).ok()?;
    let mut steps = inner.components().peekable();
    while let Some(step) = steps.next() {
        let Component::Normal(name) = step else {
            return None;
        };
        let kind = if steps.peek().is_some() {
            OFlags::DIRECTORY
        } else {
            OFlags::empty()
        };
        at = rustix::fs::openat(&at, name, flags | kind, Mode::empty()).ok()?;
    }
    let file = File::from(at);
    file.metadata().ok()?.is_file().then_some(file)
}

/// `path`, as the CLI named it, within `home`; `None` if it is elsewhere. The
/// CLI may have resolved links that lead to its profile.
pub(in crate::ai) fn within(home: &Path, path: &Path) -> Option<PathBuf> {
    if let Ok(inner) = path.strip_prefix(home) {
        return Some(inner.to_owned());
    }
    let inner = path.strip_prefix(fs::canonicalize(home).ok()?).ok()?;
    Some(inner.to_owned())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn only_real_files_of_the_profile_open() {
        let root = tempfile::tempdir().expect("directory");
        let home = root.path().join("home");
        fs::create_dir_all(home.join("projects/work")).expect("profile");
        fs::write(home.join("projects/work/a"), "x").expect("file");
        fs::write(root.path().join("secret"), "x").expect("file outside");
        symlink(root.path().join("secret"), home.join("projects/work/link")).expect("link");
        symlink("work", home.join("projects/other")).expect("link");
        let opens = |inner: &str| open(&home, Path::new(inner)).is_some();
        assert!(opens("projects/work/a"));
        for refused in [
            "projects/work/link",
            "projects/other/a",
            "projects/work",
            "projects/work/none",
            "../secret",
            "",
        ] {
            assert!(!opens(refused), "{refused}");
        }

        let alias = root.path().join("alias");
        symlink(&home, &alias).expect("link");
        let inner = Some(PathBuf::from("a"));
        let real = fs::canonicalize(&home).expect("real path");
        assert_eq!(within(&alias, &alias.join("a")), inner);
        assert_eq!(within(&alias, &real.join("a")), inner);
        assert_eq!(within(&home, &root.path().join("secret")), None);
    }
}
