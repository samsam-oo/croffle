//! dcli 6.2652 emits complete credentials, including OTP seeds, even for
//! `password -o json -f otp`. Keep all parsing in the one-shot reader.

use std::borrow::Cow;
use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Deserializer};
use zeroize::{Zeroize, Zeroizing};

use super::{
    Browse, Choice, DASHLANE, Listing, Object, UNTITLED, Website, dashlane_choice, dashlane_id,
    dashlane_reference, label,
};
use crate::{Config, Failure, MANAGED_CLI_ROOT, MAX_LIST, MAX_OUTPUT, command};

// The vendor tries the desktop keychain even with service credentials, and
// @napi-rs/keyring falls back to the persistent Linux kernel keyring. Block
// both. Never run `configure save-master-password false`: that command can
// delete a pre-existing key. The single-thread worker exits after this call.
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
fn block_keyring() -> Option<()> {
    use seccompiler::{BpfProgram, SeccompAction, SeccompFilter};

    let filter: BpfProgram = SeccompFilter::new(
        [libc::SYS_add_key, libc::SYS_request_key, libc::SYS_keyctl]
            .into_iter()
            .map(|nr| (nr, Vec::new()))
            .collect(),
        SeccompAction::Allow,
        SeccompAction::Errno(libc::EPERM as u32),
        std::env::consts::ARCH.try_into().ok()?,
    )
    .ok()?
    .try_into()
    .ok()?;
    seccompiler::apply_filter(&filter).ok()
}

#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
fn block_keyring() -> Option<()> {
    None
}

async fn password(
    path: &Path,
    config: &Config,
    item: Option<&str>,
    otp: bool,
) -> Result<Zeroizing<Vec<u8>>, Failure> {
    let (mut cli, scratch) = command::isolated(path).ok_or(Failure::Exit)?;
    // Managed installations pre-extract native modules on an executable
    // volume. Don't trust a shared native-module cache in /tmp.
    let cache = match path.strip_prefix(MANAGED_CLI_ROOT) {
        Ok(relative) if relative == Path::new("dcli/package/dcli") => {
            path.parent().ok_or(Failure::Exit)?
        }
        _ => scratch.path(),
    };
    cli.env("PKG_NATIVE_CACHE_PATH", cache)
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/dev/null")
        .env(
            "DASHLANE_SERVICE_DEVICE_KEYS",
            config.get("token").ok_or(Failure::Refused)?,
        )
        .arg("password");
    if let Some(id) = item {
        if !dashlane_id(id) {
            return Err(Failure::Refused);
        }
        cli.arg(format!("id={id}"));
    }
    if otp {
        cli.args(["-f", "otp", "-o", "console"]);
    } else {
        cli.args(["-o", "json"]);
    }
    let max_output = if item.is_some() { MAX_OUTPUT } else { MAX_LIST };
    command::invoke(cli, &[], false, max_output).await
}

// Winston writes this specific ANSI-prefixed keychain warning to stdout.
// Never scan arbitrary diagnostics for something resembling JSON or a code.
const WARNING: &str = "\x1b[33mwarn: \x1b[0mUnable to reach OS keychain because of error: \"";
const DISABLED: &str = "\", so its use has been disabled. To retry using it, please execute \
    `dcli configure save-master-password true`. Until then, you will have to retype your master password each time you run the CLI.";

fn content(bytes: &[u8]) -> Option<&[u8]> {
    let Some(rest) = bytes.strip_prefix(WARNING.as_bytes()) else {
        return Some(bytes);
    };
    let (warning, payload) = rest.split_at(rest.iter().position(|&b| b == b'\n')?);
    let error = warning.strip_suffix(DISABLED.as_bytes())?;
    (!error.is_empty() && !error.iter().any(u8::is_ascii_control)).then_some(&payload[1..])
}

fn identifier<'de, D: Deserializer<'de>>(input: D) -> Result<String, D::Error> {
    let mut id = String::deserialize(input)?;
    if id.starts_with('{') && id.ends_with('}') {
        id.pop();
        id.remove(0);
    }
    if !crate::uuid(&id) {
        return Err(serde::de::Error::custom("invalid credential identifier"));
    }
    id.make_ascii_uppercase();
    Ok(id)
}

// Unknown properties (including every secret) are skipped by serde_json.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata<'a> {
    #[serde(deserialize_with = "identifier")]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    modification_datetime: String,
    #[serde(default, borrow, deserialize_with = "super::present")]
    status: Option<&'a str>,
}

impl Metadata<'_> {
    fn current(&self) -> bool {
        matches!(
            self.status,
            None | Some("ACCOUNT_VERIFIED" | "ACCOUNT_NOT_VERIFIED")
        )
    }
}

fn name(title: String, url: &str) -> String {
    // Unlike the interactive dcli picker, never fall back to a URL or
    // account value. A URL-shaped title isn't a safe display name either.
    if label(&title) && !title.contains("://") && title != url {
        title
    } else {
        UNTITLED.into()
    }
}

// Only a single filtered result needs field presence or a selected value.
// Borrow from the zeroizing stdout buffer except for JSON-escaped strings.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fields<'a> {
    #[serde(deserialize_with = "identifier")]
    id: String,
    #[serde(default, borrow)]
    login: Cow<'a, str>,
    #[serde(default, borrow)]
    email: Cow<'a, str>,
    #[serde(default, borrow)]
    password: Cow<'a, str>,
    #[serde(default, borrow)]
    otp_secret: Cow<'a, str>,
    #[serde(default, borrow)]
    otp_url: Cow<'a, str>,
}

