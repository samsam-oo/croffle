// SPDX-License-Identifier: Apache-2.0
//! Inspect only the two journal names beside an authorized Hermes database.
//! A retained sidecar says nothing about whether Hermes is running.

use std::io::{self, Read, Seek};

use cap_fs_ext::{FollowSymlinks, MetadataExt, OpenOptionsFollowExt, OpenOptionsSyncExt};
use cap_std::fs::{Dir, File, Metadata, OpenOptions};

const WAL: &str = "state.db-wal";
const ROLLBACK: &str = "state.db-journal";
const MAX_WAL: u64 = 512 * 1024 * 1024;
// Keep the node's existing wire error, including for access failures.
const INVALID: &str = "state.db has an active journal";

#[derive(Default, PartialEq)]
pub(super) struct Stamp {
    wal: Option<FileStamp>,
    rollback: Option<FileStamp>,
}

impl Stamp {
    pub(super) fn has_persist(&self) -> bool {
        self.rollback.as_ref().is_some_and(|file| file.size != 0)
    }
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
        // Exclude device and reparse attributes, not just Windows symlinks.
        #[cfg(windows)]
        if cap_std::fs::MetadataExt::file_attributes(meta) & (0x40 | 0x400) != 0 {
            return Err(INVALID);
        }
        if !meta.is_file() || meta.is_symlink() || meta.nlink() != 1 {
            return Err(INVALID);
        }
        Ok(Self {
            dev: meta.dev(),
            ino: meta.ino(),
            size: meta.len(),
            modified: meta.modified().map_err(unavailable)?,
        })
    }
}

fn unavailable(_: io::Error) -> &'static str {
    INVALID
}

fn open(
    dir: &Dir,
    name: &str,
    check: &impl Fn(&str) -> Result<(), &'static str>,
) -> Result<Option<(File, FileStamp)>, &'static str> {
    let entry = match dir.symlink_metadata(name) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(INVALID),
    };
    check(name).map_err(|_| INVALID)?;
    let stamp = FileStamp::new(&entry)?;
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No).nonblock(true);
    let file = dir.open_with(name, &options).map_err(unavailable)?;
    if FileStamp::new(&file.metadata().map_err(unavailable)?)? != stamp {
        return Err(INVALID);
    }
    Ok(Some((file, stamp)))
}

/// Keep even empty files in the stamp: creation, removal and replacement must
/// invalidate an earlier read. Only a nonempty WAL goes to SQLite.
pub(super) fn inspect(
    dir: &Dir,
    check: impl Fn(&str) -> Result<(), &'static str>,
) -> Result<(Option<File>, Stamp), &'static str> {
    let mut stamp = Stamp::default();
    let mut wal = None;
    if let Some((mut file, meta)) = open(dir, WAL, &check)? {
        if meta.size != 0 {
            let mut header = [0; 32];
            file.read_exact(&mut header).map_err(unavailable)?;
            wal_header(&header, meta.size)?;
            file.rewind().map_err(unavailable)?;
            wal = Some(file);
        }
        stamp.wal = Some(meta);
    }
    if let Some((mut file, meta)) = open(dir, ROLLBACK, &check)? {
        if meta.size != 0 {
            if wal.is_some() {
                return Err(INVALID);
            }
            // SQLite PERSIST invalidates all 28 header bytes at commit. A
            // zero magic alone can also occur while a transaction is open.
            let mut header = [0; 28];
            file.read_exact(&mut header).map_err(unavailable)?;
            if header != [0; 28] {
                return Err(INVALID);
            }
        }
        stamp.rollback = Some(meta);
    }
    Ok((wal, stamp))
}

#[derive(Clone, Copy)]
pub(super) struct WalHeader {
    pub(super) page_size: u32,
    pub(super) big_endian: bool,
    pub(super) checkpoint: u32,
    pub(super) salts: [u8; 8],
    pub(super) checksum: [u32; 2],
}

