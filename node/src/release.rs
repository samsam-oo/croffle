//! Standalone node release artifacts. URLs come only from the official
//! repository and canonical stable versions, never from the engine. There is
//! currently no standalone-node publisher signature: the integrity boundary
//! is SHA-256 fetched over GitHub HTTPS, not an independent signing identity.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

mod download;
#[cfg(test)]
mod tests;

const REPOSITORY: &str = "samsam-oo/croffle";
const MAX_METADATA: usize = 256 * 1024;
const MAX_CHECKSUM: usize = 4096;
const MAX_BINARY: u64 = 128 * 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(180);

/// The product version, shared with `croffle --version` and package names.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Stable identifiers used by the engine's release lookup and asset names.
pub fn platform() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "linux-x86_64",
        ("linux", "aarch64") => "linux-aarch64",
        ("macos", "x86_64") => "macos-x86_64",
        ("macos", "aarch64") => "macos-aarch64",
        ("windows", "x86_64") => "windows-x86_64",
        ("windows", "aarch64") => "windows-aarch64",
        _ => "unsupported",
    }
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        let part = parts.next()?;
        if part.is_empty()
            || part.len() > 9
            || !part.bytes().all(|byte| byte.is_ascii_digit())
            || (part.len() > 1 && part.starts_with('0'))
        {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

/// Refuse equal/older versions, prereleases, build metadata and URL syntax.
/// Force permits interrupting work; it never permits a downgrade.
pub fn validate_upgrade(current: &str, target: &str) -> Result<(), String> {
    let current = numbers(current).ok_or("invalid current node version")?;
    let target = numbers(target).ok_or("invalid target node version")?;
    if target <= current {
        return Err("node update must be newer than the installed version".into());
    }
    Ok(())
}

fn supported(platform: &str) -> bool {
    matches!(
        platform,
        "linux-x86_64" | "linux-aarch64" | "macos-x86_64" | "macos-aarch64"
    )
}

fn asset_name(target: &str, platform: &str) -> String {
    format!("croffle-node-{target}-{platform}")
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}

impl Release {
    fn asset(&self, name: &str, target: &str, maximum: u64) -> Result<&Asset, String> {
        let mut matches = self.assets.iter().filter(|asset| asset.name == name);
        let asset = matches
            .next()
            .ok_or("node release artifact is not published")?;
        if matches.next().is_some()
            || asset.state != "uploaded"
            || asset.size == 0
            || asset.size > maximum
            || asset.browser_download_url
                != format!("https://github.com/{REPOSITORY}/releases/download/v{target}/{name}")
        {
            return Err("invalid node release artifact metadata".into());
        }
        Ok(asset)
    }
}

fn checksum(bytes: &[u8], name: &str) -> Result<String, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "invalid node checksum file")?;
    let text = text.strip_suffix('\n').unwrap_or(text);
    let (digest, filename) = text.split_once("  ").ok_or("invalid node checksum file")?;
    if filename != name
        || digest.len() != 64
        || !digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err("invalid node checksum file".into());
    }
    Ok(digest.into())
}

/// A partial artifact is deleted on failure, timeout and future cancellation.
struct Partial {
    path: PathBuf,
    keep: bool,
}

impl Drop for Partial {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Download and verify a strictly newer official binary, without executing it.
/// `directory` must be an existing owner-only directory on the executable's
/// filesystem; the daemon owns its lifetime through the atomic replacement.
/// Success returns a durable owner-executable file. No install occurs here.
/// `verifying` runs after download, before checksum agreement or digest comparison.
pub async fn prepare(
    target: &str,
    directory: &Path,
    verifying: impl FnOnce() + Send,
) -> Result<PathBuf, String> {
    validate_upgrade(version(), target)?;
    if !supported(platform()) {
        return Err("node updates are unavailable for this platform".into());
    }
    private_directory(directory)?;
    let transport = download::Transport::official()?;
    tokio::time::timeout(DEADLINE, stage(target, directory, &transport, verifying))
        .await
        .map_err(|_| "node artifact download timed out")?
}

fn private_directory(path: &Path) -> Result<(), String> {
    let metadata =
        std::fs::symlink_metadata(path).map_err(|_| "cannot open node update directory")?;
    if !metadata.is_dir() {
        return Err("node update directory must not be a symbolic link".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.mode() & 0o077 != 0 || metadata.uid() != rustix::process::geteuid().as_raw() {
            return Err("node update directory must be private to its owner".into());
        }
    }
    Ok(())
}

async fn stage(
    target: &str,
    directory: &Path,
    transport: &download::Transport,
    verifying: impl FnOnce() + Send,
) -> Result<PathBuf, String> {
    let metadata = transport
        .small(
            &format!("https://api.github.com/repos/{REPOSITORY}/releases/tags/v{target}"),
            MAX_METADATA,
            false,
        )
        .await?;
    let release: Release =
        serde_json::from_slice(&metadata).map_err(|_| "invalid node release metadata")?;
    if release.tag_name != format!("v{target}") || release.draft || release.prerelease {
        return Err("node update requires the requested stable published release".into());
    }
    let name = asset_name(target, platform());
    let binary = release.asset(&name, target, MAX_BINARY)?;
    let sums = release.asset(&format!("{name}.sha256"), target, MAX_CHECKSUM as u64)?;
    let bytes = transport
        .small(&sums.browser_download_url, MAX_CHECKSUM, true)
        .await?;
    if bytes.len() as u64 != sums.size {
        return Err("node checksum download was incomplete".into());
    }
    let expected = checksum(&bytes, &name)?;
    let path = directory.join(&name);
    // Synchronous create establishes the cleanup guard before the next await.
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(&path)
        .map_err(|_| "cannot create node update artifact")?;
    let mut partial = Partial { path, keep: false };
    let mut file = tokio::fs::File::from_std(file);
    let mut response = transport
        .response(&binary.browser_download_url, true)
        .await?;
    if response
        .content_length()
        .is_some_and(|size| size != binary.size)
    {
        return Err("node artifact size differs from release metadata".into());
    }
    let mut size = 0_u64;
    let mut hash = Sha256::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "node artifact download failed")?
    {
        size += chunk.len() as u64;
        if size > binary.size {
            return Err("node artifact exceeds its published size".into());
        }
        hash.update(&chunk);
        file.write_all(&chunk)
            .await
            .map_err(|_| "cannot write node update artifact")?;
    }
    verifying();
    if binary
        .digest
        .as_ref()
        .is_some_and(|digest| digest != &format!("sha256:{expected}"))
    {
        return Err("node release checksum disagrees with GitHub metadata".into());
    }
    if size != binary.size || hex::encode(hash.finalize()) != expected {
        return Err("node artifact failed SHA-256 verification".into());
    }
    file.flush()
        .await
        .map_err(|_| "cannot flush node update artifact")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o700))
            .await
            .map_err(|_| "cannot make node update executable")?;
    }
    file.sync_all()
        .await
        .map_err(|_| "cannot sync node update artifact")?;
    drop(file);
    // The daemon's private directory guard now owns cleanup of the staged file.
    partial.keep = true;
    Ok(std::mem::take(&mut partial.path))
}
