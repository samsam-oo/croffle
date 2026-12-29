//! Process protocol. Only fixed selectors and nonsecret item or vault IDs
//! reach argv. The operator chooses trusted absolute executables.

use std::path::Path;
use std::process::Stdio;

use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use zeroize::Zeroizing;

use super::{Config, Failure, MAX_OUTPUT};

#[derive(Serialize)]
struct Request<'a> {
    reference: &'a str,
    config: &'a Config,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    value: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BitwardenResponse {
    success: bool,
    data: BitwardenString,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BitwardenString {
    object: String,
    data: String,
}

#[derive(Deserialize)]
struct BitwardenSecret {
    id: String,
    value: String,
}

// The parent owns the worker's scratch directory, so it gets cleaned even
// when the child and all its descendants have to be killed.
pub(super) fn isolated(path: &Path) -> Option<(Command, tempfile::TempDir)> {
    let mut command = Command::new(path);
    let builder = tempfile::Builder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::PermissionsExt as _;
        let mut builder = builder;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
        builder
    };
    let scratch = builder.tempdir().ok()?;
    let dir = scratch.path();
    command.env_clear().current_dir(dir).env("HOME", dir);
    #[cfg(unix)]
    command.env("PATH", "/usr/bin:/bin").env("TMPDIR", dir);
    #[cfg(windows)]
    command
        .env(
            "SystemRoot",
            std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()),
        )
        .env("TEMP", dir)
        .env("TMP", dir)
        .env("USERPROFILE", dir)
        .env("APPDATA", dir)
        .env("LOCALAPPDATA", dir);
    Some((command, scratch))
}

pub(super) fn op(command: &mut Command, dir: &Path, token: &str) {
    command
        .env("OP_SERVICE_ACCOUNT_TOKEN", token)
        .env("OP_CONFIG_DIR", dir)
        .env("OP_CACHE", "false")
        .env("OP_BIOMETRIC_UNLOCK_ENABLED", "false");
}

pub(super) async fn run(
    path: &Path,
    data_dir: Option<&Path>,
    kind: &str,
    config: &Config,
    reference: &str,
) -> Option<String> {
    let (mut command, scratch) = isolated(path)?;
    let dir = scratch.path();
    let input = Zeroizing::new(match kind {
        "op" => {
            op(&mut command, dir, config.get("token")?);
            command.arg("inject");
            // Only a validated literal op URI, never a template from a caller.
            // Delimit the value so a final newline in the secret survives.
            format!("[{{{{ {reference} }}}}]\n").into_bytes()
        }
        "bw" => {
            let (id, field) = reference.split_once('/')?;
            command
                .args(["get", field, id, "--response", "--nointeraction"])
                .env("BITWARDENCLI_APPDATA_DIR", data_dir?)
                .env("BW_SESSION", config.get("session")?);
            Vec::new()
        }
        "bws" => {
            // This file is constant, contains no credential, and disables
            // session state even if the CLI would otherwise cache it.
            let settings = dir.join("config");
            // bws parses state_opt_out as a string, not a TOML boolean.
            tokio::fs::write(&settings, b"[profiles.default]\nserver_api='https://api.bitwarden.com'\nserver_identity='https://identity.bitwarden.com'\nstate_opt_out='true'\n").await.ok()?;
            command
                .args(["secret", "get", reference, "--output", "json"])
                .env("BWS_CONFIG_FILE", settings)
                .env("BWS_PROFILE", "default")
                .env("BWS_ACCESS_TOKEN", config.get("token")?);
            Vec::new()
        }
        _ => {
            let mut data = serde_json::to_vec(&Request { reference, config }).ok()?;
            data.push(b'\n');
            data
        }
    });
    // Do not create another group here: it would escape a cancelled worker.
    let bytes = invoke(command, &input, false, MAX_OUTPUT).await.ok()?;
    parse_output(kind, reference, &bytes)
}

