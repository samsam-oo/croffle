//! Operator-owned secret readers, live metadata and 1Password item edits.
//! The caller selects a configured kind, never a path, command, or endpoint.

mod browse;
mod command;
mod edit;
#[cfg(all(test, unix))]
mod test_program;
mod vault;
mod worker;

pub use browse::{Browse, Choice, Listing};
pub use edit::Edit;
pub use worker::{WORKER, run_worker, smoke};

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize};
use tokio::sync::{Semaphore, SemaphorePermit};
use tokio::time::Instant;
use zeroize::{Zeroize, Zeroizing};

pub type Config = BTreeMap<String, String>;
pub const MAX_VALUE: usize = 64 * 1024;
/// All logins of an account at once: names and sites, never a value.
pub const MAX_LOGINS: usize = 1024 * 1024;
const LIMIT: Duration = Duration::from_secs(15);
// Listing covers the whole account, however few of its logins are wanted.
const LIST_LIMIT: Duration = Duration::from_secs(60);
const MAX_CATALOG: usize = 32 * 1024;
const MAX_OUTPUT: usize = 512 * 1024;
// What `op item list` prints, under 1 KiB for a usual login.
const MAX_LIST: usize = 8 * 1024 * 1024;
const MANAGED_CLI_ROOT: &str = "/opt/croffle/cli";
// Only these reader hosts can isolate dcli from the system keyring. Clients
// on other platforms can still select a supported node's advertised schema.
const DCLI_SUPPORTED: bool = cfg!(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
));
static SLOTS: Semaphore = Semaphore::const_new(4);

/// Waits for one of the places in order of arrival. One screen asks for
/// several lists at once, beside lookups in the background.
async fn place(deadline: Instant) -> Result<SemaphorePermit<'static>, Failure> {
    match tokio::time::timeout_at(deadline, SLOTS.acquire()).await {
        Ok(Ok(place)) => Ok(place),
        _ => Err(Failure::Busy),
    }
}
#[cfg(target_os = "macos")]
static PROMPT: Semaphore = Semaphore::const_new(1);

/// Why a reader gave no answer. Safe to log: it says nothing about the
/// account, and what the program printed is never part of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Not something this reader is set up to do.
    Refused,
    /// No place became free among the readers that run.
    Busy,
    Timeout,
    TooLarge,
    /// The program could not be started, or ended with an error.
    Exit,
    Unreadable,
}

