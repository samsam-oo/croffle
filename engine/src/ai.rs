//! AI adapters and sealed account credentials.
//!
//! [`Echo`] is the default adapter and needs no settings. With `CROFFLE_AI`
//! set to `codex` or `claude`, replies come from that vendor CLI, run once
//! per prompt under a fixed contract:
//!
//! - the prompt goes to stdin and never to argv; the reply is read from
//!   stdout; stderr is discarded because it may quote credentials or the
//!   prompt;
//! - no shell and no inherited environment: the child sees only `PATH`,
//!   `HOME`, `TMPDIR`, and the provider variables set here;
//! - each run gets a fresh `0700` directory on a RAM-backed file system
//!   (`tmpfs` or `ramfs`, checked before every run) holding three `0700`
//!   subdirectories: `home` (`HOME` and the CLI's own state), `tmp`
//!   (`TMPDIR`, kept apart because Codex refuses a `CODEX_HOME` inside it),
//!   and an empty `work`, the working directory; the whole directory is
//!   removed after the run;
//! - the account credential is decrypted only for the run: Codex gets
//!   `auth.json` (mode `0600`) in `home` and a refreshed file is sealed
//!   again; Claude Code gets its OAuth token through the environment;
//! - tools are off where the CLI allows it: Claude Code `--tools ""` with no
//!   MCP servers; Codex without its shell tools (`--disable shell_tool
//!   --disable unified_exec`) and with the read-only sandbox;
//! - input, output, and run time are bounded, and one run executes at a time.
//!
//! Limitations: these flags are not a sandbox against prompt injection, the
//! CLI still reaches its vendor over the network, and processes the CLI
//! spawns itself are not killed together with it.
//!
//! Credentials are sealed with AES-256-GCM under `CROFFLE_ACCOUNT_KEY`, with
//! a random nonce per seal and the provider bound as associated data, so a
//! row copied to another provider fails to open. Errors carry only a
//! [`Fault`], never credential bytes, prompts, or CLI output.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use aes_gcm::Aes256Gcm;
use aes_gcm::aead::{Aead, KeyInit, Payload};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{ChildStdout, Command};
use tokio::sync::{Semaphore, mpsc};
use zeroize::Zeroizing;

use crate::Fault;

/// Selects the adapter: `echo` (default when unset), `codex`, or `claude`.
pub const AI: &str = "CROFFLE_AI";
/// 64 hex characters: the AES-256 key sealing account credentials.
pub const ACCOUNT_KEY: &str = "CROFFLE_ACCOUNT_KEY";
/// Absolute RAM-backed directory for per-run scratch directories.
pub const RUNTIME_DIR: &str = "CROFFLE_AI_RUNTIME_DIR";
/// Runtime directory used when [`RUNTIME_DIR`] is not set.
pub const DEFAULT_RUNTIME_DIR: &str = "/dev/shm";

/// Largest credential accepted by [`import`], in bytes.
pub const MAX_CREDENTIAL: usize = 64 * 1024;
/// Largest prompt passed to a CLI, in bytes.
pub const MAX_PROMPT: usize = 64 * 1024;
/// Longest reply kept from a CLI, in bytes; the run is stopped beyond it.
pub const MAX_OUTPUT: usize = 16 * 1024;
/// Time limit of one CLI run.
pub const TIMEOUT: Duration = Duration::from_secs(180);

/// Arguments after `codex`; `-` reads the prompt from stdin.
pub const CODEX_ARGS: &[&str] = &[
    "--disable",
    "shell_tool",
    "--disable",
    "unified_exec",
    "exec",
    "--sandbox",
    "read-only",
    "--skip-git-repo-check",
    "--ephemeral",
    "--ignore-user-config",
    "--ignore-rules",
    "--color",
    "never",
    "-",
];
/// Arguments after `claude`; without a prompt argument it reads stdin.
pub const CLAUDE_ARGS: &[&str] = &[
    "--print",
    "--tools",
    "",
    "--output-format",
    "text",
    "--no-session-persistence",
    "--strict-mcp-config",
    "--disable-slash-commands",
];

const CHILD_PATH: &str = "/usr/local/bin:/usr/bin:/bin";
const CODEX_AUTH: &str = "auth.json";
const MAX_TOKEN: usize = 4096;

/// Produces a reply to a prompt, streaming parts of it to `delta`.
///
/// The concatenated deltas equal the returned reply. A closed `delta`
/// receiver does not stop the reply.
#[async_trait::async_trait]
pub trait Adapter: Send + Sync {
    async fn complete(&self, prompt: &str, delta: mpsc::Sender<String>) -> Result<String, Fault>;
}

