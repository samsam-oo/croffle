//! Let SQLite page through already authorized handles, never a host path.

use std::cell::{Cell, RefCell};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use cap_std::fs::File;
use rusqlite::{Connection, OpenFlags, config::DbConfig};
use sqlite_vfs::{DatabaseHandle, LockKind, OpenAccess, OpenKind, OpenOptions, Vfs, WalDisabled};

use super::hermes_journal::{WalHeader, wal_checksum, wal_header};

const JOURNAL: &str = "state.db has an active journal";
const INVALID: &str = "invalid Hermes database";

struct Hermes;
struct Source {
    file: File,
    lock: LockKind,
    wal: bool,
}

thread_local! {
    static MAIN: Cell<Option<File>> = const { Cell::new(None) };
    static WAL: RefCell<Option<Recovery>> = const { RefCell::new(None) };
}

// SQLite normally treats a bad WAL checksum as the end of the log, which
// could silently return an older chat. Check its recovery reads in place:
// one header, then whole frames in order. SQLite still builds the index,
// chooses the last commit and resolves every page, including repeat writes.
struct Recovery {
    pending: Option<File>,
    page_size: u32,
    size: u64,
    next: u64,
    header: Option<WalHeader>,
}

impl Recovery {
    fn new(db: &mut File, wal: File) -> io::Result<Self> {
        let mut header = [0; 20];
        db.rewind()?;
        db.read_exact(&mut header)?;
        if &header[..16] != b"SQLite format 3\0" || header[18..] != [2, 2] {
            return Err(ErrorKind::InvalidData.into());
        }
        let page_size = match u16::from_be_bytes([header[16], header[17]]) {
            1 => 65536,
            size => u32::from(size),
        };
        Ok(Self {
            size: wal.metadata()?.len(),
            pending: Some(wal),
            page_size,
            next: 0,
            header: None,
        })
    }

    fn complete(&self) -> bool {
        self.pending.is_none() && self.header.is_some() && self.next == self.size
    }

    fn observe(&mut self, offset: u64, bytes: &[u8]) -> io::Result<()> {
        if self.complete() {
            return Ok(()); // Ordinary SQLite page reads after recovery.
        }
        if offset != self.next {
            return Err(ErrorKind::InvalidData.into());
        }
        if let Some(header) = &mut self.header {
            let (frame, data) = bytes.split_at_checked(24).ok_or(ErrorKind::InvalidData)?;
            let words = frame.as_chunks::<4>().0;
            if frame[8..16] != header.salts {
                // Restarting a checkpointed WAL increments salt 1 without
                // necessarily truncating old, now irrelevant frames.
                let salt = u32::from_be_bytes(header.salts.as_chunks::<4>().0[0]);
                let age = salt.wrapping_sub(u32::from_be_bytes(words[2]));
                if offset > 32 && (1..=header.checkpoint).contains(&age) {
                    self.next = self.size;
                    return Ok(());
                }
                return Err(ErrorKind::InvalidData.into());
            }
            let max_page = (8_u64 << 30) / u64::from(self.page_size);
            if data.len() != self.page_size as usize
                || !(1..=max_page).contains(&u64::from(u32::from_be_bytes(words[0])))
                || u64::from(u32::from_be_bytes(words[1])) > max_page
            {
                return Err(ErrorKind::InvalidData.into());
            }
            let sum = wal_checksum(&frame[..8], header.big_endian, header.checksum);
            header.checksum = wal_checksum(data, header.big_endian, sum);
            if header.checksum != [u32::from_be_bytes(words[4]), u32::from_be_bytes(words[5])] {
                return Err(ErrorKind::InvalidData.into());
            }
        } else {
            let header = wal_header(
                bytes.try_into().map_err(|_| ErrorKind::InvalidData)?,
                self.size,
            )
            .map_err(|_| ErrorKind::InvalidData)?;
            if header.page_size != self.page_size {
                return Err(ErrorKind::InvalidData.into());
            }
            self.header = Some(header);
        }
        self.next += bytes.len() as u64;
        Ok(())
    }
}

struct ClearPending;

impl Drop for ClearPending {
    fn drop(&mut self) {
        MAIN.set(None);
        WAL.replace(None);
    }
}

/// Keep the virtual names scoped to this thread through the first query
/// (which opens the WAL lazily), the projection and connection teardown.
pub(super) fn with_source<T>(
    mut file: File,
    wal: Option<File>,
    prepare: impl FnOnce(&mut Connection) -> rusqlite::Result<()>,
    read: impl FnOnce(&Connection) -> rusqlite::Result<T>,
) -> Result<T, &'static str> {
    const VFS: &str = "croffle-hermes";
    static REGISTERED: LazyLock<bool> =
        LazyLock::new(|| sqlite_vfs::register(VFS, Hermes, false).is_ok());
    // sqlite-vfs 0.2 updates a per-VFS file counter in xOpen. Serialize
    // opens, not queries; each connection owns its own handle after xOpen.
    static OPEN: Mutex<()> = Mutex::new(());
    if !*REGISTERED {
        return Err(INVALID);
    }
    let recovery = wal
        .map(|f| Recovery::new(&mut file, f))
        .transpose()
        .map_err(|_| JOURNAL)?;
    let has_wal = recovery.is_some();
    let opening = OPEN.lock().map_err(|_| INVALID)?;
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX
        | OpenFlags::SQLITE_OPEN_PRIVATE_CACHE;
    MAIN.set(Some(file));
    WAL.replace(recovery);
    let _pending = ClearPending;
    let uri = if has_wal {
        "file:source"
    } else {
        "file:source?immutable=1"
    };
    let mut source = Connection::open_with_flags_and_vfs(uri, flags, VFS).map_err(|_| INVALID)?;
    if has_wal {
        // In exclusive mode SQLite reconstructs the WAL index in private
        // heap memory, without opening or relying on a shared-memory file.
        source
            .set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
            .and_then(|_| source.execute_batch("PRAGMA locking_mode = EXCLUSIVE;"))
            .map_err(|_| JOURNAL)?;
    }
    let prepared = prepare(&mut source);
    if has_wal && !WAL.with_borrow(|wal| wal.as_ref().is_some_and(Recovery::complete)) {
        return Err(JOURNAL);
    }
    drop(opening);
    // Even a schema error can contain private data.
    prepared.and_then(|()| read(&source)).map_err(|_| INVALID)
}

