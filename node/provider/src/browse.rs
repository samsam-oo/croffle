//! Live password manager metadata. Only the one-shot worker parses CLI output.
//! Only a Login's verified username may cross this boundary as a field value.

pub(super) mod dashlane;
mod identity;

use std::collections::HashSet;
use std::marker::PhantomData;
use std::num::NonZeroU64;
use std::path::Path;
use std::time::Duration;

use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;
use tokio::time::Instant;

use super::{Config, Failure, LIMIT, LIST_LIMIT, MAX_LIST, MAX_LOGINS, MAX_OUTPUT, MAX_VALUE};
use super::{command, component};

// Serde structs ordinarily accept positional arrays. Require named fields,
// including inside the CLI's arrays, so no position can become a label.
pub(super) struct Object<T>(pub(super) T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        struct Named<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Named<T> {
            type Value = Object<T>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }
        input.deserialize_map(Named(PhantomData))
    }
}

// An omitted property is different from an explicit null on the private wire.
pub(super) fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    input: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(input).map(Some)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", try_from = "Object<Query>")]
pub enum Browse {
    Test,
    Vaults,
    Items {
        vault: String,
    },
    Fields {
        vault: String,
        item: String,
    },
    Logins {
        origin: String,
    },
    OtherLogins {
        origin: String,
        /// Narrows what `op` has to enrich. The engine still filters the result.
        #[serde(skip_serializing_if = "Option::is_none")]
        query: Option<String>,
    },
    /// Every login with its sites. Only `op` has usernames, and tells them
    /// for up to [`MAX_USERNAMES`] logins of such a list at a time.
    AllLogins,
    Usernames {
        logins: Vec<String>,
    },
}

const MAX_USERNAMES: usize = 64;

// Internally tagged unit variants would otherwise silently accept extra keys.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    action: String,
    #[serde(default, deserialize_with = "present")]
    vault: Option<String>,
    #[serde(default, deserialize_with = "present")]
    item: Option<String>,
    #[serde(default, deserialize_with = "present")]
    origin: Option<String>,
    #[serde(default, deserialize_with = "present")]
    query: Option<String>,
    #[serde(default, deserialize_with = "present")]
    logins: Option<Vec<String>>,
}

impl TryFrom<Object<Query>> for Browse {
    type Error = &'static str;

    fn try_from(Object(input): Object<Query>) -> Result<Self, Self::Error> {
        let Query {
            action,
            vault,
            item,
            origin,
            query,
            logins,
        } = input;
        let action = match (action.as_str(), vault, item, origin, query, logins) {
            ("test", None, None, None, None, None) => Self::Test,
            ("vaults", None, None, None, None, None) => Self::Vaults,
            ("items", Some(vault), None, None, None, None) => Self::Items { vault },
            ("fields", Some(vault), Some(item), None, None, None) => Self::Fields { vault, item },
            ("logins", None, None, Some(origin), None, None) => Self::Logins { origin },
            ("other_logins", None, None, Some(origin), query, None) => {
                Self::OtherLogins { origin, query }
            }
            ("all_logins", None, None, None, None, None) => Self::AllLogins,
            ("usernames", None, None, None, None, Some(logins)) => Self::Usernames { logins },
            _ => return Err("invalid selection"),
        };
        action.valid().then_some(action).ok_or("invalid identifier")
    }
}

// op accepts names, share links and '-' as well as IDs. Only its 26-character
// object IDs may enter argv, never a title or an option supplied by a caller.
pub(super) fn object_id(id: &str) -> bool {
    id.len() == 26 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

const DASHLANE: &str = "dashlane";

fn dashlane_id(id: &str) -> bool {
    super::uuid(id) && !id.bytes().any(|b| b.is_ascii_lowercase())
}

fn vault_id(kind: &str, id: &str) -> bool {
    match kind {
        "op" => object_id(id),
        "dcli" => id == DASHLANE,
        _ => false,
    }
}

fn item_id(kind: &str, id: &str) -> bool {
    match kind {
        "op" => object_id(id),
        "dcli" => dashlane_id(id),
        _ => false,
    }
}

/// Vault, item and version of a login in a list.
fn locator<'a>(kind: &str, id: &'a str) -> Option<(&'a str, &'a str, NonZeroU64)> {
    let (path, version) = id.rsplit_once('/')?;
    let (vault, item) = path.split_once('/')?;
    if !vault_id(kind, vault) || !item_id(kind, item) || version.starts_with(['+', '0']) {
        return None;
    }
    Some((vault, item, version.parse().ok()?))
}

/// A website's scheme, as saved. HTTP and HTTPS are never the same site.
pub(super) fn web(scheme: &str) -> bool {
    scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")
}

fn site(origin: &str) -> bool {
    origin.len() <= 512
        && (origin.starts_with("https://") || origin.starts_with("http://"))
        && !origin.contains('*')
        && reqwest::Url::parse(origin)
            .is_ok_and(|url| url.origin().ascii_serialization() == *origin)
}

fn search(text: &str) -> bool {
    text.len() <= 1100 && !text.trim().is_empty() && !text.chars().any(char::is_control)
}

impl Browse {
    /// Deserialization precedes selection of a provider. Never accept mixed IDs.
    pub fn valid(&self) -> bool {
        self.valid_for("op") || self.valid_for("dcli")
    }

    pub fn valid_for(&self, kind: &str) -> bool {
        if !super::is_live(kind) {
            return false;
        }
        match self {
            Self::Test | Self::Vaults => true,
            Self::Items { vault } => vault_id(kind, vault),
            Self::Fields { vault, item } => vault_id(kind, vault) && item_id(kind, item),
            Self::Logins { origin } => site(origin),
            Self::OtherLogins { origin, query } => {
                site(origin) && query.as_deref().is_none_or(search)
            }
            Self::AllLogins => true,
            Self::Usernames { logins } => {
                let mut seen = HashSet::new();
                kind == "op"
                    && (1..=MAX_USERNAMES).contains(&logins.len())
                    && logins
                        .iter()
                        .all(|id| locator(kind, id).is_some() && seen.insert(id))
            }
        }
    }

