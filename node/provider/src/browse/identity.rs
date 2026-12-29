//! `additional_information` is a display summary, not proof of a Login's
//! username. It can only rule a row out of a search, and never leaves here.
//! Select only the built-in field, never a label or a custom field.

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU64;
use std::path::Path;

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use super::{
    Browse, Choice, Id, Listing, Object, UNTITLED, UNTITLED_ITEM, Website, label, locator,
    object_id, present, username, version,
};
use crate::{Config, Failure, command, edit};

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

/// A row of the whole list that can be told apart from the others: with its
/// IDs, version, category and websites.
fn login(row: &RawValue) -> Option<(Item<'_>, NonZeroU64, Vec<Object<Website>>)> {
    let Object(item): Object<Item> = serde_json::from_str(row.get()).ok()?;
    let version = item.version?;
    item.category?;
    if !object_id(&item.id) || !object_id(&item.vault.0.id) {
        return None;
    }
    let sites = match item.urls {
        Some(urls) => serde_json::from_str(urls.get()).ok()?,
        None => Vec::new(),
    };
    Some((item, version, sites))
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

    /// The items of `vault`, and whether any were left out. As in `logins`,
    /// a row that can't be read never hides the rest.
    pub(super) fn items(&mut self, vault: &str, bytes: &[u8]) -> Option<(Vec<Choice>, bool)> {
        let rows: Vec<&RawValue> = serde_json::from_slice(bytes).ok()?;
        let total = rows.len();
        let mut seen = HashSet::with_capacity(total);
        let mut entries = Vec::with_capacity(total);
        for row in rows {
            let Ok(Object(item)) = serde_json::from_str::<Object<Item>>(row.get()) else {
                continue;
            };
            if item.vault.0.id != vault {
                return None;
            }
            if !object_id(&item.id)
                || item.version.is_some_and(|number| !version(number.get()))
                || !seen.insert(item.id.clone())
            {
                continue;
            }
            let title = if label(&item.title) {
                item.title
            } else {
                UNTITLED_ITEM.into()
            };
            let mut row = Choice::named(item.id, title);
            let active = matches!(item.state, None | Some("ACTIVE"));
            if active && let Some(category) = item.category.filter(|c| edit::supported(c)) {
                row.version = item.version.map(NonZeroU64::get);
                row.website_editable =
                    (row.version.is_some() && edit::supports_website(category)).then_some(true);
            }
            if active && item.category == Some("LOGIN") {
                row.username = item.fields.and_then(canonical);
                if item.fields.is_none()
                    && let Some(version) = item.version
                {
                    self.0.push(Target {
                        id: row.id.clone(),
                        vault: item.vault.0,
                        version,
                        index: entries.len(),
                    });
                }
            }
            entries.push(row);
        }
        let partial = entries.len() < total;
        Some((entries, partial))
    }

    /// The logins that `browse` asks for, and whether any were left out that
    /// it may have asked for. A row that can't be read never hides the rest.
    pub(super) fn logins(&mut self, browse: &Browse, bytes: &[u8]) -> Option<(Vec<Choice>, bool)> {
        let rows: Vec<&RawValue> = serde_json::from_slice(bytes).ok()?;
        let (origin, query) = match browse {
            Browse::Logins { origin } => (Some(origin), None),
            Browse::OtherLogins { origin, query } => (Some(origin), query.as_ref()),
            Browse::AllLogins => (None, None),
            _ => return None,
        };
        let origin = match origin {
            Some(origin) => Some(reqwest::Url::parse(origin).ok()?),
            None => None,
        };
        let query = query.map(|query| query.trim().to_lowercase());
        let total = rows.len();
        let items: Vec<_> = rows.into_iter().filter_map(login).collect();
        let mut partial = items.len() < total;
        // A second, unrelated origin must not hide a duplicate identity.
        let mut seen = HashSet::with_capacity(items.len());
        let first: Vec<_> = items
            .iter()
            .map(|(item, ..)| seen.insert((&item.vault.0.id, &item.id)))
            .collect();
        drop(seen);
        let mut entries = Vec::new();
        for ((item, version, sites), first) in items.into_iter().zip(first) {
            if !first {
                partial = true;
                continue;
            }
            if !matches!(item.state, None | Some("ACTIVE")) || item.category != Some("LOGIN") {
                continue;
            }
            // Classify the whole Login, not individual URLs. A secondary
            // match excludes the item from the other-site picker too.
            if let Some(origin) = &origin
                && sites.iter().any(|Object(site)| site.matches(origin))
                    != matches!(browse, Browse::Logins { .. })
            {
                continue;
            }
            let id = format!("{}/{}/{version}", item.vault.0.id, item.id);
            let title = if label(&item.title) && !item.title.contains("://") {
                item.title
            } else {
                UNTITLED.into()
            };
            let mut row = Choice::named(id, title);
            row.username = item.fields.and_then(canonical);
            if query.as_ref().is_some_and(|query| {
                !candidate(query, &row.label, row.username.as_deref(), item.summary)
            }) {
                continue;
            }
            if origin.is_none() {
                for origin in sites.iter().filter_map(|Object(site)| site.origin()) {
                    if !row.sites.contains(&origin) {
                        row.sites.push(origin);
                    }
                }
            } else if item.fields.is_none() {
                self.0.push(Target {
                    id: item.id,
                    vault: item.vault.0,
                    version,
                    index: entries.len(),
                });
            }
            entries.push(row);
        }
        Some((entries, partial))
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
            if let Ok(bytes) = command::invoke(cli, &selectors, false, crate::MAX_OUTPUT).await {
                let _ = Self::apply(batch, listing, &bytes);
            }
        }
        Some(())
    }

    // Match by the original snapshot, not response order. Never commit a
    // partial parse of a duplicate, stale or misdirected response. Answers
    // which rows it told about, also those without a username.
    fn apply<'a>(
        batch: &'a [Target],
        listing: &mut Listing,
        bytes: &'a [u8],
    ) -> Option<Vec<usize>> {
        let mut requested: HashMap<_, _> = batch
            .iter()
            .map(|target| {
                let key = (target.vault.id.as_str(), target.id.as_str(), target.version);
                (key, target.index)
            })
            .collect();
        let mut updates = Vec::new();
        let mut told = Vec::with_capacity(batch.len());
        let mut receive = |Object(item): Object<Details<'a>>| {
            if item.category != "LOGIN" || !matches!(item.state, None | Some("ACTIVE")) {
                return None;
            }
            let index = requested.remove(&(item.vault.0.id, item.id, item.version))?;
            told.push(index);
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
        Some(told)
    }
}

