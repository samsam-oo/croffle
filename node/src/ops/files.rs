//! File reads and writes confined to the operator's root directory. See the
//! parent module for the trust model.

pub(super) mod bot_import;
mod hermes;
mod hermes_journal;
mod hermes_vfs;

use std::io::{self, Read, Write};

use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt, OpenOptionsSyncExt};
use cap_std::ambient_authority;
use cap_std::fs::{Dir, Metadata, OpenOptions};

use super::{MAX_OUTPUT, Root};

const MAX_PATH: usize = 1024;
const MAX_NAME: usize = 255;
const MAX_DEPTH: usize = 32;
const MAX_RAW_DB: u64 = 64 * 1024 * 1024;

/// Accepts only relative paths of portable names separated by `/`: no empty,
/// `.`, or `..` components, no drive, stream, or Windows device names, no
/// backslashes, wildcards, or control characters, and no trailing dots or
/// spaces (which Windows would silently strip).
pub(super) fn validate(path: &str) -> Result<(), &'static str> {
    if path.is_empty() || path.len() > MAX_PATH {
        return Err("invalid path");
    }
    if path.starts_with('/') {
        return Err("absolute paths are not allowed");
    }
    let mut depth = 0;
    for name in path.split('/') {
        depth += 1;
        if name == ".." {
            return Err("parent directory references are not allowed");
        }
        if depth > MAX_DEPTH || !portable(name) {
            return Err("invalid path");
        }
    }
    Ok(())
}

fn portable(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.ends_with(['.', ' '])
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        && !device(name)
}

/// Windows device names, which refer to devices in every directory and with
/// any extension.
fn device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let upper = stem.to_ascii_uppercase();
    match upper.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" => true,
        _ => {
            let mut chars = upper.chars();
            let prefix: String = chars.by_ref().take(3).collect();
            let digit = chars.next();
            (prefix == "COM" || prefix == "LPT")
                && chars.next().is_none()
                && digit.is_some_and(|d| matches!(d, '0'..='9' | '¹' | '²' | '³'))
        }
    }
}

/// Reads a bounded byte range from a validated path. The caller has run [`validate`].
pub(super) fn read_bytes(
    root: &Root,
    path: &str,
    offset: u64,
    length: usize,
) -> Result<(Vec<u8>, u64), &'static str> {
    let (dir, name) = parent(root, path)?;
    chunk(&dir, name, offset, length, |journal| {
        if let Some(home) = &root.home {
            let prefix = &path[..path.len() - name.len()];
            home.check(&format!("{prefix}{journal}"))?;
        }
        Ok(())
    })
}

fn chunk(
    dir: &Dir,
    name: &str,
    offset: u64,
    length: usize,
    check: impl Fn(&str) -> Result<(), &'static str>,
) -> Result<(Vec<u8>, u64), &'static str> {
    if ["state.db-wal", "state.db-journal", "state.db-shm"]
        .iter()
        .any(|sidecar| name.eq_ignore_ascii_case(sidecar))
    {
        return Err("invalid bot import source");
    }
    regular(&dir.symlink_metadata(name).map_err(fault)?)?;
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No).nonblock(true);
    let mut file = dir.open_with(name, &options).map_err(fault)?;
    let meta = file.metadata().map_err(fault)?;
    single(&meta)?;
    check_size(name, meta.len())?;
    let before = if name.eq_ignore_ascii_case("state.db") {
        Some(raw_stamp(dir, &meta, &check)?)
    } else {
        None
    };
    if offset > meta.len() {
        return Err("invalid file offset");
    }
    use std::io::Seek;
    file.seek(io::SeekFrom::Start(offset)).map_err(fault)?;
    let remaining = usize::try_from(meta.len() - offset).unwrap_or(usize::MAX);
    let mut bytes = Vec::with_capacity(length.min(remaining));
    file.take(u64::try_from(length.min(remaining)).unwrap_or(u64::MAX))
        .read_to_end(&mut bytes)
        .map_err(fault)?;
    if let Some(before) = before {
        let after = dir.symlink_metadata(name).map_err(fault)?;
        single(&after)?;
        if before != raw_stamp(dir, &after, &check)? || bytes.len() != length.min(remaining) {
            return Err("state.db has an active journal");
        }
    }
    Ok((bytes, meta.len()))
}

fn check_size(name: &str, size: u64) -> Result<(), &'static str> {
    if name == "state.db" {
        if size > MAX_RAW_DB {
            return Err("state.db is larger than 64 MiB");
        }
    } else if size > 10 * 1024 * 1024 {
        return Err("file is larger than 10 MiB");
    }
    Ok(())
}

#[derive(PartialEq)]
struct FileStamp {
    dev: u64,
    ino: u64,
    size: u64,
    modified: cap_std::time::SystemTime,
}

