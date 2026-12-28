//! One request per child process. Its caller supplies only the chosen operator
//! profile in an otherwise clean environment. Neither the private request
//! nor a node frame can specify a command, reader endpoint or authorization policy.

use std::collections::HashSet;
use std::io::{IsTerminal, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use serde::de::{Error as _, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use zeroize::{Zeroize, Zeroizing};

use super::{
    Browse, Choice, Config, Edit, Entry, Field, Listing, MAX_VALUE, Reader, Registry, Setting,
    browse, builtin, checked, command,
};

pub const WORKER: &str = "--croffle-vault-reader";
pub(super) const EDITED: &str = "edited";
const PROFILE: &str = "CROFFLE_VAULT_READER_PROFILE";
const MAX_REQUEST: usize = 120 * 1024;

// This is constructed from a pinned, validated entry, never from the device
// or the node frame. Operator allowlists contain only nonsecret identifiers.
#[derive(Serialize)]
struct Profile<'a> {
    kind: &'a str,
    program: Option<&'a Path>,
    data_dir: Option<&'a Path>,
    address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    allow: Option<&'a HashSet<String>>,
    fields: Option<&'a [Field]>,
}

impl<'a> From<&'a Entry> for Profile<'a> {
    fn from(entry: &'a Entry) -> Self {
        let (program, data_dir, address) = match &entry.reader {
            Reader::Program { path, data_dir } => (Some(path.as_path()), data_dir.as_deref(), None),
            Reader::Vault(url) => (None, None, Some(url.origin().ascii_serialization())),
            #[cfg(target_os = "macos")]
            Reader::Keychain => (None, None, None),
        };
        let kind = entry.schema.kind.as_str();
        Self {
            kind,
            program,
            data_dir,
            address,
            allow: entry.allow.as_ref(),
            fields: builtin(kind).is_none().then_some(&entry.schema.fields),
        }
    }
}

#[derive(Serialize)]
struct Input<'a> {
    kind: &'a str,
    config: &'a Config,
    #[serde(flatten)]
    action: Action<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Action<'a> {
    Reference(&'a str),
    Browse(&'a Browse),
    Edit(&'a Edit),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    pub(super) kind: String,
    #[serde(deserialize_with = "config")]
    pub(super) config: Config,
    #[serde(default, deserialize_with = "browse::present")]
    pub(super) reference: Option<String>,
    #[serde(default, deserialize_with = "browse::present")]
    pub(super) browse: Option<Browse>,
    #[serde(default, deserialize_with = "browse::present")]
    pub(super) edit: Option<Edit>,
}

// Do not silently replace a credential when a request repeats a key.
fn config<'de, D: Deserializer<'de>>(input: D) -> Result<Config, D::Error> {
    struct Fields;
    impl<'de> Visitor<'de> for Fields {
        type Value = Config;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("distinct provider fields")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Config, M::Error> {
            let mut config = Config::new();
            while let Some(id) = map.next_key::<String>()? {
                if id.len() > 48 || config.len() == 16 || config.contains_key(&id) {
                    return Err(M::Error::custom("invalid field"));
                }
                config.insert(id, map.next_value()?);
            }
            Ok(config)
        }
    }
    input.deserialize_map(Fields)
}

impl Drop for Request {
    fn drop(&mut self) {
        self.reference.zeroize();
        for value in self.config.values_mut() {
            value.zeroize();
        }
    }
}

pub(super) fn parse(bytes: &[u8]) -> Option<Request> {
    if bytes.len() > MAX_REQUEST || !bytes.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let request: Request = serde_json::from_slice(bytes).ok()?;
    match (&request.reference, &request.browse, &request.edit) {
        (Some(_), None, None) => Some(request),
        (None, Some(browse), None) if browse.valid_for(&request.kind) => Some(request),
        (None, None, Some(_)) if request.kind == "op" => Some(request),
        _ => None,
    }
}

fn read() -> Option<Request> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return None;
    }
    let mut bytes = Zeroizing::new(Vec::new());
    stdin
        .lock()
        .take(MAX_REQUEST as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    parse(&bytes)
}

async fn exchange(
    entry: &Entry,
    config: &Config,
    action: Action<'_>,
) -> Option<Zeroizing<Vec<u8>>> {
    // Linux can execute this exact inode even while the installed binary is
    // being replaced. Elsewhere trust the installation path, never PATH.
    #[cfg(target_os = "linux")]
    let exe = Path::new("/proc/self/exe");
    #[cfg(not(target_os = "linux"))]
    let exe = &std::env::current_exe().ok()?;
    let (mut child, _scratch) = command::isolated(exe)?;
    child
        .arg(WORKER)
        .env(PROFILE, serde_json::to_string(&Profile::from(entry)).ok()?);
    let request = Zeroizing::new(
        serde_json::to_vec(&Input {
            kind: &entry.schema.kind,
            config,
            action,
        })
        .ok()?,
    );
    if request.len() > MAX_REQUEST {
        return None;
    }
    command::invoke(child, &request, true).await
}

pub(super) async fn lookup(entry: &Entry, config: &Config, reference: &str) -> Option<String> {
    let response = exchange(entry, config, Action::Reference(reference)).await?;
    checked(command::value(&response)?)
}

pub(super) async fn browse(entry: &Entry, config: &Config, browse: &Browse) -> Option<Listing> {
    let response = exchange(entry, config, Action::Browse(browse)).await?;
    if response.len() > MAX_VALUE {
        return None;
    }
    let listing: Listing = serde_json::from_slice(&response).ok()?;
    (listing.valid_for(&entry.schema.kind, browse) && !listing.contains(config.get("token")?))
        .then_some(listing)
}

pub(super) async fn edit(entry: &Entry, config: &Config, edit: &Edit) -> Option<()> {
    let response = exchange(entry, config, Action::Edit(edit)).await?;
    (response.as_slice() == EDITED.as_bytes()).then_some(())
}

// Losing a row can turn an ambiguous login into an apparent unique match.
// On overflow only, measure the exact savings (including JSON escapes) in
// the existing buffer. Each row is visited at most once per metadata tier.
fn encode_listing(mut listing: Listing) -> Option<Zeroizing<Vec<u8>>> {
    let mut bytes = Zeroizing::new(serde_json::to_vec(&listing).ok()?);
    if bytes.len() <= MAX_VALUE {
        return Some(bytes);
    }
    let mut excess = bytes.len() - MAX_VALUE;
    let mut size = |row: &Choice| {
        bytes.clear();
        serde_json::to_writer(&mut *bytes, row).ok()?;
        Some(bytes.len())
    };
    for edits in [true, false] {
        for row in listing.entries.iter_mut().rev() {
            if (edits && row.version.is_none()) || (!edits && row.username.is_none()) {
                continue;
            }
            let before = size(row)?;
            if edits {
                row.version = None;
                row.website_editable = None;
            } else {
                row.username.zeroize();
            }
            excess = excess.saturating_sub(before - size(row)?);
            if excess == 0 {
                bytes.clear();
                serde_json::to_writer(&mut *bytes, &listing).ok()?;
                return (bytes.len() <= MAX_VALUE).then_some(bytes);
            }
        }
    }
    None
}

#[derive(Serialize)]
struct Reply<'a> {
    value: &'a str,
}

