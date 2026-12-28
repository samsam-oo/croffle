//! Live password manager metadata. Only the one-shot worker parses CLI output.
//! Never copy item values, OTPs or CLI-provided references into listings.

pub(super) mod dashlane;

use std::collections::HashSet;
use std::marker::PhantomData;
use std::num::NonZeroU64;
use std::path::Path;

use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};

use super::{Config, command, component};

// Serde structs ordinarily accept positional arrays. Require named fields,
// including inside the CLI's arrays, so no position can become a label.
struct Object<T>(T);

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
    Items { vault: String },
    Fields { vault: String, item: String },
    Logins { origin: String },
}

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
}

impl TryFrom<Object<Query>> for Browse {
    type Error = &'static str;

    fn try_from(Object(query): Object<Query>) -> Result<Self, Self::Error> {
        let action = match (query.action.as_str(), query.vault, query.item, query.origin) {
            ("test", None, None, None) => Self::Test,
            ("vaults", None, None, None) => Self::Vaults,
            ("items", Some(vault), None, None) => Self::Items { vault },
            ("fields", Some(vault), Some(item), None) => Self::Fields { vault, item },
            ("logins", None, None, Some(origin)) => Self::Logins { origin },
            _ => return Err("invalid selection"),
        };
        action.valid().then_some(action).ok_or("invalid identifier")
    }
}

// op accepts names, share links and '-' as well as IDs. Only its 26-character
// object IDs may enter argv, never a title or an option supplied by a caller.
fn object_id(id: &str) -> bool {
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
            Self::Logins { origin } => {
                origin.len() <= 512
                    && origin.starts_with("https://")
                    && !origin.contains('*')
                    && reqwest::Url::parse(origin)
                        .is_ok_and(|url| url.origin().ascii_serialization() == *origin)
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(from = "Object<Rows>")]
pub struct Listing {
    pub entries: Vec<Choice>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rows {
    entries: Vec<Object<Choice>>,
}

impl From<Object<Rows>> for Listing {
    fn from(Object(rows): Object<Rows>) -> Self {
        Self {
            entries: rows.entries.into_iter().map(|Object(row)| row).collect(),
        }
    }
}

#[derive(Serialize, Deserialize)]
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
}

fn label(text: &str) -> bool {
    text.len() <= 512
        && !text.trim().is_empty()
        && !text.chars().any(|c| {
            c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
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
        id: id.into(),
        label: label.into(),
        reference: Some(format!("dl://{item}/{suffix}")),
        kind: Some(kind.into()),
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
        }
    }

    // One result per object, even if a reader sends conflicting versions.
    fn key(&self, provider: &str, browse: &Browse) -> Option<&str> {
        if !label(&self.label)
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
            (Browse::Logins { .. }, None, None) => {
                let (path, version) = self.id.rsplit_once('/')?;
                let (vault, item) = path.split_once('/')?;
                return (vault_id(provider, vault)
                    && item_id(provider, item)
                    && !version.starts_with(['+', '0'])
                    && version.parse::<NonZeroU64>().is_ok()
                    && !self.label.contains("://"))
                .then_some(path);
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
                id.len() <= 512
                    && id.split_once('/').map_or_else(
                        || component(id),
                        |(section, field)| component(section) && component(field),
                    )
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
}

impl Listing {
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
                || row.reference.as_ref().is_some_and(|r| r.contains(needle))
                || row.kind.as_ref().is_some_and(|k| k.contains(needle))
        })
    }
}

// These are projections, not a representation of the item. Unselected keys
// are skipped by the JSON decoder, including additional_information and value.
#[derive(Deserialize)]
struct Vault {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
struct Item {
    id: String,
    vault: Object<Id>,
    title: String,
}

#[derive(Deserialize)]
struct Login {
    id: String,
    vault: Object<Id>,
    title: String,
    version: NonZeroU64,
    category: String,
    // op excludes the archive by default and can omit state for active items.
    #[serde(default, deserialize_with = "present")]
    state: Option<String>,
    urls: Option<Vec<Object<Website>>>,
}

#[derive(Deserialize)]
struct Website {
    href: String,
}

impl Website {
    fn matches(&self, origin: &reqwest::Url) -> bool {
        // URL parsers can repair missing slashes, discard empty userinfo and
        // treat backslashes as separators. Require an unambiguous authority.
        let Some((scheme, rest)) = self.href.split_once("://") else {
            return false;
        };
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        scheme.eq_ignore_ascii_case("https")
            && !authority.is_empty()
            && !authority.contains(['@', '\\'])
            && !self.href.chars().any(char::is_control)
            && reqwest::Url::parse(&self.href)
                .is_ok_and(|url| url.host_str() == origin.host_str() && url.port() == origin.port())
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
        Some(Choice {
            reference: Some(format!("op://{vault}/{item}/{id}{suffix}")),
            label: self
                .label
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| id.clone()),
            id,
            kind: Some(kind.into()),
        })
    }
}

