//! Shell and file operations the node performs for the engine.
//!
//! Both capabilities run with the full rights of the operating-system user
//! running croffle; the engine only reaches them when the operator has
//! enabled the matching scope locally and granted it to this node.
//!
//! The **shell** is a deliberate trust grant, not a sandbox. A command runs
//! through the platform shell in the operator's root directory with a cleared
//! environment (only a minimal `PATH`), closed stdin, a 10-second limit, and
//! at most [`MAX_OUTPUT`] bytes of combined output. A background command
//! ([`start`], [`poll`], [`stop`]) runs the same way for as long as the
//! engine allows it, at most 7 days and at most 8 at a time, and ends with
//! this process at the latest. A command
//! can still read and change anything that user can, open network
//! connections, and start processes that leave its process group (Unix) or
//! job (Windows). Those limits only bound how long and how loudly one
//! command runs.
//!
//! **Files** are confined to the root directory: paths must be relative,
//! portable names without `..`, symlinks, hard links, or special files, and
//! every lookup is resolved beneath the root with `cap-std`, so a path cannot
//! escape it even when the tree changes concurrently. Reads and writes are
//! limited to [`MAX_OUTPUT`] bytes of UTF-8. Binary reads use bounded chunks
//! of at most 512 KiB and reject files larger than 10 MiB (64 MiB for
//! `state.db`). Bot import can instead preview a larger Hermes database
//! without transferring the original. The home folder excludes hidden files,
//! settings, keys and programs. Only bot import can read recognized sources
//! in the supported hidden installations.

mod files;
mod shell;

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::managed::Home;
pub(crate) use shell::background::{Report, State};

/// Upper bound in bytes for command output, text file reads, and file writes.
pub const MAX_OUTPUT: usize = 12 * 1024;

/// The directory the shell and file tools work in, already checked.
#[derive(Clone)]
pub struct Root {
    path: PathBuf,
    /// The rules for its files when it is the user's home folder.
    home: Option<Arc<Home>>,
    preview: Arc<tokio::sync::Mutex<Option<files::bot_import::Preview>>>,
    /// Every background command, which ends with the last clone.
    commands: Arc<shell::background::Commands>,
}

impl std::fmt::Debug for Root {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Root").finish_non_exhaustive()
    }
}

impl Root {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            home: None,
            preview: Arc::default(),
            commands: Arc::default(),
        }
    }

    pub(crate) fn home(home: Home) -> Self {
        Self {
            path: home.path().to_owned(),
            home: Some(Arc::new(home)),
            preview: Arc::default(),
            commands: Arc::default(),
        }
    }
}

impl Deref for Root {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

/// Runs `command` through the platform shell in `root` and returns its
/// combined output followed by its exit status.
///
/// A command that exits, with any status, is `Ok`. Errors are invalid input,
/// a missing root, a failed start, or the 10-second timeout; on timeout or
/// when the returned future is dropped, the whole process group or job is
/// killed.
pub async fn run(root: &Path, command: &str) -> Result<String, &'static str> {
    shell::run(root, command, shell::TIMEOUT).await
}

/// Runs a native argv without a shell, masking exact echoes before capture.
pub(crate) async fn run_private(
    root: &Path,
    argv: &[&str],
    masks: &[&str],
) -> Result<String, &'static str> {
    shell::run_private(root, argv, masks, shell::TIMEOUT).await
}

/// Starts a private argv with the same containment and limits as [`start`].
/// Only masked output reaches the command's tail or a later poll.
pub(crate) async fn start_private(
    root: &Root,
    id: &str,
    argv: &[&str],
    masks: &[&str],
    limit: Duration,
) -> Result<(), &'static str> {
    root.commands
        .start_private(root, id, argv, masks, limit)
        .await
}

/// Starts `command` like [`run`], but returns at once and lets it run on,
/// for up to `limit`, under the name `id`: 32 lowercase hex digits that were
/// never used before.
///
/// Errors are invalid input, a missing root, a failed start, or 8 background
/// commands already running.
pub(crate) async fn start(
    root: &Root,
    id: &str,
    command: &str,
    limit: Duration,
) -> Result<(), &'static str> {
    root.commands.start(root, id, command, limit).await
}

