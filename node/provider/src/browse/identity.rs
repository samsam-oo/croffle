//! `additional_information` is a display summary, not proof of a Login's
//! username. It can only rule a row out of a search, and never leaves here.
//! Select only the built-in field, never a label or a custom field.

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU64;
use std::path::Path;

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use super::{Browse, Choice, Id, Listing, Object, Website, present, username};
use crate::{Config, command, edit};

// An ID or a purpose alone can only disqualify a conflicting second field.
#[derive(Deserialize)]
struct Marker<'a> {
    id: &'a str,
    purpose: Option<&'a str>,
}

// No section (even null), concealed metadata, OTP, or other extensions on
// this field. Other field values stay in the zeroizing CLI buffer throughout.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Username<'a> {
    id: &'a str,
    #[serde(rename = "type")]
    kind: &'a str,
    purpose: &'a str,
    #[serde(borrow)]
    value: &'a RawValue,
    #[serde(rename = "label")]
    _label: Option<IgnoredAny>,
    #[serde(rename = "reference")]
    _reference: Option<IgnoredAny>,
}

fn canonical(fields: &RawValue) -> Option<String> {
    let fields: Vec<&RawValue> = serde_json::from_str(fields.get()).ok()?;
    let mut candidate = None;
    for field in fields {
        let Object(marker): Object<Marker> = serde_json::from_str(field.get()).ok()?;
        if marker.id.eq_ignore_ascii_case("username")
            || marker
                .purpose
                .is_some_and(|p| p.eq_ignore_ascii_case("USERNAME"))
        {
            if candidate.is_some() {
                return None;
            }
            candidate = Some(field);
        }
    }
    let Object(field): Object<Username> = serde_json::from_str(candidate?.get()).ok()?;
    if field.id != "username" || field.kind != "STRING" || field.purpose != "USERNAME" {
        return None;
    }
    serde_json::from_str::<String>(field.value.get())
        .ok()
        .filter(|name| username(name))
}

// Match the text the engine later filters: "title · username". A row without
// a summary may still match once its username is known, so it stays.
fn candidate(query: &str, title: &str, username: Option<&str>, summary: Option<&RawValue>) -> bool {
    let matches = |account: &str| {
        format!("{title} · {account}")
            .to_lowercase()
            .contains(query)
    };
    username.is_some_and(matches)
        || summary
            .and_then(|text| serde_json::from_str::<String>(text.get()).ok())
            .filter(|text| !text.trim().is_empty())
            .is_none_or(|text| matches(&text))
}

#[derive(Deserialize)]
struct Item<'a> {
    id: String,
    vault: Object<Id>,
    title: String,
    category: Option<&'a str>,
    #[serde(default, deserialize_with = "present")]
    version: Option<NonZeroU64>,
    // op excludes the archive by default and can omit state for active items.
    #[serde(default, deserialize_with = "present")]
    state: Option<&'a str>,
    #[serde(borrow, rename = "additional_information")]
    summary: Option<&'a RawValue>,
    #[serde(borrow)]
    urls: Option<&'a RawValue>,
    #[serde(borrow)]
    fields: Option<&'a RawValue>,
}

// `op item get -` accepts a JSON array of selectors. Include the vault ID
// for service accounts, not a whole list response or arbitrary CLI properties.
#[derive(Serialize)]
struct Target {
    id: String,
    vault: Id,
    #[serde(skip)]
    version: NonZeroU64,
    #[serde(skip)]
    index: usize,
}

// Budget 4 KiB of the CLI stdout cap per full item. Every selected Login
// participates; the original list byte limit bounds the number of batches,
// and all of them share the same absolute deadline.
const BATCH_SIZE: usize = crate::MAX_OUTPUT / (4 * 1024);

#[derive(Default)]
pub(super) struct Pending(Vec<Target>);