/// SQLite can ignore an invalid WAL and read stale main-database pages. Check
/// the envelope here; the VFS checks frames as SQLite reads them for recovery.
pub(super) fn wal_header(bytes: &[u8; 32], size: u64) -> Result<WalHeader, &'static str> {
    let words = bytes.as_chunks::<4>().0;
    let big_endian = match u32::from_be_bytes(words[0]) {
        0x377f_0682 => false,
        0x377f_0683 => true,
        _ => return Err(INVALID),
    };
    let page_size = u32::from_be_bytes(words[2]);
    let frame_size = 24 + u64::from(page_size);
    let checksum = [u32::from_be_bytes(words[6]), u32::from_be_bytes(words[7])];
    if u32::from_be_bytes(words[1]) != 3_007_000
        || !(512..=65_536).contains(&page_size)
        || !page_size.is_power_of_two()
        || !(32 + frame_size..=MAX_WAL).contains(&size)
        || !(size - 32).is_multiple_of(frame_size)
        || checksum != wal_checksum(&bytes[..24], big_endian, [0; 2])
    {
        return Err(INVALID);
    }
    Ok(WalHeader {
        page_size,
        big_endian,
        checkpoint: u32::from_be_bytes(words[3]),
        salts: bytes.as_chunks::<8>().0[2],
        checksum,
    })
}