impl Failure {
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Refused => "refused",
            Self::Busy => "busy",
            Self::Timeout => "timeout",
            Self::TooLarge => "output too large",
            Self::Exit => "nonzero exit",
            Self::Unreadable => "unreadable answer",
        }
    }

    // The worker's exit code is all that it tells about a failure. 1 is any
    // other, and Rust uses 101 for a panic.
    const fn code(self) -> u8 {
        match self {
            Self::Refused => 10,
            Self::Timeout => 11,
            Self::TooLarge => 12,
            Self::Unreadable => 13,
            Self::Busy | Self::Exit => 1,
        }
    }

    const fn of(code: Option<i32>) -> Self {
        match code {
            Some(10) => Self::Refused,
            Some(11) => Self::Timeout,
            Some(12) => Self::TooLarge,
            Some(13) => Self::Unreadable,
            _ => Self::Exit,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub id: String,
    pub label: String,
    pub kind: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schema {
    pub kind: String,
    pub fields: Vec<Field>,
}

fn identifier(id: &str) -> bool {
    id.len() <= 48
        && id.starts_with(|c: char| c.is_ascii_alphabetic())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

/// Providers that expose a live catalog and origin-matched logins.
pub fn is_live(kind: &str) -> bool {
    matches!(kind, "op" | "dcli")
}

fn builtin(kind: &str) -> Option<Vec<Field>> {
    let (id, label) = match kind {
        "op" => ("token", "Service account token"),
        "dcli" => ("token", "Service device keys"),
        "bw" => ("session", "CLI session key"),
        "bws" => ("token", "Access token"),
        "vault" => ("token", "Vault token"),
        "keychain" => return Some(Vec::new()),
        _ => return None,
    };
    Some(vec![Field {
        id: id.into(),
        label: label.into(),
        kind: "api_key".into(),
    }])
}

impl Schema {
    fn valid(&self) -> bool {
        if let Some(fields) = builtin(&self.kind) {
            return fields == self.fields;
        }
        let mut ids = HashSet::new();
        identifier(&self.kind)
            && !self.kind.bytes().any(|b| b.is_ascii_uppercase())
            && self.fields.len() <= 16
            && self.fields.iter().all(|field| {
                identifier(&field.id)
                    && ids.insert(&field.id)
                    && !field.label.trim().is_empty()
                    && field.label.len() <= 96
                    && !field.label.chars().any(char::is_control)
                    && matches!(
                        field.kind.as_str(),
                        "text"
                            | "email"
                            | "url"
                            | "password"
                            | "concealed"
                            | "otp"
                            | "api_key"
                            | "ssh_key"
                            | "file"
                            | "custom"
                    )
            })
    }

    pub fn accepts(&self, config: &Config) -> bool {
        config.len() == self.fields.len()
            && config.values().map(String::len).sum::<usize>() <= 16 * 1024
            && self.fields.iter().all(|field| {
                config.get(&field.id).is_some_and(|value| {
                    if value.is_empty() {
                        return false;
                    }
                    match self.kind.as_str() {
                        "dcli" => value
                            .strip_prefix("dls_")
                            .and_then(|keys| keys.split_once('_'))
                            .is_some_and(|(access, payload)| {
                                !access.is_empty()
                                    && !payload.is_empty()
                                    && !payload.contains('_')
                                    && value.bytes().all(|b| b.is_ascii_graphic())
                            }),
                        "op" | "bw" | "bws" | "vault" => {
                            value.bytes().all(|b| b.is_ascii_graphic())
                        }
                        _ => !value.contains('\0'),
                    }
                })
            })
    }
}

/// A node may advertise only field metadata, never a program or keychain entry.
pub fn parse_catalog(bytes: &[u8]) -> Option<Vec<Schema>> {
    if bytes.len() > MAX_CATALOG {
        return None;
    }
    let schemas: Vec<Schema> = serde_json::from_slice(bytes).ok()?;
    let mut seen = HashSet::new();
    if !(1..=16).contains(&schemas.len())
        || !schemas
            .iter()
            .all(|schema| schema.valid() && seen.insert(&schema.kind))
    {
        return None;
    }
    Some(schemas)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Setting {
    kind: String,
    program: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    address: Option<String>,
    #[serde(default, deserialize_with = "allowlist")]
    allow: Option<HashSet<String>>,
    fields: Option<Vec<Field>>,
}

// An explicit null, empty or ambiguous list must never remove a restriction.
fn allowlist<'de, D: Deserializer<'de>>(input: D) -> Result<Option<HashSet<String>>, D::Error> {
    let mut allow = HashSet::new();
    for reference in Vec::<String>::deserialize(input)? {
        if !allow.insert(reference) {
            return Err(serde::de::Error::custom("duplicate reference"));
        }
    }
    if allow.is_empty() {
        return Err(serde::de::Error::custom("empty allowlist"));
    }
    Ok(Some(allow))
}

struct Entry {
    schema: Schema,
    reader: Reader,
    allow: Option<HashSet<String>>,
    managed: bool,
}

enum Reader {
    Program {
        path: PathBuf,
        data_dir: Option<PathBuf>,
    },
    Vault(reqwest::Url),
    #[cfg(target_os = "macos")]
    Keychain,
}

impl Setting {
    fn open(self, node: bool) -> Option<Entry> {
        let Self {
            kind,
            program,
            data_dir,
            address,
            allow,
            fields,
        } = self;
        let fields = match (builtin(&kind), fields) {
            (Some(fields), None) | (None, Some(fields)) => fields,
            _ => return None,
        };
        let schema = Schema { kind, fields };
        // A host profile, Keychain or arbitrary helper may have authority
        // beyond the supplied credential. Never grant blanket access to it.
        let kind = schema.kind.as_str();
        if !schema.valid()
            || (kind == "dcli" && !DCLI_SUPPORTED)
            || (allow.is_none() && !is_live(kind) && !matches!(kind, "bws" | "vault"))
            || allow
                .as_ref()
                .is_some_and(|refs| refs.iter().any(|r| !valid_reference(kind, r)))
        {
            return None;
        }
        let reader = match (kind, program, data_dir, address) {
            ("vault", None, None, Some(address)) => {
                let url = reqwest::Url::parse(&address).ok()?;
                if url.scheme() != "https" || url.origin().ascii_serialization() != address {
                    return None;
                }
                Reader::Vault(url)
            }
            ("keychain", None, None, None) if node => {
                #[cfg(target_os = "macos")]
                {
                    Reader::Keychain
                }
                #[cfg(not(target_os = "macos"))]
                return None;
            }
            ("vault" | "keychain", ..) => return None,
            (kind, Some(path), dir, None) if path.is_absolute() && path.is_file() => {
                // Resolve an operator's symlink once; don't follow a changed
                // alias next time a field is requested.
                let path = path.canonicalize().ok()?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    if path.metadata().ok()?.permissions().mode() & 0o111 == 0 {
                        return None;
                    }
                }
                #[cfg(windows)]
                if !path.extension()?.eq_ignore_ascii_case("exe") {
                    return None; // Never run a batch file via cmd.exe.
                }
                let data_dir = match dir {
                    Some(d) if kind == "bw" && d.is_absolute() && d.is_dir() => {
                        Some(d.canonicalize().ok()?)
                    }
                    None if kind != "bw" => None,
                    _ => return None,
                };
                Reader::Program { path, data_dir }
            }
            _ => return None,
        };
        Some(Entry {
            schema,
            reader,
            allow,
            managed: false,
        })
    }
}

#[derive(Default)]
pub struct Registry(Vec<Entry>);

impl Registry {
    /// A malformed or ambiguous operator list disables the readers; never
    /// fall back to an executable on PATH or expose an error with its content.
    pub fn load(node: bool) -> Self {
        Self::configured(
            node,
            std::env::var_os("CROFFLE_VAULT_PROVIDERS").as_deref(),
            std::env::var_os("CROFFLE_MANAGED_VAULT_CLI").as_deref(),
            Path::new(MANAGED_CLI_ROOT),
        )
    }

    fn configured(node: bool, raw: Option<&OsStr>, managed: Option<&OsStr>, root: &Path) -> Self {
        // Presence alone overrides discovery, even for empty or non-UTF-8 input.
        if let Some(raw) = raw {
            return raw
                .to_str()
                .and_then(|raw| Self::parse(raw, node))
                .unwrap_or_default();
        }
        if node || managed != Some(OsStr::new("1")) {
            return Self::default();
        }

        // Only readers whose entire authority comes from the supplied token.
        // In particular, bw requires an operator-owned profile and allowlist.
        let bin = root.join("vault/bin");
        Self(
            ["op", "dcli", "bws"]
                .into_iter()
                .filter_map(|kind| {
                    let mut entry = Setting {
                        kind: kind.into(),
                        program: Some(bin.join(kind)),
                        data_dir: None,
                        address: None,
                        allow: None,
                        fields: None,
                    }
                    .open(false)?;
                    // The installer publishes symlinks. Never send credentials
                    // through an alias to another tool or outside the volume.
                    let Reader::Program { path, .. } = &entry.reader else {
                        return None;
                    };
                    let relative = path.strip_prefix(root).ok()?;
                    entry.managed = true;
                    (relative.iter().eq(["vault", "bin", kind])
                        || relative.iter().eq([kind, "package", kind]))
                    .then_some(entry)
                })
                .collect(),
        )
    }

    fn parse(raw: &str, node: bool) -> Option<Self> {
        if raw.len() > MAX_CATALOG {
            return None;
        }
        let settings: Vec<Setting> = serde_json::from_str(raw).ok()?;
        if settings.len() > 16 {
            return None;
        }
        let mut entries: Vec<Entry> = Vec::with_capacity(settings.len());
        for setting in settings {
            if entries
                .iter()
                .any(|entry| entry.schema.kind == setting.kind)
            {
                return None;
            }
            entries.push(setting.open(node)?);
        }
        Some(Self(entries))
    }

    pub fn schemas(&self) -> impl ExactSizeIterator<Item = &Schema> {
        self.0.iter().map(|entry| &entry.schema)
    }

    /// Only auto-discovered login readers qualify, even when an operator
    /// explicitly selects the very same executable without an allowlist.
    pub fn is_managed_login(&self, kind: &str) -> bool {
        matches!(kind, "op" | "dcli") && self.0.iter().any(|e| e.managed && e.schema.kind == kind)
    }

    fn authorized(&self, kind: &str, config: &Config, reference: &str) -> Option<&Entry> {
        let entry = self.0.iter().find(|e| e.schema.kind == kind)?;
        if !entry.schema.accepts(config)
            || !valid_reference(kind, reference)
            || entry
                .allow
                .as_ref()
                .is_some_and(|refs| !refs.contains(reference))
        {
            return None;
        }
        Some(entry)
    }

    /// The host authorizes the selection before starting a one-shot worker.
    /// No CLI, Keychain call or provider network client runs in this process.
    pub async fn resolve(&self, kind: &str, config: &Config, reference: &str) -> Option<String> {
        let entry = self.authorized(kind, config, reference)?;
        let started = Instant::now();
        let _slot = place(started + LIMIT).await.ok()?;
        #[cfg(target_os = "macos")]
        let _prompt = if matches!(entry.reader, Reader::Keychain) {
            Some(PROMPT.try_acquire().ok()?)
        } else {
            None
        };
        tokio::time::timeout_at(started + LIMIT, worker::lookup(entry, config, reference))
            .await
            .ok()?
    }

    // Apply this policy on both sides of the worker boundary. An exact
    // reference allowlist never authorizes enumerating even one title.
    fn discoverable(&self, kind: &str, config: &Config, browse: &Browse) -> Option<&Entry> {
        let entry = self.0.iter().find(|e| e.schema.kind == kind)?;
        (browse.valid_for(kind)
            && entry.schema.accepts(config)
            && (entry.allow.is_none() || matches!(browse, Browse::Test)))
        .then_some(entry)
    }

    pub async fn browse(
        &self,
        kind: &str,
        config: &Config,
        browse: &Browse,
    ) -> Result<Listing, Failure> {
        let entry = self
            .discoverable(kind, config, browse)
            .ok_or(Failure::Refused)?;
        let deadline = Instant::now() + browse.limit();
        let _slot = place(deadline).await?;
        tokio::time::timeout_at(deadline, worker::browse(entry, config, browse))
            .await
            .map_err(|_| Failure::Timeout)?
    }

    // Recheck inside the worker. An allowlist grants only individual reads,
    // never authority to fetch and replace the whole item.
    fn editable(&self, kind: &str, config: &Config, edit: &Edit) -> Option<&Entry> {
        if kind != "op" {
            return None;
        }
        let entry = self.0.iter().find(|e| e.schema.kind == kind)?;
        (entry.allow.is_none() && entry.schema.accepts(config) && edit.valid()).then_some(entry)
    }

    pub async fn edit(&self, kind: &str, config: &Config, edit: &Edit) -> Option<()> {
        let entry = self.editable(kind, config, edit)?;
        let deadline = Instant::now() + LIMIT;
        let _slot = place(deadline).await.ok()?;
        tokio::time::timeout_at(deadline, worker::edit(entry, config, edit))
            .await
            .ok()?
    }

    /// A private node frame selects exactly one operation. A failed browse
    /// or edit must never fall back to resolving a secret.
    pub async fn resolve_frame(&self, data: Vec<u8>) -> Result<String, Failure> {
        let request = worker::parse(&Zeroizing::new(data)).ok_or(Failure::Refused)?;
        if let Some(edit) = &request.edit {
            self.edit(&request.kind, &request.config, edit)
                .await
                .ok_or(Failure::Exit)?;
            return Ok(worker::EDITED.to_owned());
        }
        if let Some(browse) = &request.browse {
            let listing = self.browse(&request.kind, &request.config, browse).await?;
            return serde_json::to_string(&listing).map_err(|_| Failure::Unreadable);
        }
        let reference = request.reference.as_deref().ok_or(Failure::Refused)?;
        self.resolve(&request.kind, &request.config, reference)
            .await
            .ok_or(Failure::Exit)
    }

    // Private to this crate: called by the child, never as a failure fallback.
    async fn execute(&self, kind: &str, config: &Config, reference: &str) -> Option<String> {
        let entry = self.authorized(kind, config, reference)?;
        let value = match &entry.reader {
            Reader::Program { path, .. } if kind == "dcli" => {
                browse::dashlane::resolve(path, config, reference).await
            }
            Reader::Program { path, data_dir } => {
                command::run(path, data_dir.as_deref(), kind, config, reference).await
            }
            Reader::Vault(url) => vault::read(url, config.get("token")?, reference).await,
            #[cfg(target_os = "macos")]
            Reader::Keychain => keychain(reference),
        }?;
        checked(value)
    }
}

fn checked(mut value: String) -> Option<String> {
    if value.len() > MAX_VALUE || value.is_empty() || value.contains('\0') {
        value.zeroize();
        return None;
    }
    Some(value)
}

#[cfg(target_os = "macos")]
fn keychain(reference: &str) -> Option<String> {
    use security_framework::passwords::{PasswordOptions, generic_password};
    // A consent prompt may block. The host holds the single prompt permit
    // and terminates this entire process when the deadline expires.
    let (service, account) = reference.split_once('/')?;
    let options = PasswordOptions::new_generic_password(service, account);
    String::from_utf8(generic_password(options).ok()?).ok()
}

fn uuid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

fn component(s: &str) -> bool {
    !matches!(s, "" | "." | "..")
        && s.trim() == s
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b' '))
}

fn op_reference(reference: &str) -> bool {
    let Some(path) = reference.strip_prefix("op://") else {
        return false;
    };
    let path = match path.split_once('?') {
        None => path,
        Some((path, "attribute=otp" | "attr=otp" | "ssh-format=openssh")) => path,
        Some(_) => return false,
    };
    let mut parts = path.split('/');
    matches!(parts.clone().count(), 3 | 4) && parts.all(component)
}

pub fn valid_reference(kind: &str, reference: &str) -> bool {
    if reference.trim().is_empty()
        || reference.len() > 2048
        || reference.chars().any(char::is_control)
    {
        return false;
    }
    match kind {
        "op" => op_reference(reference),
        "dcli" => browse::dashlane_reference(reference).is_some(),
        "bw" => {
            matches!(reference.split_once('/'), Some((id,"password" | "username" | "totp")) if uuid(id))
        }
        "bws" => uuid(reference),
        "vault" => vault::parts(reference).is_some(),
        "keychain" => reference.split_once('/').is_some_and(|(service, account)| {
            !service.is_empty()
                && service.trim() == service
                && !account.is_empty()
                && account.trim() == account
                && !account.contains('/')
        }),
        _ => identifier(kind),
    }
}

#[cfg(test)]
mod tests;