impl FileStamp {
    fn new(meta: &Metadata) -> Result<Self, &'static str> {
        Ok(Self {
            dev: meta.dev(),
            ino: meta.ino(),
            size: meta.len(),
            modified: meta.modified().map_err(fault)?,
        })
    }
}

/// Raw chunks can't include changes from a WAL. Only the explicit history
/// projection may open sidecars; here require them absent or empty.
fn raw_stamp(
    dir: &Dir,
    meta: &Metadata,
    check: &impl Fn(&str) -> Result<(), &'static str>,
) -> Result<(FileStamp, [Option<FileStamp>; 2]), &'static str> {
    let empty = |journal: &str| match dir.symlink_metadata(journal) {
        Ok(meta) if meta.len() == 0 && single(&meta).is_ok() && check(journal).is_ok() => {
            FileStamp::new(&meta).map(Some)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        _ => Err("state.db has an active journal"),
    };
    Ok((
        FileStamp::new(meta)?,
        [empty("state.db-wal")?, empty("state.db-journal")?],
    ))
}

/// Reads a file of a validated path. The caller has run [`validate`].
pub(super) fn read(root: &Root, path: &str) -> Result<String, &'static str> {
    let (dir, name) = parent(root, path)?;
    regular(&dir.symlink_metadata(name).map_err(fault)?)?;
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No).nonblock(true);
    let file = dir.open_with(name, &options).map_err(fault)?;
    let meta = file.metadata().map_err(fault)?;
    single(&meta)?;
    let limit = u64::try_from(MAX_OUTPUT).map_err(|_| "file access failed")?;
    if meta.len() > limit {
        return Err("file is larger than 12 KiB");
    }
    let mut bytes = Vec::new();
    // One byte past the limit detects a file that grew after the check.
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(fault)?;
    if bytes.len() > MAX_OUTPUT {
        return Err("file is larger than 12 KiB");
    }
    String::from_utf8(bytes).map_err(|_| "file is not valid UTF-8")
}

/// Creates or replaces a file of a validated path with at most
/// [`MAX_OUTPUT`] bytes. The caller has run [`validate`] and checked the size.
pub(super) fn write(root: &Root, path: &str, content: &str) -> Result<String, &'static str> {
    let (dir, name) = parent(root, path)?;
    match dir.symlink_metadata(name) {
        Ok(meta) => regular(&meta)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(fault(error)),
    }
    let mut options = OpenOptions::new();
    options
        .write(true)
        .create(true)
        .truncate(false)
        .follow(FollowSymlinks::No)
        .nonblock(true);
    let mut file = dir.open_with(name, &options).map_err(fault)?;
    // Truncate only after the opened handle proved to be a single-link
    // regular file.
    single(&file.metadata().map_err(fault)?)?;
    file.set_len(0).map_err(fault)?;
    file.write_all(content.as_bytes()).map_err(fault)?;
    Ok(format!("wrote {} bytes to {path}", content.len()))
}

/// Opens the directory holding the last component, refusing a symlink at
/// every step, and returns it with the file name.
fn parent<'a>(root: &Root, path: &'a str) -> Result<(Dir, &'a str), &'static str> {
    if let Some(home) = &root.home {
        home.check(path)?;
    }
    let (parents, name) = path.rsplit_once('/').unwrap_or(("", path));
    Ok((directory(root, parents)?, name))
}

/// The caller has validated the path and applied the shared-home policy.
fn directory(root: &Root, path: &str) -> Result<Dir, &'static str> {
    let mut dir = Dir::open_ambient_dir(&**root, ambient_authority())
        .map_err(|_| "root directory is unavailable")?;
    for step in path.split_terminator('/') {
        let meta = dir.symlink_metadata(step).map_err(fault)?;
        if meta.is_symlink() {
            return Err("symlinks are not allowed");
        }
        if !meta.is_dir() {
            return Err("not a directory");
        }
        dir = dir.open_dir_nofollow(step).map_err(fault)?;
    }
    Ok(dir)
}

/// Checks a target found without following symlinks.
fn regular(meta: &Metadata) -> Result<(), &'static str> {
    if meta.is_symlink() {
        Err("symlinks are not allowed")
    } else if !meta.is_file() {
        Err("not a regular file")
    } else {
        Ok(())
    }
}

/// Checks an opened handle: a regular file with no other hard link, which
/// could reach a file outside the root.
fn single(meta: &Metadata) -> Result<(), &'static str> {
    if !meta.is_file() {
        Err("not a regular file")
    } else if meta.nlink() != 1 {
        Err("files with several hard links are not allowed")
    } else {
        Ok(())
    }
}