impl Vfs for Hermes {
    type Handle = Source;

    fn open(&self, name: &str, opts: OpenOptions) -> io::Result<Source> {
        let file = match (name, opts.kind, opts.access) {
            ("source", OpenKind::MainDb, OpenAccess::Read) => MAIN.take(),
            ("source-wal", OpenKind::Wal, OpenAccess::Read) => {
                WAL.with_borrow_mut(|wal| wal.as_mut()?.pending.take())
            }
            // SQLite first requests read-write/create. sqlite-vfs retries
            // an existing WAL as read-only on PermissionDenied.
            ("source-wal", OpenKind::Wal, _) => return Err(ErrorKind::PermissionDenied.into()),
            _ => return Err(ErrorKind::ReadOnlyFilesystem.into()),
        };
        Ok(Source {
            file: file.ok_or(ErrorKind::NotFound)?,
            lock: LockKind::None,
            wal: opts.kind == OpenKind::Wal,
        })
    }

    fn exists(&self, name: &str) -> io::Result<bool> {
        Ok(name == "source" || (name == "source-wal" && WAL.with_borrow(Option::is_some)))
    }

    fn access(&self, name: &str, write: bool) -> io::Result<bool> {
        Ok(!write && self.exists(name)?)
    }

    fn delete(&self, _: &str) -> io::Result<()> {
        Err(ErrorKind::ReadOnlyFilesystem.into())
    }

    fn temporary_name(&self) -> String {
        String::new() // No temporary name is openable.
    }

    fn random(&self, buffer: &mut [i8]) {
        let seed = RandomState::new();
        for (i, chunk) in buffer.chunks_mut(8).enumerate() {
            for (byte, value) in chunk.iter_mut().zip(seed.hash_one(i).to_ne_bytes()) {
                *byte = value.cast_signed();
            }
        }
    }

    fn sleep(&self, duration: Duration) -> Duration {
        let start = Instant::now();
        std::thread::sleep(duration);
        start.elapsed()
    }
}

impl DatabaseHandle for Source {
    type WalIndex = WalDisabled;

    fn size(&self) -> io::Result<u64> {
        if self.wal {
            // Never scan past the size checked with the header, even if
            // a writer appends before the caller's final stamp check.
            return WAL.with_borrow(|wal| Ok(wal.as_ref().ok_or(ErrorKind::NotFound)?.size));
        }
        Ok(self.file.metadata()?.len())
    }

    fn read_exact_at(&mut self, bytes: &mut [u8], offset: u64) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(offset))?;
        let mut buf = &mut *bytes;
        while !buf.is_empty() {
            match self.file.read(buf) {
                Ok(0) => {
                    // SQLite requires zeroes in the unread tail on a short read.
                    buf.fill(0);
                    return Err(ErrorKind::UnexpectedEof.into());
                }
                Ok(read) => buf = &mut buf[read..],
                Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                Err(err) => return Err(err),
            }
        }
        if self.wal {
            WAL.with_borrow_mut(|wal| {
                wal.as_mut()
                    .ok_or(ErrorKind::NotFound)?
                    .observe(offset, bytes)
            })?;
        }
        Ok(())
    }

    fn write_all_at(&mut self, _: &[u8], _: u64) -> io::Result<()> {
        Err(ErrorKind::ReadOnlyFilesystem.into())
    }

    fn sync(&mut self, _: bool) -> io::Result<()> {
        Err(ErrorKind::ReadOnlyFilesystem.into())
    }

    fn set_len(&mut self, _: u64) -> io::Result<()> {
        Err(ErrorKind::ReadOnlyFilesystem.into())
    }

    fn wal_index(&self, _: bool) -> io::Result<WalDisabled> {
        Err(ErrorKind::ReadOnlyFilesystem.into())
    }

    // Each virtual database has one private SQLite connection. These
    // locks do not cover host writers; the caller checks source stamps.
    fn lock(&mut self, lock: LockKind) -> io::Result<bool> {
        self.lock = lock;
        Ok(true)
    }

    fn reserved(&mut self) -> io::Result<bool> {
        Ok(self.lock >= LockKind::Reserved)
    }

    fn current_lock(&self) -> io::Result<LockKind> {
        Ok(self.lock)
    }
}