/// Usernames of logins that an earlier list named. The answer has those that
/// were read, and one without a username has none.
pub(super) async fn usernames(
    path: &Path,
    config: &Config,
    logins: &[String],
) -> Result<Listing, Failure> {
    let mut batch = Vec::with_capacity(logins.len());
    let mut listing = Listing::whole(Vec::with_capacity(logins.len()));
    for (index, id) in logins.iter().enumerate() {
        let (vault, item, version) = locator("op", id).ok_or(Failure::Refused)?;
        batch.push(Target {
            id: item.into(),
            vault: Id { id: vault.into() },
            version,
            index,
        });
        listing
            .entries
            .push(Choice::named(id.clone(), "Username".into()));
    }
    let (mut cli, scratch) = command::isolated(path).ok_or(Failure::Exit)?;
    let token = config.get("token").ok_or(Failure::Refused)?;
    command::op(&mut cli, scratch.path(), token);
    cli.args(["item", "get", "-", "--format=json"]);
    let selectors = serde_json::to_vec(&batch).map_err(|_| Failure::Refused)?;
    let bytes = command::invoke(cli, &selectors, false, crate::MAX_OUTPUT).await?;
    let told = Pending::apply(&batch, &mut listing, &bytes).ok_or(Failure::Unreadable)?;
    let mut index = 0;
    listing.entries.retain(|_| {
        index += 1;
        told.contains(&(index - 1))
    });
    Ok(listing)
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