    /// The longest that a reader may take. Whoever waits may give up sooner.
    pub fn limit(&self) -> Duration {
        match self {
            Self::Test | Self::Vaults | Self::Fields { .. } => LIMIT,
            Self::Items { .. }
            | Self::Logins { .. }
            | Self::OtherLogins { .. }
            | Self::AllLogins
            | Self::Usernames { .. } => LIST_LIMIT,
        }
    }

    /// The longest answer, in bytes.
    pub fn max_reply(&self) -> usize {
        match self {
            Self::Items { .. } | Self::AllLogins => MAX_LOGINS,
            _ => MAX_VALUE,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(from = "Object<Rows>")]
pub struct Listing {
    pub entries: Vec<Choice>,
    /// Some logins could not be read and are left out.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub partial: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rows {
    entries: Vec<Object<Choice>>,
    #[serde(default)]
    partial: bool,
}

impl From<Object<Rows>> for Listing {
    fn from(Object(rows): Object<Rows>) -> Self {
        Self {
            entries: rows.entries.into_iter().map(|Object(row)| row).collect(),
            partial: rows.partial,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub id: String,
    pub label: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub reference: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub kind: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub username: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub version: Option<u64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub editable: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub website_editable: Option<bool>,
    /// The origins of a login's websites, never a path or a query.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sites: Vec<String>,
}

/// Stands for a title that is no safe name, such as an address.
const UNTITLED: &str = "Untitled login";
const UNTITLED_ITEM: &str = "Untitled item";
const UNTITLED_VAULT: &str = "Untitled vault";

pub(super) fn label(text: &str) -> bool {
    text.len() <= 512
        && !text.trim().is_empty()
        && !text.chars().any(|c| {
            c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

pub(super) fn username(text: &str) -> bool {
    label(text) && !text.contains("://") && !text.trim_start().starts_with("ops_")
}

pub(super) fn version(number: u64) -> bool {
    (1..=9_007_199_254_740_991).contains(&number)
}

pub(super) fn field_id(id: &str) -> bool {
    id.len() <= 512
        && id.split_once('/').map_or_else(
            || component(id),
            |(section, field)| component(section) && component(field),
        )
}

// This fixed projection is also the allowlist for private Dashlane references.
// A login and its fallback email share an ID, so a listing cannot offer both.
fn dashlane_field(suffix: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match suffix {
        "login" => Some(("username", "Username", "text")),
        "email" => Some(("username", "Email", "email")),
        "password" => Some(("password", "Password", "password")),
        "otp" => Some(("otp", "One-time password", "otp")),
        _ => None,
    }
}

pub(super) fn dashlane_reference(reference: &str) -> Option<(&str, &str)> {
    let (item, suffix) = reference.strip_prefix("dl://")?.split_once('/')?;
    (dashlane_id(item) && dashlane_field(suffix).is_some()).then_some((item, suffix))
}

fn dashlane_choice(item: &str, suffix: &str) -> Option<Choice> {
    let (id, label, kind) = dashlane_field(suffix)?;
    Some(Choice {
        reference: Some(format!("dl://{item}/{suffix}")),
        kind: Some(kind.into()),
        ..Choice::named(id.into(), label.into())
    })
}

const OTP: &str = "?attribute=otp";

impl Choice {
    fn named(id: String, label: String) -> Self {
        Self {
            id,
            label,
            reference: None,
            kind: None,
            username: None,
            version: None,
            editable: None,
            website_editable: None,
            sites: Vec::new(),
        }
    }

    // One result per object, even if a reader sends conflicting versions.
    fn key(&self, provider: &str, browse: &Browse) -> Option<&str> {
        if !label(&self.label)
            || self.username.as_deref().is_some_and(|name| {
                provider != "op"
                    || !matches!(
                        browse,
                        Browse::Items { .. }
                            | Browse::Logins { .. }
                            | Browse::OtherLogins { .. }
                            | Browse::AllLogins
                            | Browse::Usernames { .. }
                    )
                    || !username(name)
            })
            || self.version.is_some_and(|number| {
                provider != "op" || !matches!(browse, Browse::Items { .. }) || !version(number)
            })
            || self
                .website_editable
                .is_some_and(|yes| !yes || self.version.is_none())
            || self.editable.is_some_and(|yes| {
                !yes || provider != "op"
                    || !matches!(browse, Browse::Fields { .. })
                    || !matches!(
                        self.kind.as_deref(),
                        Some("text" | "email" | "password" | "concealed" | "url")
                    )
            })
            || (!self.sites.is_empty() && !self.has_sites(browse))
            || (provider == "dcli"
                && (self.label.contains("dl://") || self.label.contains("op://")))
        {
            return None;
        }
        let valid = match (browse, self.reference.as_deref(), self.kind.as_deref()) {
            (Browse::Vaults, None, None) => {
                vault_id(provider, &self.id) && (provider != "dcli" || self.label == "Dashlane")
            }
            (Browse::Items { .. }, None, None) => item_id(provider, &self.id),
            (
                Browse::Logins { .. }
                | Browse::OtherLogins { .. }
                | Browse::AllLogins
                | Browse::Usernames { .. },
                None,
                None,
            ) => {
                locator(provider, &self.id)?;
                let asked = match browse {
                    Browse::Usernames { logins } => logins.contains(&self.id),
                    _ => true,
                };
                let (path, _) = self.id.rsplit_once('/')?;
                return (asked && !self.label.contains("://")).then_some(path);
            }
            (Browse::Fields { item, .. }, Some(reference), Some(kind)) if provider == "dcli" => {
                let (target, suffix) = dashlane_reference(reference)?;
                let (id, name, expected) = dashlane_field(suffix)?;
                target == item && self.id == id && self.label == name && kind == expected
            }
            (Browse::Fields { vault, item }, Some(reference), Some(kind)) if provider == "op" => {
                let id = self.id.as_str();
                let suffix = match kind {
                    "otp" => OTP,
                    "text" | "password" | "concealed" | "email" | "url" | "ssh_key" => "",
                    _ => return None,
                };
                field_id(id)
                    && reference
                        .strip_prefix("op://")
                        .and_then(|r| r.strip_suffix(suffix))
                        .is_some_and(|path| {
                            path.splitn(3, '/').eq([vault.as_str(), item.as_str(), id])
                        })
            }
            _ => false,
        };
        valid.then_some(&self.id)
    }

    fn has_sites(&self, browse: &Browse) -> bool {
        let mut seen = HashSet::new();
        matches!(browse, Browse::AllLogins)
            && self
                .sites
                .iter()
                .all(|origin| site(origin) && seen.insert(origin))
    }
}

impl Listing {
    fn whole(entries: Vec<Choice>) -> Self {
        Self {
            entries,
            partial: false,
        }
    }

    /// Revalidate the entire result against the request, including results
    /// received from a node rather than the local worker.
    pub fn valid_for(&self, kind: &str, browse: &Browse) -> bool {
        let mut seen = HashSet::new();
        browse.valid_for(kind)
            && (kind != "dcli" || !matches!(browse, Browse::Vaults) || self.entries.len() == 1)
            && self
                .entries
                .iter()
                .all(|row| row.key(kind, browse).is_some_and(|key| seen.insert(key)))
    }

    pub fn contains(&self, needle: &str) -> bool {
        self.entries.iter().any(|row| {
            row.id.contains(needle)
                || row.label.contains(needle)
                || row.username.as_ref().is_some_and(|u| u.contains(needle))
                || row.reference.as_ref().is_some_and(|r| r.contains(needle))
                || row.kind.as_ref().is_some_and(|k| k.contains(needle))
                || row.sites.iter().any(|site| site.contains(needle))
        })
    }
}

// These are projections, not a representation of the item. Unselected keys
// are skipped by the JSON decoder, including value. Only the login search in
// `identity` looks at additional_information, and never returns it.
#[derive(Deserialize)]
struct Vault {
    id: String,
    name: String,
}

#[derive(Deserialize, Serialize)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
struct Website {
    href: String,
}

impl Website {
    fn url(&self) -> Option<reqwest::Url> {
        // URL parsers can repair missing slashes, discard empty userinfo and
        // treat backslashes as separators. Require an unambiguous authority.
        let (scheme, rest) = self.href.split_once("://")?;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if !web(scheme)
            || authority.is_empty()
            || authority.contains(['@', '\\'])
            || self.href.chars().any(char::is_control)
        {
            return None;
        }
        reqwest::Url::parse(&self.href).ok()
    }

    /// A website saved without a scheme matches nothing. The port is `None`
    /// for the scheme's own.
    fn matches(&self, origin: &reqwest::Url) -> bool {
        self.url().is_some_and(|url| {
            url.scheme() == origin.scheme()
                && url.host_str() == origin.host_str()
                && url.port() == origin.port()
        })
    }

    fn origin(&self) -> Option<String> {
        self.url()
            .map(|url| url.origin().ascii_serialization())
            .filter(|origin| site(origin))
    }
}

#[derive(Deserialize)]
struct Details {
    id: String,
    vault: Object<Id>,
    fields: Vec<Object<OpField>>,
}

#[derive(Deserialize)]
struct OpField {
    id: String,
    label: Option<String>,
    section: Option<Object<Id>>,
    purpose: Option<String>,
    #[serde(rename = "type")]
    kind: String,
}

impl OpField {
    fn choice(self, vault: &str, item: &str) -> Option<Choice> {
        let kind = match self.kind.as_str() {
            "OTP" | "TOTP" => "otp",
            "CONCEALED" | "STRING"
                if self.purpose.as_deref() == Some("PASSWORD") || self.id == "password" =>
            {
                "password"
            }
            "CONCEALED" | "CREDIT_CARD_NUMBER" => "concealed",
            "EMAIL" => "email",
            "URL" => "url",
            "SSHKEY" => "ssh_key",
            "STRING" | "PHONE" | "DATE" | "MONTH_YEAR" | "MENU" => "text",
            _ => return None,
        };
        let id = match self.section {
            Some(Object(section)) => format!("{}/{}", section.id, self.id),
            None => self.id,
        };
        let suffix = if kind == "otp" { OTP } else { "" };
        let label = self
            .label
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| id.clone());
        Some(Choice {
            reference: Some(format!("op://{vault}/{item}/{id}{suffix}")),
            kind: Some(kind.into()),
            editable: super::edit::editable(&self.kind).then_some(true),
            ..Choice::named(id, label)
        })
    }
}

/// The vaults, and whether any were left out. As with items, a row that can't
/// be read never hides the rest.
fn vaults(bytes: &[u8]) -> Option<(Vec<Choice>, bool)> {
    let rows: Vec<&RawValue> = serde_json::from_slice(bytes).ok()?;
    let total = rows.len();
    let mut seen = HashSet::with_capacity(total);
    let mut entries = Vec::with_capacity(total);
    for row in rows {
        let Ok(Object(vault)) = serde_json::from_str::<Object<Vault>>(row.get()) else {
            continue;
        };
        if !object_id(&vault.id) || !seen.insert(vault.id.clone()) {
            continue;
        }
        let name = if label(&vault.name) {
            vault.name
        } else {
            UNTITLED_VAULT.into()
        };
        entries.push(Choice::named(vault.id, name));
    }
    let partial = entries.len() < total;
    Some((entries, partial))
}

fn project(browse: &Browse, bytes: &[u8]) -> Option<(Listing, identity::Pending)> {
    let mut pending = identity::Pending::default();
    let mut partial = false;
    let entries = match browse {
        Browse::Test => {
            // Even an allowlisted reader can test authentication. No vault
            // name or ID crosses the worker boundary for this operation.
            let vaults: Vec<Object<Vault>> = serde_json::from_slice(bytes).ok()?;
            if !vaults
                .iter()
                .all(|Object(v)| object_id(&v.id) && label(&v.name))
            {
                return None;
            }
            return Some((Listing::whole(Vec::new()), pending));
        }
        Browse::Vaults => {
            let rows;
            (rows, partial) = vaults(bytes)?;
            rows
        }
        Browse::Items { vault } => {
            let items;
            (items, partial) = pending.items(vault, bytes)?;
            items
        }
        Browse::Logins { .. } | Browse::OtherLogins { .. } | Browse::AllLogins => {
            let logins;
            (logins, partial) = pending.logins(browse, bytes)?;
            logins
        }
        Browse::Usernames { .. } => return None,
        Browse::Fields { vault, item } => {
            let Object(details): Object<Details> = serde_json::from_slice(bytes).ok()?;
            if details.id != *item || details.vault.0.id != *vault {
                return None;
            }
            let mut entries = Vec::new();
            for Object(field) in details.fields {
                if !component(&field.id)
                    || field.section.as_ref().is_some_and(|s| !component(&s.0.id))
                {
                    return None;
                }
                if let Some(choice) = field.choice(vault, item) {
                    entries.push(choice);
                }
            }
            entries
        }
    };
    let listing = Listing { entries, partial };
    listing
        .valid_for("op", browse)
        .then_some((listing, pending))
}

pub(super) async fn discover_op(
    path: &Path,
    config: &Config,
    browse: &Browse,
) -> Result<Listing, Failure> {
    if let Browse::Usernames { logins } = browse {
        return identity::usernames(path, config, logins).await;
    }
    // A form waits 15 s, from earlier on and for every connection. Stop
    // optional enrichment well before it, so stalled names don't lose the titles.
    let deadline = Instant::now() + LIMIT - Duration::from_secs(5);
    discover_until(path, config, browse, deadline).await
}

async fn discover_until(
    path: &Path,
    config: &Config,
    browse: &Browse,
    deadline: Instant,
) -> Result<Listing, Failure> {
    let (mut cli, scratch) = command::isolated(path).ok_or(Failure::Exit)?;
    let token = config.get("token").ok_or(Failure::Refused)?;
    command::op(&mut cli, scratch.path(), token);
    let mut max_output = MAX_OUTPUT;
    match browse {
        Browse::Test | Browse::Vaults => cli.args(["vault", "list"]),
        Browse::Items { vault } => {
            max_output = MAX_LIST;
            cli.args(["item", "list", "--vault", vault])
        }
        Browse::Logins { .. } | Browse::OtherLogins { .. } | Browse::AllLogins => {
            max_output = MAX_LIST;
            cli.args(["item", "list", "--categories", "Login"])
        }
        Browse::Fields { vault, item } => cli.args(["item", "get", item, "--vault", vault]),
        Browse::Usernames { .. } => return Err(Failure::Refused),
    }
    .arg("--format=json");
    let bytes = command::invoke(cli, &[], false, max_output).await?;
    let (mut listing, pending) = project(browse, &bytes).ok_or(Failure::Unreadable)?;
    drop(bytes);
    if !pending.is_empty() {
        let enrich = pending.enrich(path, config, &mut listing);
        let _ = tokio::time::timeout_at(deadline, enrich).await;
    }
    Ok(listing)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const VAULT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
    const ITEM: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbb";

    const ORIGIN: &str = "https://example.com";

    #[test]
    fn logins_require_a_canonical_web_origin_and_no_other_selector() {
        for origin in ["http://example.com", "http://192.168.0.10:8080"] {
            for action in ["logins", "other_logins"] {
                let request = json!({"action":action,"origin":origin});
                assert!(serde_json::from_value::<Browse>(request).is_ok());
            }
        }
        for origin in [
            "",
            "example.com",
            "ftp://example.com",
            "http://example.com:80",
            "http://example.com/",
            "https://EXAMPLE.com",
            "https://example.com:443",
            "https://example.com/",
            "https://example.com/login",
            "https://example.com?query",
            "https://example.com#fragment",
            "https://user:private@example.com",
            "https://@example.com",
            "https://*.example.com",
        ] {
            for action in ["logins", "other_logins"] {
                let request = json!({"action":action,"origin":origin});
                assert!(serde_json::from_value::<Browse>(request).is_err());
            }
        }
        for action in ["logins", "other_logins"] {
            for request in [
                json!({"action":action}),
                json!({"action":action,"origin":null}),
                json!({"action":action,"origin":ORIGIN,"vault":null}),
                json!({"action":action,"origin":ORIGIN,"item":ITEM}),
                json!({"action":action,"origin":ORIGIN,"vault":VAULT}),
            ] {
                assert!(serde_json::from_value::<Browse>(request).is_err());
            }
        }
        for request in [
            json!({"action":"test","origin":null}),
            json!({"action":"test","query":"user"}),
            json!({"action":"vaults","query":"user"}),
            json!({"action":"items","vault":VAULT,"query":"user"}),
            json!({"action":"fields","vault":VAULT,"item":ITEM,"query":"user"}),
            json!({"action":"logins","origin":ORIGIN,"query":"user"}),
            json!({"action":"logins","origin":ORIGIN,"query":null}),
            json!({"action":"other_logins","query":"user"}),
            json!({"action":"items","vault":VAULT,"origin":ORIGIN}),
            json!({"action":"fields","vault":VAULT,"item":ITEM,"origin":ORIGIN}),
        ] {
            assert!(serde_json::from_value::<Browse>(request).is_err());
        }
        assert!(serde_json::from_str::<Browse>(
            r#"{"action":"logins","origin":"https://example.com","origin":"https://example.org"}"#
        ).is_err());
    }

    #[test]
    fn other_logins_accept_one_bounded_printable_query() {
        let limit = "é".repeat(550);
        for query in [None, Some("alex@example.com"), Some(limit.as_str())] {
            let mut wire = json!({"action":"other_logins","origin":ORIGIN});
            if let Some(query) = query {
                wire["query"] = json!(query);
            }
            let browse: Browse = serde_json::from_value(wire.clone()).expect("search");
            assert!(browse.valid_for("op") && browse.valid_for("dcli"));
            assert_eq!(json!(browse), wire);
        }
        for bad in [
            json!(null),
            json!(""),
            json!(" \u{3000} "),
            json!("alex\n"),
            json!("a\0b"),
            json!("a\u{85}b"),
            json!(format!("{limit}a")),
            json!(7),
            json!(["alex"]),
        ] {
            let wire = json!({"action":"other_logins","origin":ORIGIN,"query":bad});
            assert!(serde_json::from_value::<Browse>(wire).is_err());
        }
        assert!(
            serde_json::from_str::<Browse>(
                r#"{"action":"other_logins","origin":"https://example.com","query":"a","query":"b"}"#
            )
            .is_err()
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn titles_survive_stalled_enrichment() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().expect("fixture");
        let program = dir.path().join("op");
        let rows = json!([{
            "id":ITEM,"vault":{"id":VAULT},"version":7,"category":"LOGIN","title":"Example",
            "additional_information":"alex@example.com"
        }]);
        let script = format!(
            "#!/bin/sh\n[ \"$2\" = list ] || exec sleep 60\ncat >/dev/null\nprintf '%s' '{rows}'\n"
        );
        std::fs::write(&program, script).expect("write fixture");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).expect("chmod");
        let config = Config::from([("token".into(), "fixture".into())]);
        let others = Browse::OtherLogins {
            origin: ORIGIN.into(),
            query: Some("alex@example.com".into()),
        };
        let deadline = Instant::now() + Duration::from_secs(1);
        let list = tokio::time::timeout(
            Duration::from_secs(30),
            discover_until(&program, &config, &others, deadline),
        )
        .await
        .expect("enrichment must not outlive its deadline")
        .expect("titles");
        assert_eq!(
            json!(list),
            json!({"entries":[{"id":format!("{VAULT}/{ITEM}/7"),"label":"Example"}]})
        );
    }

    #[test]
    fn active_logins_are_partitioned_by_any_matching_website() {
        let exact = Browse::Logins {
            origin: ORIGIN.into(),
        };
        let others = Browse::OtherLogins {
            origin: ORIGIN.into(),
            query: None,
        };
        let mut login = json!({
            "id":ITEM,"vault":{"id":VAULT},"version":7,"category":"LOGIN","title":"Example",
            "additional_information":ORIGIN,"fields":[{"type":"URL","value":ORIGIN}]
        });
        let matches = |login: &serde_json::Value| {
            let bytes = serde_json::to_vec(&[login]).expect("fixture");
            [&exact, &others].map(|query| {
                project(query, &bytes)
                    .expect("valid inventory")
                    .0
                    .entries
                    .len()
            })
        };
        assert_eq!(matches(&login), [0, 1]);
        login["urls"] = json!(null);
        assert_eq!(matches(&login), [0, 1]);
        login["urls"] = json!([]);
        assert_eq!(matches(&login), [0, 1]);
        for href in [
            "http://example.com",
            "https://sub.example.com/login",
            "https://example.com.example.org",
            "https://example.com:8443",
            "https://example.org/https://example.com",
            "https://example.org?url=https://example.com",
            "https://example.com@example.org",
            "https://user:private@example.com",
            "https://@example.com",
            "https://example.com\\@example.org",
            "https://exa\nmple.com",
            "https:example.com",
            "https:///example.com",
            "example.com",
            "blob:https://example.com/id",
        ] {
            login["urls"] = json!([{"href":href}]);
            assert_eq!(matches(&login), [0, 1]);
        }
        login["urls"] = json!([
            {"primary":true,"href":"https://example.org"},
            {"href":"HTTPS://EXAMPLE.COM:443/sign-in?key=private#secret"},
            {"href":"https://example.com/accounts/name@example.com"}
        ]);
        assert_eq!(matches(&login), [1, 0]);
        for urls in [
            login["urls"].clone(),
            json!([{"href":"https://other.example"}]),
        ] {
            login["urls"] = urls;
            for state in ["ARCHIVED", "DELETED", "DISABLED", "UNKNOWN"] {
                login["state"] = json!(state);
                assert_eq!(matches(&login), [0, 0]);
            }
        }
        login["state"] = json!("ACTIVE");
        assert_eq!(matches(&login), [0, 1]);
        login["category"] = json!("PASSWORD");
        assert_eq!(matches(&login), [0, 0]);
    }

    #[test]
    fn http_and_https_are_different_sites_on_any_port() {
        let site = |href: &str| Website { href: href.into() };
        for (href, origin, expected) in [
            ("http://example.com/login", "http://example.com", true),
            ("HTTP://EXAMPLE.com:80", "http://example.com", true),
            ("http://nas.example:5000/a", "http://nas.example:5000", true),
            ("https://example.com:443", "https://example.com", true),
            ("http://example.com", "https://example.com", false),
            ("https://example.com", "http://example.com", false),
            ("http://example.com:443", "https://example.com", false),
            ("https://example.com:80", "http://example.com", false),
            ("http://example.com:8443", "https://example.com:8443", false),
            ("https://example.com:8080", "http://example.com:8080", false),
            ("http://example.com:8080", "http://example.com", false),
            ("http://example.com", "http://example.com:8080", false),
            ("example.com", "http://example.com", false),
            ("example.com", "https://example.com", false),
            ("example.com:8080", "http://example.com:8080", false),
            ("//example.com", "http://example.com", false),
            ("http://user@example.com", "http://example.com", false),
        ] {
            let page = reqwest::Url::parse(origin).expect("origin");
            assert_eq!(site(href).matches(&page), expected, "{href} on {origin}");
            assert_eq!(
                site(href).origin().as_deref() == Some(origin),
                expected,
                "{href} listed for {origin}"
            );
        }
    }

    #[test]
    fn reject_ambiguous_cli_login_and_node_metadata() {
        let requests = [
            Browse::Logins {
                origin: ORIGIN.into(),
            },
            Browse::OtherLogins {
                origin: "https://other.example".into(),
                query: None,
            },
        ];
        let login = json!({
            "id":ITEM,"vault":{"id":VAULT},"version":7,"category":"LOGIN","title":"Example",
            "urls":[{"href":ORIGIN}]
        });
        for (key, bad) in [
            ("id", json!("wrong")),
            ("vault", json!([VAULT])),
            ("version", json!(0)),
            ("version", json!(-1)),
            ("version", json!("1")),
            ("version", json!(null)),
            ("state", json!(null)),
            ("urls", json!([[ORIGIN]])),
            ("urls", json!([{"href":null}])),
        ] {
            let mut row = login.clone();
            row[key] = bad;
            let mut good = login.clone();
            good["id"] = json!(VAULT);
            let bytes = serde_json::to_vec(&[row, good]).expect("fixture");
            for request in &requests {
                let (list, _) = project(request, &bytes).expect("the other login");
                assert!(list.partial);
                assert_eq!(list.entries.len(), 1);
                assert_eq!(list.entries[0].id, format!("{VAULT}/{VAULT}/7"));
            }
        }
        // A title that is no safe name costs the login only its name.
        for title in ["unsafe\nlabel", " ", "https://example.com/?key=private"] {
            let mut row = login.clone();
            row["title"] = json!(title);
            let bytes = serde_json::to_vec(&[row]).expect("fixture");
            for request in &requests {
                let (list, _) = project(request, &bytes).expect("login");
                assert!(!list.partial);
                assert_eq!(list.entries[0].label, UNTITLED);
            }
        }
        let id = format!("{VAULT}/{ITEM}/7");
        let row = json!({"id":id,"label":"Example"});
        let accepted = |entries: serde_json::Value| {
            let listing = serde_json::from_value::<Listing>(json!({"entries":entries}));
            requests.each_ref().map(|request| {
                listing
                    .as_ref()
                    .is_ok_and(|list| list.valid_for("op", request))
            })
        };
        assert_eq!(accepted(json!([row])), [true, true]);
        for version in [
            "",
            "0",
            "01",
            "+1",
            "-1",
            "1/2",
            "1.5",
            "18446744073709551616",
        ] {
            assert_eq!(
                accepted(json!([{"id":format!("{VAULT}/{ITEM}/{version}"),"label":"Example"}])),
                [false, false]
            );
        }
        for entries in [
            json!([row, row]),
            json!([row,{"id":format!("{VAULT}/{ITEM}/8"),"label":"Newer"}]),
            json!([{"id":ITEM,"label":"Example"}]),
            json!([{"id":format!("{VAULT}/wrong/7"),"label":"Example"}]),
            json!([{"id":format!("wrong/{ITEM}/7"),"label":"Example"}]),
            json!([{"id":id,"label":"https://example.com/?key=private"}]),
            json!([{"id":id,"label":"Example","kind":"password"}]),
            json!([{"id":id,"label":"Example","reference":"op://v/i/f"}]),
            json!([{"id":id,"label":"Example","value":"private"}]),
            json!([{"id":id,"label":"Example","urls":[{"href":ORIGIN}]}]),
            json!([{"id":id,"label":"Example","version":7}]),
            json!([{"id":id,"label":"Example","username":"op://private"}]),
        ] {
            assert_eq!(accepted(entries), [false, false]);
        }
    }

    #[test]
    fn all_logins_have_only_plain_origins_and_usernames_only_what_was_asked() {
        let login = json!({
            "id":ITEM,"vault":{"id":VAULT},"version":7,"category":"LOGIN","title":"Example",
            "urls":[
                {"href":"HTTPS://EXAMPLE.com:443/sign-in?key=private#secret"},
                {"href":"https://example.com/again"},{"href":"https://user:private@example.com"},
                {"href":"http://example.com:80/a?b"},{"href":"https://example.com:8443"},
                {"href":"notes"},{"href":"ftp://example.com"}
            ]
        });
        let bytes = serde_json::to_vec(&[login]).expect("fixture");
        let (list, pending) = project(&Browse::AllLogins, &bytes).expect("logins");
        assert!(pending.is_empty(), "their usernames are asked for apart");
        let id = format!("{VAULT}/{ITEM}/7");
        let row = json!({"id":id,"label":"Example",
            "sites":[ORIGIN, "http://example.com", "https://example.com:8443"]});
        assert_eq!(json!(list), json!({"entries":[row]}));

        let accepts = |browse: &Browse, row: &serde_json::Value| {
            serde_json::from_value::<Listing>(json!({"entries":[row]}))
                .is_ok_and(|list| list.valid_for("op", browse))
        };
        assert!(accepts(&Browse::AllLogins, &row));
        let exact = Browse::Logins {
            origin: ORIGIN.into(),
        };
        assert!(!accepts(&exact, &row), "sites belong to no other list");
        for sites in [
            json!([ORIGIN, ORIGIN]),
            json!(["https://example.com/path"]),
            json!(["http://example.com:80"]),
            json!(["ftp://example.com"]),
            json!([""]),
        ] {
            let mut row = row.clone();
            row["sites"] = sites;
            assert!(!accepts(&Browse::AllLogins, &row));
        }

        let names = |logins: serde_json::Value| {
            serde_json::from_value::<Browse>(json!({"action":"usernames","logins":logins}))
        };
        let asked = names(json!([id])).expect("one login");
        assert!(!asked.valid_for("dcli"));
        let told = json!({"id":id,"label":"Username","username":"alex"});
        assert!(accepts(&asked, &told));
        let mut other = told;
        other["id"] = json!(format!("{VAULT}/{ITEM}/8"));
        assert!(!accepts(&asked, &other));
        let many: Vec<_> = (0..=MAX_USERNAMES)
            .map(|n| format!("{VAULT}/{n:026}/1"))
            .collect();
        for logins in [
            json!([]),
            json!([id, id]),
            json!([ITEM]),
            json!([format!("{VAULT}/--help/7")]),
            json!(many),
            json!(null),
        ] {
            assert!(names(logins).is_err());
        }
        let all = json!({"action":"all_logins","origin":ORIGIN});
        assert!(serde_json::from_value::<Browse>(all).is_err());
    }

    #[test]
    fn reject_names_options_and_out_of_scope_cli_output() {
        for id in [
            "--help",
            "-",
            "Team",
            "foo/bar",
            "aaaaaaaaaaaaaaaaaaaaaaaaa-",
        ] {
            assert!(!Browse::Items { vault: id.into() }.valid());
            assert!(
                !Browse::Fields {
                    vault: VAULT.into(),
                    item: id.into()
                }
                .valid()
            );
        }
        let items = Browse::Items {
            vault: VAULT.into(),
        };
        let misdirected = json!([{"id":ITEM,"title":"Example","vault":{"id":ITEM}}]);
        assert!(project(&items, misdirected.to_string().as_bytes()).is_none());
        let other = "cccccccccccccccccccccccccc";
        for bad in [
            json!({"id":ITEM,"title":"Example"}),
            json!([ITEM,{"id":VAULT},"private"]),
            json!({"id":ITEM,"title":"Example","vault":[VAULT]}),
            json!({"id":"private","title":"Example","vault":{"id":VAULT}}),
            json!({"id":other,"title":"Twice","vault":{"id":VAULT}}),
        ] {
            let answer = json!([
                {"id":other,"title":"Good","vault":{"id":VAULT}},
                bad
            ]);
            let (listing, _) =
                project(&items, answer.to_string().as_bytes()).expect("the readable item");
            assert_eq!(
                json!(listing),
                json!({"entries":[{"id":other,"label":"Good"}],"partial":true})
            );
        }
        for title in ["", "  ", "bad\nname", "bad\u{202e}name"] {
            let answer = json!([{"id":ITEM,"title":title,"vault":{"id":VAULT}}]);
            let (listing, _) =
                project(&items, answer.to_string().as_bytes()).expect("an unusable title");
            assert_eq!(
                json!(listing),
                json!({"entries":[{"id":ITEM,"label":"Untitled item"}]})
            );
        }
        for bad in [
            json!({"id":ITEM}),
            json!([ITEM, "Private"]),
            json!({"id":"private","name":"Private"}),
            json!({"id":other,"name":"Twice"}),
        ] {
            let answer = json!([{"id":other,"name":"Good"}, bad, {"id":VAULT,"name":"Last"}]);
            let (listing, _) = project(&Browse::Vaults, answer.to_string().as_bytes())
                .expect("the readable vaults");
            assert_eq!(
                json!(listing),
                json!({"entries":[{"id":other,"label":"Good"},{"id":VAULT,"label":"Last"}],"partial":true})
            );
        }
        let long = "a".repeat(513);
        for name in ["", "  ", "bad\nname", "bad\u{202e}name", long.as_str()] {
            let answer = json!([{"id":other,"name":"Good"}, {"id":VAULT,"name":name}]);
            let (listing, _) = project(&Browse::Vaults, answer.to_string().as_bytes())
                .expect("an unusable vault name");
            assert_eq!(
                json!(listing),
                json!({"entries":[{"id":other,"label":"Good"},{"id":VAULT,"label":"Untitled vault"}]})
            );
        }
        assert!(project(&Browse::Vaults, br#"{"id":"private"}"#).is_none());
        let fields = Browse::Fields {
            vault: VAULT.into(),
            item: ITEM.into(),
        };
        for answer in [
            json!({"id":VAULT,"vault":{"id":VAULT},"fields":[]}),
            json!({"id":ITEM,"vault":{"id":ITEM},"fields":[]}),
            json!({"id":ITEM,"vault":{"id":VAULT},"fields":[{"id":"a/b","type":"STRING"}]}),
            json!({"id":ITEM,"vault":{"id":VAULT},"fields":[{"id":"a","type":"STRING","section":{"id":".."}}]}),
            json!({"id":ITEM,"vault":{"id":VAULT},"fields":[{"id":"a","type":"STRING","label":"bad\nlabel"}]}),
        ] {
            assert!(project(&fields, answer.to_string().as_bytes()).is_none());
        }
    }

    #[test]
    fn browse_and_listing_ids_belong_to_one_provider() {
        let id = "00000000-ABCD-4000-8000-000000000001";
        let lowercase = id.to_lowercase();
        for (vault, item) in [
            (DASHLANE, ITEM),
            (VAULT, id),
            (DASHLANE, lowercase.as_str()),
        ] {
            let query = json!({"action":"fields","vault":vault,"item":item});
            assert!(serde_json::from_value::<Browse>(query).is_err());
        }
        let accepted = |kind, browse: &Browse, entries| {
            let listing: Listing =
                serde_json::from_value(json!({"entries":entries})).expect("rows");
            listing.valid_for(kind, browse)
        };
        let vault = json!({"id":"dashlane","label":"Dashlane"});
        assert!(accepted("dcli", &Browse::Vaults, json!([vault])));
        assert!(!accepted("op", &Browse::Vaults, json!([vault])));
        assert!(!accepted("dcli", &Browse::Vaults, json!([])));
        assert!(!accepted("dcli", &Browse::Test, json!([vault])));
        assert!(!accepted("bws", &Browse::Test, json!([])));
        for row in [
            json!({"id":VAULT,"label":"Other"}),
            json!({"id":"dashlane","label":"Other"}),
        ] {
            assert!(!accepted("dcli", &Browse::Vaults, json!([row])));
        }
        let items = Browse::Items {
            vault: DASHLANE.into(),
        };
        assert!(!accepted("op", &items, json!([])));
        for row in [
            json!({"id":ITEM,"label":"Other"}),
            json!({"id":id,"label":format!("private dl://{id}/login")}),
            json!({"id":id,"label":"op://v/i/f"}),
        ] {
            assert!(!accepted("dcli", &items, json!([row])));
        }
        let logins = Browse::Logins {
            origin: ORIGIN.into(),
        };
        let row = json!({"id":format!("dashlane/{id}/7"),"label":"Example"});
        assert!(accepted("dcli", &logins, json!([row])));
        assert!(!accepted("op", &logins, json!([row])));
        for other in [
            format!("{VAULT}/{ITEM}/7"),
            format!("{VAULT}/{id}/7"),
            format!("dashlane/{ITEM}/7"),
            format!("dashlane/{id}/8"),
            format!("dashlane/{id}/0"),
            format!("dashlane/{id}/01"),
        ] {
            assert!(!accepted(
                "dcli",
                &logins,
                json!([row,{"id":other,"label":"Other"}])
            ));
        }
    }

    #[test]
    fn dashlane_node_fields_are_bound_to_the_selected_item_and_projection() {
        let id = "00000000-ABCD-4000-8000-000000000001";
        let fields = Browse::Fields {
            vault: DASHLANE.into(),
            item: id.into(),
        };
        let accepted = |entries| {
            serde_json::from_value::<Listing>(json!({"entries":entries}))
                .is_ok_and(|list| list.valid_for("dcli", &fields))
        };
        let login = json!({"id":"username","label":"Username","kind":"text","reference":format!("dl://{id}/login")});
        let email = json!({"id":"username","label":"Email","kind":"email","reference":format!("dl://{id}/email")});
        assert!(accepted(json!([login])));
        assert!(accepted(json!([email])));
        assert!(!accepted(json!([login, email])));
        for (key, value) in [
            ("id", "password".into()),
            ("label", "private".into()),
            ("kind", "email".into()),
            ("reference", format!("dl://{id}/email")),
            ("reference", format!("dl://{id}/password")),
            ("reference", format!("op://{VAULT}/{ITEM}/username")),
            (
                "reference",
                "dl://00000000-ABCD-4000-8000-000000000002/login".into(),
            ),
        ] {
            let mut row = login.clone();
            row[key] = json!(value);
            assert!(!accepted(json!([row])));
        }
    }

    #[test]
    fn private_metadata_is_scoped_to_provider_row_and_action() {
        let accepts = |kind: &str, browse: &Browse, row: serde_json::Value| {
            serde_json::from_value::<Listing>(json!({"entries":[row]}))
                .is_ok_and(|list| list.valid_for(kind, browse))
        };
        let items = Browse::Items {
            vault: VAULT.into(),
        };
        let row = json!({"id":ITEM,"label":"Item"});
        assert!(accepts("op", &items, row.clone()));
        for (key, bad) in [
            ("username", json!(null)),
            ("username", json!("  ")),
            ("username", json!("a".repeat(513))),
            ("username", json!("bad\u{202e}name")),
            ("username", json!("bad\nname")),
            ("username", json!("ops_private")),
            ("username", json!("dl://login/private")),
            ("version", json!(null)),
            ("version", json!(0)),
            ("version", json!(9_007_199_254_740_992_u64)),
            ("editable", json!(true)),
            ("website_editable", json!(true)),
        ] {
            let mut invalid = row.clone();
            invalid[key] = bad;
            assert!(!accepts("op", &items, invalid));
        }
        let logins = Browse::Logins {
            origin: ORIGIN.into(),
        };
        let id = format!("{VAULT}/{ITEM}/7");
        assert!(accepts(
            "op",
            &logins,
            json!({"id":id,"label":"A","username":"User"})
        ));
        assert!(!accepts(
            "op",
            &logins,
            json!({"id":id,"label":"A","version":7})
        ));
        assert!(!accepts(
            "op",
            &Browse::Vaults,
            json!({"id":VAULT,"label":"A","username":"User"})
        ));
        let dashlane = Browse::Items {
            vault: DASHLANE.into(),
        };
        let id = "00000000-ABCD-4000-8000-000000000001";
        assert!(!accepts(
            "dcli",
            &dashlane,
            json!({"id":id,"label":"A","username":"User"})
        ));
        assert!(!accepts(
            "dcli",
            &dashlane,
            json!({"id":id,"label":"A","version":7})
        ));
    }

    #[test]
    fn only_supported_replacements_are_advertised_even_for_shared_display_kinds() {
        let fields = Browse::Fields {
            vault: VAULT.into(),
            item: ITEM.into(),
        };
        let details = json!({"id":ITEM,"vault":{"id":VAULT},"fields":[
            {"id":"phone","type":"PHONE"},
            {"id":"date","type":"DATE"},
            {"id":"credit","type":"CREDIT_CARD_NUMBER"},
            {"id":"pin","type":"CONCEALED","section":{"id":"extra"}}
        ]});
        let (list, _) = project(&fields, details.to_string().as_bytes()).expect("fields");
        assert_eq!(list.entries[0].editable, Some(true));
        assert!(list.entries[1].editable.is_none());
        assert!(list.entries[2].editable.is_none());
        assert_eq!(list.entries[3].editable, Some(true));
    }

    #[test]
    fn reject_malformed_or_misdirected_node_listings() {
        let fields = Browse::Fields {
            vault: VAULT.into(),
            item: ITEM.into(),
        };
        let reference = format!("op://{VAULT}/{ITEM}/code?attribute=otp");
        let code = json!({"id":"code","label":"Code","kind":"otp","reference":reference});
        let accepted = |request: &Browse, response: serde_json::Value| {
            serde_json::from_value::<Listing>(response)
                .is_ok_and(|list| list.valid_for("op", request))
        };
        assert!(accepted(&fields, json!({"entries":[code]})));
        assert!(!accepted(
            &Browse::Test,
            json!({"entries":[{"id":VAULT,"label":"Name"}]})
        ));
        assert!(!accepted(
            &Browse::Vaults,
            json!({"entries":[{"id":VAULT,"label":"Name","reference":null}]})
        ));
        assert!(!accepted(
            &Browse::Vaults,
            json!({"entries":[[VAULT,"Name"]]})
        ));
        for response in [
            json!([[code]]),
            json!({"entries":[code],"value":"private"}),
            json!({"entries":[code,code]}),
            json!({"entries":[{"id":"code","label":"Code","kind":"otp","reference":reference,"editable":true}]}),
            json!({"entries":[{"id":"code","label":"Code","kind":"otp","reference":reference,"username":"private"}]}),
            json!({"entries":[{"id":"code","label":"Code","kind":"otp","reference":reference,"value":"private"}]}),
            json!({"entries":[{"id":"code","label":"Code","kind":"otp","reference":format!("op://{VAULT}/{ITEM}/code")}]}),
            json!({"entries":[{"id":"code","label":"Code","kind":"text","reference":reference}]}),
            json!({"entries":[{"id":"code","label":"Code","kind":"otp","reference":format!("op://{ITEM}/{VAULT}/code?attribute=otp")}]}),
            json!({"entries":[{"id":"other","label":"Code","kind":"otp","reference":reference}]}),
            json!({"entries":[{"id":"code","label":"Code\u{202e}","kind":"otp","reference":reference}]}),
        ] {
            assert!(!accepted(&fields, response));
        }
    }
}
