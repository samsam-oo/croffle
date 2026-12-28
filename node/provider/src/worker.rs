//! One read per child process. Its caller supplies only the chosen operator
//! profile in an otherwise clean environment. Neither the private request
//! nor a node frame can specify a command, a URL or an authorization policy.

use std::collections::HashSet;
use std::io::{IsTerminal, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use serde::de::{Error as _, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use zeroize::{Zeroize, Zeroizing};

use super::{Config, Entry, Field, Reader, Registry, Setting, builtin, checked, command};

pub const WORKER: &str = "--croffle-vault-reader";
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
    reference: &'a str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    pub(super) kind: String,
    #[serde(deserialize_with = "config")]
    pub(super) config: Config,
    pub(super) reference: String,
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
    serde_json::from_slice(bytes).ok()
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

pub(super) async fn lookup(entry: &Entry, config: &Config, reference: &str) -> Option<String> {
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
            reference,
        })
        .ok()?,
    );
    let response = command::invoke(child, &request, true).await?;
    checked(command::value(&response)?)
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
    let value = Zeroizing::new(runtime.block_on(registry.execute(
        &request.kind,
        &request.config,
        &request.reference,
    ))?);
    let reply = Zeroizing::new(serde_json::to_vec(&Reply { value: &value }).ok()?);
    let mut output = stdout.lock();
    output.write_all(&reply).ok()?;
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
/// diagnostic output. Require an exact operator allowlist even for op/bws.
pub async fn smoke() -> ExitCode {
    let Some(request) = read() else {
        return ExitCode::FAILURE;
    };
    let registry = Registry::load(false);
    if matches!(request.kind.as_str(), "op" | "bw" | "bws")
        && let [entry] = registry.0.as_slice()
        && entry
            .allow
            .as_ref()
            .is_some_and(|refs| refs.len() == 1 && refs.contains(&request.reference))
        && let Some(value) = registry
            .resolve(&request.kind, &request.config, &request.reference)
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
    fn ambiguous_credentials_and_extra_commands_are_not_reader_requests() {
        for request in [
            r#"{"kind":"op","config":{"token":"a","token":"b"},"reference":"op://v/i/f"}"#,
            r#"{"kind":"op","config":{"token":"a"},"reference":"op://v/i/f","program":"/bin/sh"}"#,
            r#"{"kind":"op","config":{"token":"a"},"reference":"op://v/i/f","method":"tools/call"}"#,
            r#"["op",{"token":"a"},"op://v/i/f"]"#,
            r#"{"kind":"op","config":{},"reference":"one","reference":"two"}"#,
            r#"{"kind":"op","config":{},"reference":"one"}{}"#,
        ] {
            assert!(parse(request.as_bytes()).is_none());
        }
        let mut bytes = br#"{"kind":"op","config":{},"reference":"one"}"#.to_vec();
        bytes.resize(MAX_REQUEST + 1, b' ');
        assert!(parse(&bytes).is_none());
    }
}