fn fault(error: io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::NotFound => "not found",
        io::ErrorKind::PermissionDenied => "permission denied",
        io::ErrorKind::NotADirectory => "not a directory",
        io::ErrorKind::IsADirectory => "not a regular file",
        _ => "file access failed",
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::validate;
    use crate::ops::{MAX_OUTPUT, Root, read, read_bytes, write};

    /// A throwaway tree: `root/` is the operator root, `outside` a file
    /// beside it that no operation may reach.
    struct Tree {
        _dir: tempfile::TempDir,
        root: Root,
        outside: PathBuf,
    }

    fn tree() -> Tree {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = dir.path().join("root");
        std::fs::create_dir(&root).expect("root");
        std::fs::create_dir(root.join("sub")).expect("subdirectory");
        let outside = dir.path().join("outside");
        std::fs::write(&outside, "secret").expect("outside file");
        Tree {
            _dir: dir,
            root: Root::new(root),
            outside,
        }
    }

    fn outside_unchanged(tree: &Tree) {
        let text = std::fs::read_to_string(&tree.outside).expect("outside file");
        assert_eq!(text, "secret");
    }

    #[tokio::test]
    async fn reads_bounded_binary_ranges_without_text_conversion() {
        let tree = tree();
        let original = [0, 0xff, 0x80, b'\n', 0, 0x7f];
        std::fs::write(tree.root.join("sub/data.bin"), original).expect("binary file");
        assert_eq!(
            read_bytes(&tree.root, "sub/data.bin", 1, 4).await,
            Ok((original[1..5].to_vec(), original.len() as u64))
        );
        assert_eq!(
            read_bytes(&tree.root, "sub/data.bin", 6, 1).await,
            Ok((Vec::new(), original.len() as u64))
        );
        assert!(read_bytes(&tree.root, "../outside", 0, 1).await.is_err());
        assert!(read_bytes(&tree.root, "sub/data.bin", 7, 1).await.is_err());
        outside_unchanged(&tree);
    }

    #[tokio::test]
    async fn binary_reads_reject_links_and_oversize_files() {
        let tree = tree();
        std::fs::write(tree.root.join("too-large"), vec![0u8; 10 * 1024 * 1024 + 1])
            .expect("large");
        assert_eq!(
            read_bytes(&tree.root, "too-large", 0, 1).await,
            Err("file is larger than 10 MiB")
        );
        #[cfg(unix)]
        {
            use std::fs::hard_link;
            hard_link(&tree.outside, tree.root.join("linked")).expect("hard link");
            assert_eq!(
                read_bytes(&tree.root, "linked", 0, 1).await,
                Err("files with several hard links are not allowed")
            );
        }
    }

    #[test]
    fn accepts_plain_relative_paths() {
        for path in [
            "a",
            "a.txt",
            "sub/a.txt",
            ".hidden",
            "dir/.env",
            "a b/c-d_e~f",
        ] {
            assert_eq!(validate(path), Ok(()), "{path}");
        }
    }

    #[test]
    fn rejects_unsafe_or_unportable_paths() {
        assert_eq!(
            validate("/etc/passwd"),
            Err("absolute paths are not allowed")
        );
        assert_eq!(
            validate("../outside"),
            Err("parent directory references are not allowed")
        );
        assert_eq!(
            validate("sub/../../outside"),
            Err("parent directory references are not allowed")
        );
        let long = "a/".repeat(MAX_OUTPUT);
        let deep = "a/".repeat(40) + "a";
        let wide = "a".repeat(256);
        for path in [
            "",
            ".",
            "./a",
            "a/",
            "a//b",
            "a/./b",
            "a.",
            "a ",
            "C:\\Windows",
            "C:/Windows",
            "a\\b",
            "file.txt:stream",
            "a\nb",
            "a\0b",
            "a*",
            "CON",
            "nul.txt",
            "sub/Com1",
            "lpt9.log",
            "com¹",
            long.as_str(),
            deep.as_str(),
            wide.as_str(),
        ] {
            assert_eq!(validate(path), Err("invalid path"), "{path:?}");
        }
        for path in ["console", "com", "com10", "lpt", "nullable"] {
            assert_eq!(validate(path), Ok(()), "{path}");
        }
    }

    #[tokio::test]
    async fn writes_and_reads_back_utf8() {
        let tree = tree();
        let root = &tree.root;
        assert_eq!(
            write(root, "sub/note.txt", "héllo\nworld").await,
            Ok("wrote 12 bytes to sub/note.txt".to_owned())
        );
        assert_eq!(
            read(root, "sub/note.txt").await,
            Ok("héllo\nworld".to_owned())
        );
        write(root, "sub/note.txt", "x").await.expect("overwrite");
        assert_eq!(read(root, "sub/note.txt").await, Ok("x".to_owned()));
        write(root, "empty", "").await.expect("empty file");
        assert_eq!(read(root, "empty").await, Ok(String::new()));
    }

    #[tokio::test]
    async fn enforces_the_size_bound() {
        let tree = tree();
        let root = &tree.root;
        let full = "a".repeat(MAX_OUTPUT);
        write(root, "full", &full).await.expect("full file");
        assert_eq!(read(root, "full").await, Ok(full.clone()));

        let over = full + "a";
        assert_eq!(
            write(root, "over", &over).await,
            Err("content is larger than 12 KiB")
        );
        assert!(!root.join("over").exists());
        std::fs::write(root.join("big"), &over).expect("big file");
        assert_eq!(read(root, "big").await, Err("file is larger than 12 KiB"));
    }

    #[tokio::test]
    async fn rejects_non_utf8_files() {
        let tree = tree();
        std::fs::write(tree.root.join("binary"), [0xff, 0xfe]).expect("binary file");
        assert_eq!(
            read(&tree.root, "binary").await,
            Err("file is not valid UTF-8")
        );
    }

    #[tokio::test]
    async fn reports_missing_targets_without_creating_directories() {
        let tree = tree();
        let root = &tree.root;
        assert_eq!(read(root, "missing").await, Err("not found"));
        assert_eq!(write(root, "new/file", "x").await, Err("not found"));
        assert!(!root.join("new").exists());
        assert_eq!(read(root, "sub").await, Err("not a regular file"));
        assert_eq!(write(root, "sub", "x").await, Err("not a regular file"));
        std::fs::write(root.join("plain"), "x").expect("plain file");
        assert_eq!(read(root, "plain/x").await, Err("not a directory"));
    }

    #[tokio::test]
    async fn rejects_paths_before_touching_the_disk() {
        let tree = tree();
        let outside = tree.outside.to_str().expect("UTF-8 temporary path");
        assert_eq!(
            read(&tree.root, outside).await,
            Err("absolute paths are not allowed")
        );
        assert_eq!(
            write(&tree.root, "../outside", "pwned").await,
            Err("parent directory references are not allowed")
        );
        outside_unchanged(&tree);
    }

    #[tokio::test]
    async fn requires_an_existing_root_directory() {
        let tree = tree();
        let missing = Root::new(tree.root.join("missing"));
        assert_eq!(
            read(&missing, "a").await,
            Err("root directory is unavailable")
        );
        assert_eq!(
            write(&Root::new(&tree.outside), "a", "x").await,
            Err("root directory is unavailable")
        );
    }

    #[tokio::test]
    async fn rejects_hard_links_to_files_outside_the_root() {
        let tree = tree();
        std::fs::hard_link(&tree.outside, tree.root.join("link")).expect("hard link");
        let refused = Err("files with several hard links are not allowed");
        assert_eq!(read(&tree.root, "link").await, refused);
        assert_eq!(write(&tree.root, "link", "pwned").await, refused);
        outside_unchanged(&tree);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn rejects_symlinks_anywhere_in_the_path() {
        use std::os::unix::fs::symlink;

        let tree = tree();
        let root = &tree.root;
        let parent = tree.outside.parent().expect("parent");
        symlink(&tree.outside, root.join("file-out")).expect("file symlink");
        symlink(parent, root.join("dir-out")).expect("directory symlink");
        std::fs::write(root.join("sub/inside"), "inside").expect("inside file");
        symlink("sub/inside", root.join("file-in")).expect("inner symlink");
        symlink("sub", root.join("dir-in")).expect("inner directory symlink");

        let refused = Err("symlinks are not allowed");
        for path in ["file-out", "dir-out/outside", "file-in", "dir-in/inside"] {
            assert_eq!(read(root, path).await, refused, "{path}");
            assert_eq!(write(root, path, "pwned").await, refused, "{path}");
        }
        assert_eq!(write(root, "dir-out/created", "x").await, refused);
        outside_unchanged(&tree);
        assert!(!parent.join("created").exists());
        assert_eq!(read(root, "sub/inside").await, Ok("inside".to_owned()));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn rejects_special_files_without_blocking() {
        let tree = tree();
        let status = std::process::Command::new("mkfifo")
            .arg(tree.root.join("fifo"))
            .status()
            .expect("mkfifo runs");
        assert!(status.success());
        let bounded = std::time::Duration::from_secs(5);
        let read_fifo = tokio::time::timeout(bounded, read(&tree.root, "fifo")).await;
        assert_eq!(read_fifo.expect("read returns"), Err("not a regular file"));
        let write_fifo = tokio::time::timeout(bounded, write(&tree.root, "fifo", "x")).await;
        assert_eq!(
            write_fifo.expect("write returns"),
            Err("not a regular file")
        );
        let meta = std::fs::symlink_metadata(tree.root.join("fifo")).expect("fifo stays");
        assert!(std::os::unix::fs::FileTypeExt::is_fifo(&meta.file_type()));
    }
}
