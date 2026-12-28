//! Live 1Password metadata. Only the one-shot worker parses CLI output. In
//! particular, never deserialize item values, OTPs or CLI-provided references.

use std::collections::HashSet;
use std::marker::PhantomData;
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
}

impl TryFrom<Object<Query>> for Browse {
    type Error = &'static str;

    fn try_from(Object(query): Object<Query>) -> Result<Self, Self::Error> {
        let action = match (query.action.as_str(), query.vault, query.item) {
            ("test", None, None) => Self::Test,
            ("vaults", None, None) => Self::Vaults,
            ("items", Some(vault), None) => Self::Items { vault },
            ("fields", Some(vault), Some(item)) => Self::Fields { vault, item },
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

impl Browse {
    pub fn valid(&self) -> bool {
        match self {
            Self::Test | Self::Vaults => true,
            Self::Items { vault } => object_id(vault),
            Self::Fields { vault, item } => object_id(vault) && object_id(item),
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

    fn valid(&self, browse: &Browse) -> bool {
        if !label(&self.label) {
            return false;
        }
        match (browse, self.reference.as_deref(), self.kind.as_deref()) {
            (Browse::Vaults | Browse::Items { .. }, None, None) => object_id(&self.id),
            (Browse::Fields { vault, item }, Some(reference), Some(kind)) => {
                let id = self.id.as_str();
                let suffix = match kind {
                    "otp" => OTP,
                    "text" | "password" | "concealed" | "email" | "url" | "ssh_key" => "",
                    _ => return false,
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
        }
    }
}

impl Listing {
    /// Revalidate the entire result against the request, including results
    /// received from a node rather than the local worker.
    pub fn valid(&self, browse: &Browse) -> bool {
        let mut seen = HashSet::new();
        browse.valid()
            && self
                .entries
                .iter()
                .all(|row| row.valid(browse) && seen.insert(&row.id))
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
// are skipped by the JSON decoder, including additional_info, urls and value.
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
    listing.valid(browse).then_some(listing)
}

pub(super) async fn discover(path: &Path, config: &Config, browse: &Browse) -> Option<Listing> {
    let (mut cli, scratch) = command::isolated(path)?;
    let token = config.get("token")?;
    command::op(&mut cli, scratch.path(), token);
    match browse {
        Browse::Test | Browse::Vaults => cli.args(["vault", "list"]),
        Browse::Items { vault } => cli.args(["item", "list", "--vault", vault]),
        Browse::Fields { vault, item } => cli.args(["item", "get", item, "--vault", vault]),
    }
    .arg("--format=json");
    let bytes = command::invoke(cli, &[], false).await?;
    let listing = project(browse, &bytes)?;
    (!listing.contains(token)).then_some(listing)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const VAULT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
    const ITEM: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbb";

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
    fn reject_malformed_or_misdirected_node_listings() {
        let fields = Browse::Fields {
            vault: VAULT.into(),
            item: ITEM.into(),
        };
        let reference = format!("op://{VAULT}/{ITEM}/code?attribute=otp");
        let code = json!({"id":"code","label":"Code","kind":"otp","reference":reference});
        let accepted = |request: &Browse, response: serde_json::Value| {
            serde_json::from_value::<Listing>(response).is_ok_and(|list| list.valid(request))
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