/// How far the background command `id` got, with at most `tail` bytes of the
/// 64 KiB of output kept of it. One that ended is known for a day.
pub(crate) fn poll(root: &Root, id: &str, tail: usize) -> Result<Report, &'static str> {
    root.commands.poll(id, tail)
}

/// Kills the background command `id` with its whole process group or job,
/// if it still runs, and answers how it ended.
pub(crate) async fn stop(root: &Root, id: &str) -> Result<State, &'static str> {
    root.commands.stop(id).await
}

/// Background commands count as work even while no engine task is active.
pub(crate) fn busy(root: &Root) -> bool {
    root.commands.busy()
}

/// Kills every background command that still runs, for a node that may no
/// longer use the shell. They stay known as stopped.
pub(crate) fn stop_all(root: &Root) {
    root.commands.stop_all();
}

/// Kills every background command and waits until they are gone, for a
/// program that is about to end.
pub(crate) async fn close(root: &Root) {
    root.commands.close().await;
}

/// Reads the UTF-8 file at the relative `path` beneath `root`.
pub async fn read(root: &Root, path: &str) -> Result<String, &'static str> {
    files::validate(path)?;
    let root = root.clone();
    let path = path.to_owned();
    blocking(move || files::read(&root, &path)).await
}

/// Reads up to `length` raw bytes at `offset` from a file beneath `root`.
pub async fn read_bytes(
    root: &Root,
    path: &str,
    offset: u64,
    length: usize,
) -> Result<(Vec<u8>, u64), &'static str> {
    files::validate(path)?;
    if length > 512 * 1024 {
        return Err("invalid file range");
    }
    let root = root.clone();
    let path = path.to_owned();
    blocking_bytes(move || files::read_bytes(&root, &path, offset, length)).await
}

pub(crate) async fn discover_bot_import(root: &Root) -> Result<(Vec<u8>, u64), &'static str> {
    let root = root.clone();
    blocking_bytes(move || files::bot_import::discover(&root)).await
}

pub(crate) async fn discover_openmausbot(root: &Root) -> Result<(Vec<u8>, u64), &'static str> {
    let root = root.clone();
    blocking_bytes(move || files::bot_import::discover_openmausbot(&root)).await
}

pub(crate) async fn list_bot_import(
    root: &Root,
    folder: &str,
    history: bool,
) -> Result<(Vec<u8>, u64), &'static str> {
    if !folder.is_empty() {
        files::validate(folder)?;
    }
    let root = root.clone();
    let folder = folder.to_owned();
    blocking_bytes(move || files::bot_import::list(&root, &folder, history)).await
}

pub(crate) async fn read_bot_import_chunk(
    root: &Root,
    folder: &str,
    path: &str,
    history: bool,
    snapshot: Option<&str>,
    offset: u64,
    length: usize,
) -> Result<(Vec<u8>, u64), &'static str> {
    if !(1..=512 * 1024).contains(&length) {
        return Err("invalid file range");
    }
    files::bot_import::read_chunk(root, folder, path, history, snapshot, offset, length).await
}

async fn blocking_bytes<F>(work: F) -> Result<(Vec<u8>, u64), &'static str>
where
    F: FnOnce() -> Result<(Vec<u8>, u64), &'static str> + Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| "file access failed")?
}

/// Creates or replaces the file at the relative `path` beneath `root` with
/// `content`. The parent directory must already exist.
pub async fn write(root: &Root, path: &str, content: &str) -> Result<String, &'static str> {
    files::validate(path)?;
    if content.len() > MAX_OUTPUT {
        return Err("content is larger than 12 KiB");
    }
    let root = root.clone();
    let path = path.to_owned();
    let content = content.to_owned();
    blocking(move || files::write(&root, &path, &content)).await
}

async fn blocking<F>(work: F) -> Result<String, &'static str>
where
    F: FnOnce() -> Result<String, &'static str> + Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| "file access failed")?
}