/// Replies with the prompt itself, as one delta.
pub struct Echo;

#[async_trait::async_trait]
impl Adapter for Echo {
    async fn complete(&self, prompt: &str, delta: mpsc::Sender<String>) -> Result<String, Fault> {
        forward(&delta, prompt.to_owned()).await;
        Ok(prompt.to_owned())
    }
}

/// A delta is a preview; the reply is returned and persisted whether or not
/// anyone still listens.
async fn forward(delta: &mpsc::Sender<String>, text: String) {
    // A closed receiver means the client left; the reply still completes.
    let _ = delta.send(text).await;
}

/// Vendor CLI that holds an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Codex,
    Claude,
}

impl Provider {
    /// Name used in configuration, storage, and as the executable name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
        }
    }

    fn aad(self) -> String {
        format!("croffle.accounts.v1/{}", self.as_str())
    }

    /// Checks an imported credential and returns the bytes to store: Codex
    /// takes `auth.json` (a JSON object), Claude Code the OAuth token from
    /// `claude setup-token`, surrounding whitespace ignored.
    fn credential(self, bytes: &[u8]) -> Result<&[u8], Fault> {
        if bytes.len() > MAX_CREDENTIAL {
            return Err(Fault::Invalid);
        }
        match self {
            Self::Codex => {
                serde_json::from_slice::<BTreeMap<String, serde::de::IgnoredAny>>(bytes)
                    .map_err(|_| Fault::Invalid)?;
                Ok(bytes)
            }
            Self::Claude => {
                let token = bytes.trim_ascii();
                if token.is_empty()
                    || token.len() > MAX_TOKEN
                    || !token.iter().all(u8::is_ascii_graphic)
                {
                    return Err(Fault::Invalid);
                }
                Ok(token)
            }
        }
    }
}

impl FromStr for Provider {
    type Err = Fault;

    fn from_str(name: &str) -> Result<Self, Fault> {
        match name {
            "codex" => Ok(Self::Codex),
            "claude" => Ok(Self::Claude),
            _ => Err(Fault::Invalid),
        }
    }
}

/// Account credentials sealed in `croffle.accounts`, one per provider.
#[derive(Clone)]
pub struct Vault {
    pool: PgPool,
    cipher: Aes256Gcm,
}

impl Vault {
    /// `key` is 64 hex characters.
    pub fn new(pool: PgPool, key: &str) -> Result<Self, Fault> {
        let mut bytes = Zeroizing::new([0_u8; 32]);
        hex::decode_to_slice(key, bytes.as_mut_slice()).map_err(|_| Fault::Invalid)?;
        let cipher = Aes256Gcm::new_from_slice(bytes.as_slice()).map_err(|_| Fault::Invalid)?;
        Ok(Self { pool, cipher })
    }