impl Pending {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn inventory(&mut self, browse: &Browse, bytes: &[u8]) -> Option<Vec<Choice>> {
        let items: Vec<Object<Item>> = serde_json::from_slice(bytes).ok()?;
        let origin = match browse {
            Browse::Items { vault } => {
                if items.iter().any(|Object(i)| i.vault.0.id != *vault) {
                    return None;
                }
                None
            }
            Browse::Logins { origin } | Browse::OtherLogins { origin, .. } => {
                // A second, unrelated origin must not hide a duplicate identity.
                let mut seen = HashSet::new();
                if items.iter().any(|Object(i)| {
                    i.version.is_none()
                        || i.category.is_none()
                        || !seen.insert((&i.vault.0.id, &i.id))
                }) {
                    return None;
                }
                Some(reqwest::Url::parse(origin).ok()?)
            }
            _ => return None,
        };
        let query = match browse {
            Browse::OtherLogins { query, .. } => query.as_ref().map(|q| q.trim().to_lowercase()),
            _ => None,
        };
        let mut entries = Vec::new();
        for Object(item) in items {
            let active = matches!(item.state, None | Some("ACTIVE"));
            let login = active && item.category == Some("LOGIN");
            let (mut row, login_id) = if let Some(origin) = &origin {
                if !login {
                    continue;
                }
                // Classify the whole Login, not individual URLs. A secondary
                // match excludes the item from the other-site picker too.
                let exact = if let Some(urls) = item.urls {
                    let sites: Vec<Object<Website>> = serde_json::from_str(urls.get()).ok()?;
                    sites.iter().any(|Object(site)| site.matches(origin))
                } else {
                    false
                };
                if exact != matches!(browse, Browse::Logins { .. }) {
                    continue;
                }
                let id = format!("{}/{}/{}", item.vault.0.id, item.id, item.version?);
                (Choice::named(id, item.title), Some(item.id))
            } else {
                let mut row = Choice::named(item.id, item.title);
                if active && let Some(category) = item.category.filter(|c| edit::supported(c)) {
                    row.version = item.version.map(NonZeroU64::get);
                    row.website_editable =
                        (row.version.is_some() && edit::supports_website(category)).then_some(true);
                }
                (row, None)
            };
            if login {
                row.username = item.fields.and_then(canonical);
                if query.as_ref().is_some_and(|query| {
                    !candidate(query, &row.label, row.username.as_deref(), item.summary)
                }) {
                    continue;
                }
                if item.fields.is_none()
                    && let Some(version) = item.version
                {
                    self.0.push(Target {
                        id: login_id.unwrap_or_else(|| row.id.clone()),
                        vault: item.vault.0,
                        version,
                        index: entries.len(),
                    });
                }
            }
            entries.push(row);
        }
        Some(entries)
    }

    pub(super) async fn enrich(
        self,
        path: &Path,
        config: &Config,
        listing: &mut Listing,
    ) -> Option<()> {
        let token = config.get("token")?;
        for batch in self.0.chunks(BATCH_SIZE) {
            let (mut cli, scratch) = command::isolated(path)?;
            command::op(&mut cli, scratch.path(), token);
            cli.args(["item", "get", "-", "--format=json"]);
            let selectors = serde_json::to_vec(batch).ok()?;
            // Commit each completed batch separately. Cancellation or failure
            // on the next one cannot erase earlier names or any titles.
            if let Some(bytes) = command::invoke(cli, &selectors, false).await {
                let _ = Self::apply(batch, listing, &bytes);
            }
        }
        Some(())
    }

    // Match by the original snapshot, not response order. Never commit a
    // partial parse of a duplicate, stale or misdirected response.
    fn apply<'a>(batch: &'a [Target], listing: &mut Listing, bytes: &'a [u8]) -> Option<()> {
        let mut requested: HashMap<_, _> = batch
            .iter()
            .map(|target| {
                let key = (target.vault.id.as_str(), target.id.as_str(), target.version);
                (key, target.index)
            })
            .collect();
        let mut updates = Vec::new();
        let mut receive = |Object(item): Object<Details<'a>>| {
            if item.category != "LOGIN" || !matches!(item.state, None | Some("ACTIVE")) {
                return None;
            }
            let index = requested.remove(&(item.vault.0.id, item.id, item.version))?;
            if let Some(name) = item.fields.and_then(canonical) {
                updates.push((index, name));
            }
            Some(())
        };
        // op can stream individual JSON objects, not just a single JSON array.
        if bytes.trim_ascii_start().starts_with(b"[") {
            let rows: Vec<Object<Details>> = serde_json::from_slice(bytes).ok()?;
            rows.into_iter().try_for_each(receive)?;
        } else {
            for item in serde_json::Deserializer::from_slice(bytes).into_iter::<Object<Details>>() {
                receive(item.ok()?)?;
            }
        }
        for (index, name) in updates {
            listing.entries[index].username = Some(name);
        }
        Some(())
    }
}

#[derive(Deserialize)]
struct Vault<'a> {
    id: &'a str,
}

#[derive(Deserialize)]
struct Details<'a> {
    id: &'a str,
    #[serde(borrow)]
    vault: Object<Vault<'a>>,
    category: &'a str,
    version: NonZeroU64,
    #[serde(default, deserialize_with = "present")]
    state: Option<&'a str>,
    #[serde(borrow)]
    fields: Option<&'a RawValue>,
}

#[cfg(test)]
mod tests;