fn serve(node: bool) -> Option<()> {
    let stdout = std::io::stdout();
    if stdout.is_terminal() {
        return None;
    }
    let setting: Setting = serde_json::from_str(&std::env::var(PROFILE).ok()?).ok()?;
    let registry = Registry(vec![setting.open(node)?]);
    let request = read()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let bytes;
    let reply: &[u8] = if let Some(edit) = &request.edit {
        let entry = registry.editable(&request.kind, &request.config, edit)?;
        let Reader::Program { path, .. } = &entry.reader else {
            return None;
        };
        runtime.block_on(super::edit::execute(path, &request.config, edit))?;
        EDITED.as_bytes()
    } else if let Some(browse) = &request.browse {
        let entry = registry.discoverable(&request.kind, &request.config, browse)?;
        let Reader::Program { path, .. } = &entry.reader else {
            return None;
        };
        let listing = match request.kind.as_str() {
            "op" => runtime.block_on(browse::discover_op(path, &request.config, browse)),
            "dcli" => runtime.block_on(browse::dashlane::discover(path, &request.config, browse)),
            _ => None,
        }?;
        if listing.contains(request.config.get("token")?) {
            return None;
        }
        bytes = encode_listing(listing)?;
        &bytes
    } else {
        let value = Zeroizing::new(runtime.block_on(registry.execute(
            &request.kind,
            &request.config,
            request.reference.as_deref()?,
        ))?);
        bytes = Zeroizing::new(serde_json::to_vec(&Reply { value: &value }).ok()?);
        &bytes
    };
    let mut output = stdout.lock();
    output.write_all(reply).ok()?;
    output.flush().ok()
}

