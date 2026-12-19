//! Shell and file operations the node performs for the engine.
//!
//! Both capabilities run with the full rights of the operating-system user
//! running `croffle-node`; the engine only reaches them when the operator has
//! enabled the matching scope locally and granted it to this node.
//!
//! The **shell** is a deliberate trust grant, not a sandbox. A command runs
//! through the platform shell in the operator's root directory with a cleared
//! environment (only a minimal `PATH`), closed stdin, a 10-second limit, and
//! at most [`MAX_OUTPUT`] bytes of combined output. It can still read and
//! change anything that user can, open network connections, and start
//! processes that leave its process group (Unix) or job (Windows). Those
//! limits only bound how long and how loudly one command runs.
//!
//! **Files** are confined to the root directory: paths must be relative,
//! portable names without `..`, symlinks, hard links, or special files, and
//! every lookup is resolved beneath the root with `cap-std`, so a path cannot
//! escape it even when the tree changes concurrently. Reads and writes are
//! limited to [`MAX_OUTPUT`] bytes of UTF-8.

mod files;
mod shell;

use std::path::Path;

/// Upper bound in bytes for command output, file reads, and file writes.
pub const MAX_OUTPUT: usize = 12 * 1024;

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

/// Reads the UTF-8 file at the relative `path` beneath `root`.
pub async fn read(root: &Path, path: &str) -> Result<String, &'static str> {
    files::validate(path)?;
    let root = root.to_path_buf();
    let path = path.to_owned();
    blocking(move || files::read(&root, &path)).await
}

/// Creates or replaces the file at the relative `path` beneath `root` with
/// `content`. The parent directory must already exist.
pub async fn write(root: &Path, path: &str, content: &str) -> Result<String, &'static str> {
    files::validate(path)?;
    if content.len() > MAX_OUTPUT {
        return Err("content is larger than 12 KiB");
    }
    let root = root.to_path_buf();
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