// SQLite file format §4.2: only the checksum inputs use the magic's byte
// order. The stored checksums, like the rest of the header, are big-endian.
pub(super) fn wal_checksum(bytes: &[u8], big_endian: bool, initial: [u32; 2]) -> [u32; 2] {
    debug_assert!(bytes.len().is_multiple_of(8));
    let word = if big_endian {
        u32::from_be_bytes
    } else {
        u32::from_le_bytes
    };
    let [mut a, mut b] = initial;
    let words = bytes.as_chunks::<4>().0;
    for &[x, y] in words.as_chunks::<2>().0 {
        a = a.wrapping_add(word(x)).wrapping_add(b);
        b = b.wrapping_add(word(y)).wrapping_add(a);
    }
    [a, b]
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{Duration, UNIX_EPOCH};

    use cap_std::ambient_authority;
    use rusqlite::Connection;

    use super::*;

    fn fixture() -> (tempfile::TempDir, Dir) {
        let temp = tempfile::tempdir().expect("directory");
        let dir = Dir::open_ambient_dir(temp.path(), ambient_authority()).expect("open directory");
        (temp, dir)
    }

    fn rejected(dir: &Dir) {
        assert_eq!(inspect(dir, |_| Ok(())).err(), Some(INVALID));
    }

    #[test]
    fn accepts_sqlite_persist_after_close_but_not_live_or_truncated_headers() {
        let (temp, dir) = fixture();
        let db = Connection::open(temp.path().join("state.db")).expect("database");
        db.execute_batch(
            "PRAGMA journal_mode=PERSIST; CREATE TABLE t(value); BEGIN; INSERT INTO t VALUES (1);",
        )
        .expect("open transaction");
        rejected(&dir);
        db.execute_batch("COMMIT").expect("commit");
        drop(db);
        let before = dir.read(ROLLBACK).expect("retained journal");
        let (wal, stamp) = inspect(&dir, |_| Ok(())).expect("inactive journal");
        assert!(wal.is_none() && stamp.has_persist());
        assert_eq!(dir.read(ROLLBACK).expect("unchanged"), before);
        dir.write(ROLLBACK, [0; 27]).expect("short journal");
        rejected(&dir);
        let mut header = [0; 28];
        header[27] = 1;
        dir.write(ROLLBACK, header).expect("partially zeroed");
        rejected(&dir);
    }

    #[test]
    fn returns_rewound_wal_and_rejects_conflicts_corruption_and_incomplete_frames() {
        let (temp, dir) = fixture();
        let db = Connection::open(temp.path().join("state.db")).expect("database");
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(value);")
            .expect("WAL transaction");
        let bytes = dir.read(WAL).expect("SQLite WAL");
        drop(db);
        dir.write(WAL, &bytes).expect("retained WAL");
        let (wal, stamp) = inspect(&dir, |_| Ok(())).expect("valid WAL");
        assert!(!stamp.has_persist());
        let mut copy = Vec::new();
        wal.expect("WAL handle")
            .read_to_end(&mut copy)
            .expect("read WAL");
        assert_eq!(copy, bytes);
        dir.write(ROLLBACK, [0; 28]).expect("conflict");
        rejected(&dir);
        dir.write(ROLLBACK, []).expect("empty journal");
        dir.write(WAL, &bytes[..bytes.len() - 1])
            .expect("short frame");
        rejected(&dir);
        copy[24] ^= 1;
        dir.write(WAL, copy).expect("bad checksum");
        rejected(&dir);
        let header = bytes.first_chunk::<32>().expect("header");
        let frame = 24 + u64::from(u32::from_be_bytes(header.as_chunks::<4>().0[2]));
        assert!(wal_header(header, 32 + MAX_WAL.div_ceil(frame) * frame).is_err());
    }

    #[test]
    fn a_matching_checksum_alone_does_not_make_a_supported_wal() {
        for (magic, format, page, valid) in [
            (0x377f_0682_u32, 3_007_000_u32, 512_u32, true),
            (0x377f_0683, 3_007_000, 65_536, true),
            (0x377f_0684, 3_007_000, 4096, false),
            (0x377f_0682, 3_007_001, 4096, false),
            (0x377f_0682, 3_007_000, 256, false),
            (0x377f_0682, 3_007_000, 768, false),
            (0x377f_0683, 3_007_000, 131_072, false),
        ] {
            let mut header = [0; 32];
            header[..4].copy_from_slice(&magic.to_be_bytes());
            header[4..8].copy_from_slice(&format.to_be_bytes());
            header[8..12].copy_from_slice(&page.to_be_bytes());
            let [a, b] = wal_checksum(&header[..24], magic & 1 != 0, [0; 2]);
            header[24..28].copy_from_slice(&a.to_be_bytes());
            header[28..].copy_from_slice(&b.to_be_bytes());
            assert_eq!(
                wal_header(&header, 32 + 24 + u64::from(page)).is_ok(),
                valid
            );
        }
    }

    #[test]
    fn checks_access_and_detects_empty_file_changes_and_replacement_during_open() {
        for name in [WAL, ROLLBACK] {
            let (temp, dir) = fixture();
            let (_, absent) = inspect(&dir, |_| Err("unavailable")).expect("neither present");
            dir.write(name, []).expect("empty file");
            assert_eq!(inspect(&dir, |_| Err("private")).err(), Some(INVALID));
            let (wal, empty) = inspect(&dir, |_| Ok(())).expect("empty sidecar");
            assert!(wal.is_none() && !empty.has_persist() && absent != empty);
            let path = temp.path().join(name);
            let modified = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
            let file = fs::File::options().write(true).open(&path).expect("open");
            file.set_modified(modified).expect("change mtime");
            drop(file);
            let (_, changed) = inspect(&dir, |_| Ok(())).expect("updated sidecar");
            assert!(empty != changed);
            let result = inspect(&dir, |entry| {
                assert_eq!(entry, name);
                fs::rename(&path, temp.path().join("old")).expect("move");
                fs::File::create(&path)
                    .expect("replace")
                    .set_modified(modified)
                    .expect("same mtime");
                Ok(())
            });
            assert_eq!(result.err(), Some(INVALID));
        }
    }

    #[test]
    fn rejects_links_even_to_empty_files_and_non_files() {
        for name in [WAL, ROLLBACK] {
            let (temp, dir) = fixture();
            let path = temp.path().join(name);
            dir.write("empty", []).expect("empty file");
            fs::hard_link(temp.path().join("empty"), &path).expect("hard link");
            rejected(&dir);
            fs::remove_file(&path).expect("remove hard link");
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink("empty", &path).expect("symlink");
                rejected(&dir);
                fs::remove_file(&path).expect("remove symlink");
            }
            fs::create_dir(&path).expect("directory");
            rejected(&dir);
        }
    }
}