/// Internal entry point only. Never initialize tracing, a node or the engine.
pub fn run_worker(node: bool) -> ExitCode {
    if serve(node).is_some() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Operator-only example: no enumeration, no terminal input, no value or
/// diagnostic output. Require an exact operator allowlist for every CLI.
pub async fn smoke() -> ExitCode {
    let Some(request) = read() else {
        return ExitCode::FAILURE;
    };
    let registry = Registry::load(false);
    if matches!(request.kind.as_str(), "op" | "dcli" | "bw" | "bws")
        && let Some(reference) = request.reference.as_deref()
        && let [entry] = registry.0.as_slice()
        && entry
            .allow
            .as_ref()
            .is_some_and(|refs| refs.len() == 1 && refs.contains(reference))
        && let Some(value) = registry
            .resolve(&request.kind, &request.config, reference)
            .await
    {
        drop(Zeroizing::new(value));
        return ExitCode::SUCCESS;
    }
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_catalog_keeps_every_match_and_prefers_usernames_to_edit_controls() {
        let vault = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
        let listing = |logins: bool, count| Listing {
            entries: (0..count)
                .map(|i| {
                    let item = format!("{i:026}");
                    Choice {
                        id: if logins {
                            format!("{vault}/{item}/17")
                        } else {
                            item
                        },
                        label: "a".repeat(512),
                        username: Some(if logins {
                            "\\".repeat(100)
                        } else {
                            "u".repeat(48)
                        }),
                        version: (!logins).then_some(17),
                        website_editable: (!logins).then_some(true),
                        editable: None,
                        kind: None,
                        reference: None,
                    }
                })
                .collect(),
        };
        for logins in [false, true] {
            let input = listing(logins, 100);
            let bytes = encode_listing(input).expect("legacy rows fit");
            assert!(bytes.len() <= MAX_VALUE);
            let output: Listing = serde_json::from_slice(&bytes).expect("listing");
            let browse = if logins {
                Browse::Logins {
                    origin: "https://example.com".into(),
                }
            } else {
                Browse::Items {
                    vault: vault.into(),
                }
            };
            assert!(output.valid_for("op", &browse));
            assert_eq!(output.entries.len(), 100);
            let first = &output.entries[0];
            let last = &output.entries[99];
            if logins {
                assert!(first.username.is_some() && last.username.is_none());
            } else {
                assert!(output.entries.iter().all(|row| row.username.is_some()));
                assert!(first.version.is_some() && last.version.is_none());
            }
        }
        assert!(encode_listing(listing(true, 130)).is_none());
    }

    #[test]
    fn ambiguous_credentials_and_extra_commands_are_not_reader_requests() {
        for request in [
            r#"{"kind":"op","config":{"token":"a","token":"b"},"reference":"op://v/i/f"}"#,
            r#"{"kind":"op","config":{"token":"a"},"reference":"op://v/i/f","program":"/bin/sh"}"#,
            r#"{"kind":"op","config":{"token":"a"},"reference":"op://v/i/f","method":"tools/call"}"#,
            r#"["op",{"token":"a"},"op://v/i/f"]"#,
            r#"{"kind":"op","config":{},"reference":"one","reference":"two"}"#,
            r#"{"kind":"op","config":{},"reference":"one"}{}"#,
            r#"{"kind":"op","config":{},"reference":"one","browse":{"action":"test"}}"#,
            r#"{"kind":"op","config":{},"reference":"one","browse":null}"#,
            r#"{"kind":"op","config":{},"reference":"one","edit":null}"#,
            r#"{"kind":"op","config":{},"browse":{"action":"test"},"edit":null}"#,
            r#"{"kind":"op","config":{},"reference":null,"browse":{"action":"test"}}"#,
            r#"{"kind":"bws","config":{},"browse":{"action":"test"}}"#,
            r#"{"kind":"op","config":{},"browse":{"action":"items","vault":"dashlane"}}"#,
            r#"{"kind":"dcli","config":{},"browse":{"action":"items","vault":"aaaaaaaaaaaaaaaaaaaaaaaaaa"}}"#,
            r#"{"kind":"op","config":{},"browse":{"action":"test","config":{}}}"#,
            r#"{"kind":"op","config":{},"browse":{"action":"vaults","vault":null}}"#,
            r#"{"kind":"op","config":{},"browse":{"action":"vaults","action":"test"}}"#,
            r#"{"kind":"op","config":{},"browse":["test"]}"#,
            r#"{"kind":"op","config":{},"browse":{"action":"items","vault":"--help"}}"#,
            r#"{"kind":"op","config":{},"browse":{"action":"items","vault":"a","item":"b"}}"#,
            r#"{"kind":"op","config":{},"browse":{"action":"exec"}}"#,
            r#"{"kind":"op","config":{}}"#,
        ] {
            assert!(parse(request.as_bytes()).is_none());
        }
        let mut bytes = br#"{"kind":"op","config":{},"reference":"one"}"#.to_vec();
        bytes.resize(MAX_REQUEST + 1, b' ');
        assert!(parse(&bytes).is_none());
    }
}