impl Drop for Fields<'_> {
    fn drop(&mut self) {
        for field in [
            &mut self.login,
            &mut self.email,
            &mut self.password,
            &mut self.otp_secret,
            &mut self.otp_url,
        ] {
            if let Cow::Owned(value) = field {
                value.zeroize();
            }
        }
    }
}

impl Fields<'_> {
    fn has_otp(&self) -> bool {
        !self.otp_secret.is_empty() || !self.otp_url.is_empty()
    }

    fn choices(&self) -> Option<Vec<Choice>> {
        let mut entries = Vec::new();
        if !self.login.is_empty() {
            entries.push(dashlane_choice(&self.id, "login")?);
        } else if !self.email.is_empty() {
            entries.push(dashlane_choice(&self.id, "email")?);
        }
        if !self.password.is_empty() {
            entries.push(dashlane_choice(&self.id, "password")?);
        }
        if self.has_otp() {
            entries.push(dashlane_choice(&self.id, "otp")?);
        }
        Some(entries)
    }

    fn value(mut self, field: &str) -> Option<String> {
        let value = match field {
            "login" => &mut self.login,
            "email" if self.login.is_empty() => &mut self.email,
            "password" => &mut self.password,
            _ => return None,
        };
        (!value.is_empty()).then(|| std::mem::take(value).into_owned())
    }
}

fn selected<'a>(item: &str, bytes: &'a [u8]) -> Option<Fields<'a>> {
    // dcli's id= is a case-insensitive substring filter, not an exact lookup.
    let [Object(fields)]: [Object<Fields<'a>>; 1] = serde_json::from_slice(content(bytes)?).ok()?;
    (fields.id == item).then_some(fields)
}

fn project(browse: &Browse, bytes: &[u8]) -> Option<Listing> {
    let metadata = || serde_json::from_slice::<Vec<Object<Metadata>>>(content(bytes)?).ok();
    let entries = match browse {
        Browse::Test | Browse::Vaults => {
            metadata()?;
            if matches!(browse, Browse::Test) {
                Vec::new()
            } else {
                vec![Choice::named(DASHLANE.into(), "Dashlane".into())]
            }
        }
        Browse::Items { .. } => metadata()?
            .into_iter()
            .map(|Object(row)| Choice::named(row.id, name(row.title, &row.url)))
            .collect(),
        Browse::Logins { origin } | Browse::OtherLogins { origin, .. } => {
            let origin = reqwest::Url::parse(origin).ok()?;
            let exact = matches!(browse, Browse::Logins { .. });
            let rows = metadata()?;
            // A duplicate with a different origin must not disappear in the filter.
            let mut seen = HashSet::new();
            if !rows.iter().all(|Object(row)| seen.insert(&row.id)) {
                return None;
            }
            rows.into_iter()
                .filter_map(|Object(row)| {
                    // dcli lists current credentials only. Don't offer a
                    // login marked invalid or unknown as an alternate.
                    if !exact && !row.current() {
                        return None;
                    }
                    let site = Website { href: row.url };
                    (site.matches(&origin) == exact).then(|| {
                        let id = format!("{DASHLANE}/{}/{}", row.id, row.modification_datetime);
                        Choice::named(id, name(row.title, &site.href))
                    })
                })
                .collect()
        }
        Browse::AllLogins => metadata()?
            .into_iter()
            // As an alternate, never offer a login marked invalid or unknown.
            .filter(|Object(row)| row.current())
            .map(|Object(row)| {
                let site = Website { href: row.url };
                let id = format!("{DASHLANE}/{}/{}", row.id, row.modification_datetime);
                Choice {
                    sites: site.origin().into_iter().collect(),
                    ..Choice::named(id, name(row.title, &site.href))
                }
            })
            .collect(),
        Browse::Fields { item, .. } => selected(item, bytes)?.choices()?,
        // Its lists never have usernames.
        Browse::Usernames { .. } => return None,
    };
    let listing = Listing::whole(entries);
    listing.valid_for("dcli", browse).then_some(listing)
}

pub(crate) async fn discover(
    path: &Path,
    config: &Config,
    browse: &Browse,
) -> Result<Listing, Failure> {
    let item = match browse {
        Browse::Fields { item, .. } => Some(item.as_str()),
        _ => None,
    };
    block_keyring().ok_or(Failure::Exit)?;
    let bytes = password(path, config, item, false).await?;
    project(browse, &bytes).ok_or(Failure::Unreadable)
}

fn code(bytes: &[u8]) -> Option<String> {
    let raw = content(bytes)?;
    let digits = raw.strip_suffix(b"\n").unwrap_or(raw);
    if !matches!(digits.len(), 6..=8) || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    String::from_utf8(digits.to_vec()).ok()
}

pub(crate) async fn resolve(path: &Path, config: &Config, reference: &str) -> Option<String> {
    let (item, field) = dashlane_reference(reference)?;
    block_keyring()?;
    {
        let bytes = password(path, config, Some(item), false).await.ok()?;
        let fields = selected(item, &bytes)?;
        if field != "otp" {
            return fields.value(field);
        }
        if !fields.has_otp() {
            return None;
        }
    }
    code(&password(path, config, Some(item), true).await.ok()?)
}

#[cfg(test)]
mod tests;
