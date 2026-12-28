//! Let SQLite page through an already authorized file, never a host path.

use std::cell::Cell;
use std::hash::{BuildHasher, RandomState};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use cap_std::fs::File;
use rusqlite::{Connection, OpenFlags, ffi};
use sqlite_vfs::{DatabaseHandle, LockKind, OpenAccess, OpenKind, OpenOptions, Vfs, WalDisabled};

struct Hermes;
struct Source(File);

thread_local! {
    static PENDING: Cell<Option<File>> = const { Cell::new(None) };
}

struct ClearPending;

impl Drop for ClearPending {
    fn drop(&mut self) {
        // Close the handle even if opening failed before SQLite took it.
        PENDING.set(None);
    }
}

/// The caller checks for active journals around the projection. Immutable
/// mode also lets SQLite read a checkpointed WAL database without sidecars.
pub(super) fn open(file: File) -> rusqlite::Result<Connection> {
    const VFS: &str = "croffle-hermes";
    static REGISTERED: LazyLock<bool> =
        LazyLock::new(|| sqlite_vfs::register(VFS, Hermes, false).is_ok());
    // sqlite-vfs 0.2 updates a per-VFS file counter in xOpen. Serialize
    // opens, not queries; each connection owns its own handle after xOpen.
    static OPEN: Mutex<()> = Mutex::new(());
    let cant_open = || rusqlite::Error::SqliteFailure(ffi::Error::new(ffi::SQLITE_CANTOPEN), None);
    if !*REGISTERED {
        return Err(cant_open());
    }
    let _opening = OPEN.lock().map_err(|_| cant_open())?;
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX
        | OpenFlags::SQLITE_OPEN_PRIVATE_CACHE;
    PENDING.set(Some(file));
    let _pending = ClearPending;
    Connection::open_with_flags_and_vfs("file:source?immutable=1", flags, VFS)
}

impl Vfs for Hermes {
    type Handle = Source;

    fn open(&self, name: &str, opts: OpenOptions) -> io::Result<Source> {
        if name != "source" || opts.kind != OpenKind::MainDb || opts.access != OpenAccess::Read {
            return Err(ErrorKind::ReadOnlyFilesystem.into());
        }
        PENDING.take().map(Source).ok_or(ErrorKind::NotFound.into())
    }

    fn exists(&self, name: &str) -> io::Result<bool> {
        Ok(name == "source")
    }

    fn access(&self, name: &str, write: bool) -> io::Result<bool> {
        Ok(!write && name == "source")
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
        Ok(self.0.metadata()?.len())
    }

    fn read_exact_at(&mut self, mut buf: &mut [u8], offset: u64) -> io::Result<()> {
        self.0.seek(SeekFrom::Start(offset))?;
        while !buf.is_empty() {
            match self.0.read(buf) {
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

    // Immutable mode never takes a lock. Don't claim to hold one.
    fn lock(&mut self, lock: LockKind) -> io::Result<bool> {
        Ok(lock == LockKind::None)
    }

    fn reserved(&mut self) -> io::Result<bool> {
        Ok(false)
    }

    fn current_lock(&self) -> io::Result<LockKind> {
        Ok(LockKind::None)
    }
}