fn project(browse: &Browse, bytes: &[u8]) -> Option<Listing> {
    let entries = match browse {
        Browse::Test | Browse::Vaults => {
            let vaults: Vec<Object<Vault>> = serde_json::from_slice(bytes).ok()?;
            if matches!(browse, Browse::Test) {
                // Even an allowlisted reader can test authentication. No vault
                // name or ID crosses the worker boundary for this operation.
                return vaults
                    .iter()
                    .all(|Object(v)| object_id(&v.id) && label(&v.name))
                    .then(|| Listing {
                        entries: Vec::new(),
                    });
            }
            vaults
                .into_iter()
                .map(|Object(v)| Choice::named(v.id, v.name))
                .collect()
        }
        Browse::Items { vault } => {
            let items: Vec<Object<Item>> = serde_json::from_slice(bytes).ok()?;
            items
                .into_iter()
                .map(|Object(i)| (i.vault.0.id == *vault).then_some(Choice::named(i.id, i.title)))
                .collect::<Option<_>>()?
        }
        Browse::Logins { origin } => {
            let origin = reqwest::Url::parse(origin).ok()?;
            let items: Vec<Object<Login>> = serde_json::from_slice(bytes).ok()?;
            items
                .into_iter()
                .filter(|Object(i)| {
                    i.category == "LOGIN"
                        && matches!(i.state.as_deref(), None | Some("ACTIVE"))
                        && i.urls.as_ref().is_some_and(|urls| {
                            urls.iter().any(|Object(site)| site.matches(&origin))
                        })
                })
                .map(|Object(i)| {
                    Choice::named(format!("{}/{}/{}", i.vault.0.id, i.id, i.version), i.title)
                })
                .collect()
        }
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
    let listing = Listing { entries };
    listing.valid_for("op", browse).then_some(listing)
}

pub(super) async fn discover_op(path: &Path, config: &Config, browse: &Browse) -> Option<Listing> {
    let (mut cli, scratch) = command::isolated(path)?;
    command::op(&mut cli, scratch.path(), config.get("token")?);
    match browse {
        Browse::Test | Browse::Vaults => cli.args(["vault", "list"]),
        Browse::Items { vault } => cli.args(["item", "list", "--vault", vault]),
        Browse::Logins { .. } => cli.args(["item", "list", "--categories", "Login"]),
        Browse::Fields { vault, item } => cli.args(["item", "get", item, "--vault", vault]),
    }
    .arg("--format=json");
    let bytes = command::invoke(cli, &[], false).await?;
    project(browse, &bytes)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const VAULT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
    const ITEM: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbb";

    const ORIGIN: &str = "https://example.com";

    #[test]
    fn logins_require_a_canonical_https_origin_and_no_other_selector() {
        for origin in [
            "",
            "http://example.com",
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
            let request = json!({"action":"logins","origin":origin});
            assert!(serde_json::from_value::<Browse>(request).is_err());
        }
        for request in [
            json!({"action":"logins"}),
            json!({"action":"logins","origin":null}),
            json!({"action":"logins","origin":ORIGIN,"vault":null}),
            json!({"action":"logins","origin":ORIGIN,"item":ITEM}),
            json!({"action":"logins","origin":ORIGIN,"vault":VAULT}),
            json!({"action":"test","origin":null}),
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
    fn only_the_origin_of_an_active_login_website_can_match() {
        let request = Browse::Logins {
            origin: ORIGIN.into(),
        };
        let mut login = json!({
            "id":ITEM,"vault":{"id":VAULT},"version":7,"category":"LOGIN","title":"Example",
            "additional_information":ORIGIN,"fields":[{"type":"URL","value":ORIGIN}]
        });
        let matches = |login: &serde_json::Value| {
            project(&request, json!([login]).to_string().as_bytes())
                .expect("valid inventory")
                .entries
                .len()
        };
        assert_eq!(matches(&login), 0);
        login["urls"] = json!(null);
        assert_eq!(matches(&login), 0);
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
            assert_eq!(matches(&login), 0);
        }
        login["urls"] = json!([
            {"primary":true,"href":"https://example.org"},
            {"href":"HTTPS://EXAMPLE.COM:443/sign-in?key=private#secret"},
            {"href":"https://example.com/accounts/name@example.com"}
        ]);
        assert_eq!(matches(&login), 1);
        for state in ["ARCHIVED", "DELETED", "UNKNOWN"] {
            login["state"] = json!(state);
            assert_eq!(matches(&login), 0);
        }
        login["state"] = json!("ACTIVE");
        assert_eq!(matches(&login), 1);
        login["category"] = json!("PASSWORD");
        assert_eq!(matches(&login), 0);
    }

    #[test]
    fn reject_ambiguous_cli_login_and_node_metadata() {
        let request = Browse::Logins {
            origin: ORIGIN.into(),
        };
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
            ("title", json!("unsafe\nlabel")),
        ] {
            let mut row = login.clone();
            row[key] = bad;
            assert!(project(&request, json!([row]).to_string().as_bytes()).is_none());
        }
        let id = format!("{VAULT}/{ITEM}/7");
        let row = json!({"id":id,"label":"Example"});
        let accepted = |entries: serde_json::Value| {
            serde_json::from_value::<Listing>(json!({"entries":entries}))
                .is_ok_and(|list| list.valid_for("op", &request))
        };
        assert!(accepted(json!([row])));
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
            assert!(!accepted(
                json!([{"id":format!("{VAULT}/{ITEM}/{version}"),"label":"Example"}])
            ));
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
        ] {
            assert!(!accepted(entries));
        }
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
        for answer in [
            json!([{"id":ITEM,"title":"Example"}]),
            json!([{"id":ITEM,"title":"Example","vault":{"id":ITEM}}]),
            json!([[ITEM,{"id":VAULT},"private"]]),
            json!([{"id":ITEM,"title":"Example","vault":[VAULT]}]),
        ] {
            assert!(project(&items, answer.to_string().as_bytes()).is_none());
        }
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