fn parse_output(kind: &str, reference: &str, bytes: &[u8]) -> Option<String> {
    if matches!(kind, "bw" | "bws") && !bytes.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    match kind {
        "op" => {
            let output = std::str::from_utf8(bytes).ok()?;
            let line = output.trim_end_matches(['\r', '\n']);
            let secret = line.strip_prefix('[')?.strip_suffix(']')?;
            // An unexpanded template is not a credential.
            let unresolved = secret
                .strip_prefix("{{")
                .and_then(|s| s.strip_suffix("}}"))
                .map(str::trim);
            (secret != reference && unresolved != Some(reference)).then(|| secret.to_owned())
        }
        "bw" => {
            // Raw output cannot distinguish a credential from a diagnostic.
            let answer: BitwardenResponse = serde_json::from_slice(bytes).ok()?;
            (answer.success && answer.data.object == "string").then_some(answer.data.data)
        }
        "bws" => {
            let answer: BitwardenSecret = serde_json::from_slice(bytes).ok()?;
            answer
                .id
                .eq_ignore_ascii_case(reference)
                .then_some(answer.value)
        }
        _ => value(bytes),
    }
}

pub(super) fn value(bytes: &[u8]) -> Option<String> {
    // Serde struct deserialization also accepts ordered arrays. Require
    // exactly the named object even for an otherwise valid single value.
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    Some(serde_json::from_slice::<Response>(bytes).ok()?.value)
}

// Kill the process group/job on all paths, including dropping the future
// while a provider or one of its descendants is holding a pipe open.
struct Group(Box<dyn ChildWrapper>);

impl Drop for Group {
    fn drop(&mut self) {
        let _ = self.0.start_kill();
    }
}

pub(super) async fn invoke(
    mut command: Command,
    input: &[u8],
    leader: bool,
    max_output: usize,
) -> Result<Zeroizing<Vec<u8>>, Failure> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut wrap = CommandWrap::from(command);
    if leader {
        #[cfg(unix)]
        wrap.wrap(process_wrap::tokio::ProcessGroup::leader());
        #[cfg(windows)]
        wrap.wrap(process_wrap::tokio::JobObject);
    }
    wrap.wrap(KillOnDrop);
    let mut group = Group(wrap.spawn().map_err(|_| Failure::Exit)?);
    let mut stdin = group.0.stdin().take().ok_or(Failure::Exit)?;
    let stdout = group.0.stdout().take().ok_or(Failure::Exit)?;
    let mut stdout = stdout.take(max_output as u64 + 1);
    let write = async move {
        stdin.write_all(input).await?;
        stdin.shutdown().await
    };
    let mut bytes = Zeroizing::new(Vec::new());
    let read = async {
        let n = stdout.read_to_end(&mut bytes).await?;
        if n > max_output {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        Ok(())
    };
    let done = tokio::try_join!(write, read, group.0.wait());
    let ((), (), status) = done.map_err(|error| match error.kind() {
        std::io::ErrorKind::FileTooLarge => Failure::TooLarge,
        _ => Failure::Exit,
    })?;
    if status.success() {
        Ok(bytes)
    } else {
        Err(Failure::of(status.code()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitwarden_requires_a_successful_single_string_not_cli_output() {
        let ok = br#"{"success":true,"data":{"object":"string","data":"one\n"}}"#;
        assert_eq!(parse_output("bw", "", ok).as_deref(), Some("one\n"));
        for bad in [
            "Vault locked",
            r#"[true,{"object":"string","data":"unexpected"}]"#,
            r#"{"success":false,"data":{"object":"string","data":"diagnostic"}}"#,
            r#"{"success":true,"data":{"object":"message","data":"diagnostic"}}"#,
            r#"{"success":true,"message":"diagnostic","data":{"object":"string","data":"ok"}}"#,
        ] {
            assert!(parse_output("bw", "", bad.as_bytes()).is_none());
        }
    }

    #[test]
    fn only_the_expected_field_is_returned() {
        assert_eq!(
            parse_output("op", "op://v/i/f", b"[ a\n]\n").as_deref(),
            Some(" a\n")
        );
        assert!(parse_output("op", "op://v/i/f", b"[{{ op://v/i/f }}]").is_none());
        assert!(parse_output("bws", "id", br#"{"id":"other","value":"wrong record"}"#).is_none());
        for bad in [
            r#"["not an object"]"#,
            r#"{"value":"a","value":"b"}"#,
            r#"{"value":"a","note":"log"}"#,
            r#"{"value":"a"}diagnostics"#,
        ] {
            assert!(parse_output("custom", "one", bad.as_bytes()).is_none());
        }
    }
}