    /// Reads the key from [`ACCOUNT_KEY`] through `lookup`; missing or
    /// malformed is [`Fault::Invalid`].
    pub fn from_lookup(
        pool: PgPool,
        lookup: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Self, Fault> {
        let key = lookup(ACCOUNT_KEY).ok_or(Fault::Invalid)?;
        Self::new(pool, key.to_str().ok_or(Fault::Invalid)?)
    }

    /// Validates and seals a credential, replacing the provider's previous
    /// one.
    pub async fn import(&self, provider: Provider, bytes: &[u8]) -> Result<(), Fault> {
        self.store(provider, provider.credential(bytes)?).await
    }

    async fn store(&self, provider: Provider, secret: &[u8]) -> Result<(), Fault> {
        let mut nonce = [0_u8; 12];
        getrandom::fill(&mut nonce).map_err(|_| Fault::Unavailable)?;
        let aad = provider.aad();
        let sealed = self
            .cipher
            .encrypt(
                (&nonce).into(),
                Payload {
                    msg: secret,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| Fault::Unavailable)?;
        sqlx::query(
            "INSERT INTO croffle.accounts (provider, nonce, sealed) VALUES ($1, $2, $3) \
             ON CONFLICT (provider) DO UPDATE \
             SET nonce = EXCLUDED.nonce, sealed = EXCLUDED.sealed, updated_at = now()",
        )
        .bind(provider.as_str())
        .bind(nonce.as_slice())
        .bind(sealed)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Missing, tampered, or foreign-key credentials are all
    /// [`Fault::Unavailable`].
    async fn open(&self, provider: Provider) -> Result<Zeroizing<Vec<u8>>, Fault> {
        let (nonce, sealed): (Vec<u8>, Vec<u8>) =
            sqlx::query_as("SELECT nonce, sealed FROM croffle.accounts WHERE provider = $1")
                .bind(provider.as_str())
                .fetch_optional(&self.pool)
                .await?
                .ok_or(Fault::Unavailable)?;
        let nonce: &[u8; 12] = nonce
            .as_slice()
            .try_into()
            .map_err(|_| Fault::Unavailable)?;
        let aad = provider.aad();
        self.cipher
            .decrypt(
                nonce.into(),
                Payload {
                    msg: &sealed,
                    aad: aad.as_bytes(),
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| Fault::Unavailable)
    }
}

/// Seals `bytes` as the account of `provider` (`codex` or `claude`) with the
/// key from [`ACCOUNT_KEY`]. Input is at most [`MAX_CREDENTIAL`] bytes.
pub async fn import(pool: &PgPool, provider: &str, bytes: &[u8]) -> Result<(), Fault> {
    let provider = provider.parse()?;
    Vault::from_lookup(pool.clone(), |name| std::env::var_os(name))?
        .import(provider, bytes)
        .await
}

/// The adapter selected by the process environment; see [`configured_from`].
pub fn configured(pool: PgPool) -> Result<Arc<dyn Adapter>, Fault> {
    configured_from(pool, |name| std::env::var_os(name))
}

/// Selects the adapter from variables read through `lookup`. [`AI`] unset or
/// `echo` needs nothing else. `codex` and `claude` need [`ACCOUNT_KEY`]
/// ([`Fault::Invalid`] otherwise) and the executable of that name in an
/// absolute `PATH` directory ([`Fault::Unavailable`] otherwise);
/// [`RUNTIME_DIR`] must be absolute when set.
pub fn configured_from(
    pool: PgPool,
    lookup: impl Fn(&str) -> Option<OsString>,
) -> Result<Arc<dyn Adapter>, Fault> {
    let provider = match lookup(AI) {
        None => return Ok(Arc::new(Echo)),
        Some(name) => match name.to_str().ok_or(Fault::Invalid)? {
            "echo" => return Ok(Arc::new(Echo)),
            name => name.parse::<Provider>()?,
        },
    };
    let vault = Vault::from_lookup(pool, &lookup)?;
    let runtime = match lookup(RUNTIME_DIR) {
        None => PathBuf::from(DEFAULT_RUNTIME_DIR),
        Some(dir) if Path::new(&dir).is_absolute() => PathBuf::from(dir),
        Some(_) => return Err(Fault::Invalid),
    };
    let program = lookup("PATH")
        .and_then(|path| find_program(&path, provider.as_str()))
        .ok_or(Fault::Unavailable)?;
    Ok(Arc::new(Cli::new(vault, provider, program, runtime)))
}

fn find_program(path: &OsStr, name: &str) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|candidate| {
            fs::metadata(candidate)
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
}

/// A vendor CLI adapter; see the module documentation for its contract.
pub struct Cli {
    vault: Vault,
    provider: Provider,
    program: PathBuf,
    runtime: PathBuf,
    timeout: Duration,
    slot: Semaphore,
}

impl Cli {
    /// Runs `program` for `provider`, with scratch directories under the
    /// RAM-backed `runtime` directory and the [`TIMEOUT`] limit.
    pub fn new(vault: Vault, provider: Provider, program: PathBuf, runtime: PathBuf) -> Self {
        Self {
            vault,
            provider,
            program,
            runtime,
            timeout: TIMEOUT,
            slot: Semaphore::new(1),
        }
    }

    /// Replaces the run time limit.
    pub fn with_timeout(self, timeout: Duration) -> Self {
        Self { timeout, ..self }
    }

    fn command(&self, scratch: &Scratch, secret: &[u8]) -> Result<Command, Fault> {
        let home = &scratch.home;
        let mut path = OsString::new();
        if let Some(dir) = self.program.parent() {
            path.push(dir);
            path.push(":");
        }
        path.push(CHILD_PATH);
        let mut command = Command::new(&self.program);
        command
            .env_clear()
            .env("PATH", path)
            .env("HOME", home)
            .env("TMPDIR", &scratch.tmp)
            .current_dir(&scratch.work)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        match self.provider {
            Provider::Codex => {
                write_private(&home.join(CODEX_AUTH), secret)?;
                command.env("CODEX_HOME", home).args(CODEX_ARGS);
            }
            Provider::Claude => {
                command
                    .env("CLAUDE_CODE_OAUTH_TOKEN", OsStr::from_bytes(secret))
                    .env("CLAUDE_CONFIG_DIR", home)
                    .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
                    .env("DISABLE_AUTOUPDATER", "1")
                    .args(CLAUDE_ARGS);
            }
        }
        Ok(command)
    }

    /// Seals `auth.json` again when Codex refreshed it during the run.
    async fn keep_refreshed(&self, home: &Path, original: &[u8]) -> Result<(), Fault> {
        let Some(current) = read_private(&home.join(CODEX_AUTH)) else {
            return Ok(());
        };
        match Provider::Codex.credential(&current) {
            Ok(current) if current != original => self.vault.store(Provider::Codex, current).await,
            _ => Ok(()),
        }
    }
}

#[async_trait::async_trait]
impl Adapter for Cli {
    async fn complete(&self, prompt: &str, delta: mpsc::Sender<String>) -> Result<String, Fault> {
        if prompt.trim().is_empty() || prompt.len() > MAX_PROMPT {
            return Err(Fault::Invalid);
        }
        let _slot = self.slot.acquire().await.map_err(|_| Fault::Unavailable)?;
        let secret = self.vault.open(self.provider).await?;
        let scratch = Scratch::create(&self.runtime)?;
        let command = self.command(&scratch, &secret)?;
        let reply = tokio::time::timeout(self.timeout, run(command, prompt, &delta))
            .await
            .unwrap_or(Err(Fault::Unavailable));
        if self.provider == Provider::Codex {
            self.keep_refreshed(&scratch.home, &secret).await?;
        }
        reply
    }
}

async fn run(
    mut command: Command,
    prompt: &str,
    delta: &mpsc::Sender<String>,
) -> Result<String, Fault> {
    let mut child = command.spawn().map_err(|_| Fault::Unavailable)?;
    let mut stdin = child.stdin.take().ok_or(Fault::Unavailable)?;
    let mut stdout = child.stdout.take().ok_or(Fault::Unavailable)?;
    let input = prompt.as_bytes().to_vec();
    let feed = tokio::spawn(async move {
        stdin.write_all(&input).await?;
        stdin.shutdown().await
    });
    let (reply, truncated) = read_reply(&mut stdout, delta).await?;
    if truncated {
        // Stopping the CLI also unblocks a feed it never drained.
        child.start_kill().map_err(|_| Fault::Unavailable)?;
    }
    let fed = feed.await.map_err(|_| Fault::Unavailable)?;
    let status = child.wait().await.map_err(|_| Fault::Unavailable)?;
    if reply.is_empty() || (!truncated && (fed.is_err() || !status.success())) {
        return Err(Fault::Unavailable);
    }
    Ok(reply)
}

/// Reads UTF-8 stdout up to [`MAX_OUTPUT`] bytes and streams it without
/// surrounding whitespace, so the deltas add up to the returned reply.
/// Returns whether the output was cut at the limit.
async fn read_reply(
    stdout: &mut ChildStdout,
    delta: &mpsc::Sender<String>,
) -> Result<(String, bool), Fault> {
    let mut text = String::new();
    let mut pending = Vec::new();
    let mut sent = 0;
    let mut buf = [0_u8; 4096];
    loop {
        let read = stdout
            .read(&mut buf)
            .await
            .map_err(|_| Fault::Unavailable)?;
        if read == 0 {
            if !pending.is_empty() {
                return Err(Fault::Unavailable);
            }
            return Ok((text.trim().to_owned(), false));
        }
        pending.extend_from_slice(&buf[..read]);
        let valid = match std::str::from_utf8(&pending) {
            Ok(valid) => valid,
            Err(err) if err.error_len().is_none() => {
                std::str::from_utf8(&pending[..err.valid_up_to()])
                    .map_err(|_| Fault::Unavailable)?
            }
            Err(_) => return Err(Fault::Unavailable),
        };
        let keep = valid.floor_char_boundary(MAX_OUTPUT - text.len());
        let truncated = keep < valid.len();
        text.push_str(&valid[..keep]);
        let consumed = valid.len();
        let start = sent.max(text.len() - text.trim_start().len());
        let end = text.trim_end().len();
        if end > start {
            forward(delta, text[start..end].to_owned()).await;
            sent = end;
        }
        if truncated {
            return Ok((text.trim().to_owned(), true));
        }
        pending.drain(..consumed);
    }
}

/// Per-run directory with `home`, `tmp`, and the empty working directory
/// `work`, removed on drop.
struct Scratch {
    root: PathBuf,
    home: PathBuf,
    tmp: PathBuf,
    work: PathBuf,
}

impl Scratch {
    fn create(base: &Path) -> Result<Self, Fault> {
        let base = base.canonicalize().map_err(|_| Fault::Unavailable)?;
        if !ram_backed(&base) {
            return Err(Fault::Unavailable);
        }
        let mut id = [0_u8; 16];
        getrandom::fill(&mut id).map_err(|_| Fault::Unavailable)?;
        let root = base.join(format!("croffle-ai-{}", hex::encode(id)));
        let mut builder = DirBuilder::new();
        builder.mode(0o700);
        builder.create(&root).map_err(|_| Fault::Unavailable)?;
        // From here on, drop removes whatever was created.
        let scratch = Self {
            home: root.join("home"),
            tmp: root.join("tmp"),
            work: root.join("work"),
            root,
        };
        builder
            .create(&scratch.home)
            .and_then(|()| builder.create(&scratch.tmp))
            .and_then(|()| builder.create(&scratch.work))
            .map_err(|_| Fault::Unavailable)?;
        Ok(scratch)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // Drop cannot report a failure; the directory lives in RAM only.
        // `remove_dir_all` does not follow symbolic links.
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), Fault> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut file| file.write_all(bytes))
        .map_err(|_| Fault::Unavailable)
}

/// Reads a regular file (not a link) of at most [`MAX_CREDENTIAL`] bytes.
fn read_private(path: &Path) -> Option<Zeroizing<Vec<u8>>> {
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Zeroizing::new(Vec::new());
    File::open(path)
        .ok()?
        .take(MAX_CREDENTIAL as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_CREDENTIAL).then_some(bytes)
}

/// Whether the mount holding `path` (canonical) is `tmpfs` or `ramfs`,
/// according to `/proc/self/mountinfo`.
fn ram_backed(path: &Path) -> bool {
    let Ok(mounts) = fs::read_to_string("/proc/self/mountinfo") else {
        return false;
    };
    let mut best: Option<(usize, bool)> = None;
    for line in mounts.lines() {
        let mut fields = line.split(' ');
        let Some(point) = fields.nth(4).map(unescape) else {
            continue;
        };
        let Some(kind) = fields.skip_while(|field| *field != "-").nth(1) else {
            continue;
        };
        let depth = point.components().count();
        // Later lines mount over earlier ones at the same point.
        if path.starts_with(&point) && best.is_none_or(|(best, _)| depth >= best) {
            best = Some((depth, matches!(kind, "tmpfs" | "ramfs")));
        }
    }
    best.is_some_and(|(_, ram)| ram)
}

/// Decodes the `\ooo` octal escapes of a mountinfo path.
fn unescape(field: &str) -> PathBuf {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = bytes
            .get(i + 1..i + 4)
            .filter(|_| bytes[i] == b'\\')
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        match code {
            Some(byte) => {
                out.push(byte);
                i += 4;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    PathBuf::from(OsString::from_vec(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescapes_mountinfo_paths() {
        assert_eq!(unescape(r"/mnt/a\040b"), PathBuf::from("/mnt/a b"));
        assert_eq!(unescape(r"/x\134y"), PathBuf::from(r"/x\y"));
        assert_eq!(unescape(r"/trailing\04"), PathBuf::from(r"/trailing\04"));
    }

    #[test]
    fn validates_credentials_per_provider() {
        assert_eq!(
            Provider::Claude.credential(b"  sk-test-token\n"),
            Ok(&b"sk-test-token"[..])
        );
        for bad in [
            &b""[..],
            b" \n",
            b"two words",
            b"tab\there",
            "caf\u{e9}".as_bytes(),
        ] {
            assert_eq!(Provider::Claude.credential(bad), Err(Fault::Invalid));
        }
        assert!(Provider::Codex.credential(br#"{"tokens":{}}"#).is_ok());
        for bad in [&b""[..], b"[]", b"null", b"{", br#"{"a":1} x"#] {
            assert_eq!(Provider::Codex.credential(bad), Err(Fault::Invalid));
        }
        let oversized = vec![b'a'; MAX_CREDENTIAL + 1];
        assert_eq!(Provider::Claude.credential(&oversized), Err(Fault::Invalid));
    }

    #[test]
    fn parses_providers_strictly() {
        assert_eq!("codex".parse(), Ok(Provider::Codex));
        assert_eq!("claude".parse(), Ok(Provider::Claude));
        for bad in ["", "echo", "Codex", " claude"] {
            assert_eq!(bad.parse::<Provider>(), Err(Fault::Invalid));
        }
    }
}
