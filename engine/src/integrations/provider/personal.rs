//! Composio For You: the connections a person keeps for themselves at
//! Composio, reached with their User API key (`uak_…`).
//!
//! Such a key reaches everything its owner can, so it is stored and used
//! only together with one [`Scope`]: an organization, that organization's
//! consumer project, and the user Composio keeps the owner's connections
//! under. Composio alone names the scope; the caller picks at most the
//! organization, out of those Composio lists for the key. Asking for the
//! consumer project creates it when the organization has none yet.
//!
//! The vault holds key and scope as one JSON object ([`Envelope`]). It
//! contains quotes, which no key does, so neither passes as the other.
//!
//! Faults besides those of [`wire`]: `Invalid` for a malformed key or an
//! organization the key does not have; `Conflict` from [`rotate`] when the
//! new key belongs to someone else; `Forbidden` when Composio answers with
//! another organization or a project that is not a consumer project.

use std::borrow::Cow;

use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};
use serde_json::json;
use zeroize::Zeroizing;

use super::wire::{self, Wire};
use super::{MAX_NAME, checked, checked_key, checked_user, identity, next};
use crate::Fault;

/// Leads every User API key and no project key.
pub(super) const PREFIX: &str = "uak_";
const KEY: &str = "x-user-api-key";
const ORGANIZATION: &str = "x-org-id";
const PROJECT: &str = "x-project-id";
/// Organizations asked for per page, the most Composio allows.
const PAGE: &str = "50";
/// Pages of organizations read before giving up.
const MAX_PAGES: usize = 10;

/// What [`Client::enroll`](super::Client::enroll) came to.
pub(crate) enum Enrollment {
    /// The key with its scope, to be stored in the vault as it is.
    Ready(Zeroizing<String>),
    /// The key has several organizations and the user must pick one.
    Choose(Vec<Organization>),
}

/// An organization of the key's owner.
#[derive(Deserialize, Serialize)]
pub(crate) struct Organization {
    pub id: String,
    pub name: String,
}

/// Whose connections a User API key is used for, and where. None of it is
/// for a device or an agent.
#[derive(PartialEq, Eq)]
pub(super) struct Scope {
    organization: String,
    project: String,
    pub user: String,
}

/// The vault's plaintext. Nothing in it needs escaping in JSON, so it is
/// read without copies of the key.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a> {
    key: &'a str,
    org_id: &'a str,
    project_id: &'a str,
    user_id: &'a str,
}

impl Scope {
    /// The headers of every request made within this scope.
    pub fn headers(&self, key: &str) -> Result<HeaderMap, Fault> {
        wire::headers(&[
            (KEY, key),
            (ORGANIZATION, self.organization.as_str()),
            (PROJECT, self.project.as_str()),
        ])
    }

    pub fn ids(&self) -> [&str; 3] {
        [&self.user, &self.organization, &self.project]
    }

    fn seal(&self, key: &str) -> Result<Zeroizing<String>, Fault> {
        // Room for all of it, so that growing leaves no copy of the key.
        let size = key.len() + self.ids().iter().map(|id| id.len()).sum::<usize>() + 64;
        let mut text = Zeroizing::new(Vec::<u8>::with_capacity(size));
        let envelope = Envelope {
            key,
            org_id: &self.organization,
            project_id: &self.project,
            user_id: &self.user,
        };
        serde_json::to_writer(&mut *text, &envelope).map_err(|_| Fault::Unavailable)?;
        String::from_utf8(std::mem::take(&mut *text))
            .map(Zeroizing::new)
            .map_err(|_| Fault::Unavailable)
    }
}

/// The key and scope of `sealed`, the vault's plaintext.
pub(super) fn open(sealed: &str) -> Result<(Zeroizing<String>, Scope), Fault> {
    let envelope: Envelope<'_> = serde_json::from_str(sealed).map_err(|_| Fault::Invalid)?;
    let key = raw(envelope.key)?;
    let scope = Scope {
        organization: checked(envelope.org_id)?.to_owned(),
        project: checked(envelope.project_id)?.to_owned(),
        user: checked_user(envelope.user_id, key)?.to_owned(),
    };
    Ok((Zeroizing::new(key.to_owned()), scope))
}

/// `Ok` for a User API key as the user entered it, without the space around
/// it.
pub(super) fn raw(key: &str) -> Result<&str, Fault> {
    let key = key.trim();
    if key.starts_with(PREFIX) {
        checked_key(key)
    } else {
        Err(Fault::Invalid)
    }
}

/// Finds the scope of `key` in `organization`, or in the only one it has.
pub(super) async fn enroll(
    base: Cow<'static, str>,
    key: &str,
    organization: Option<&str>,
) -> Result<Enrollment, Fault> {
    let organization = organization.map(checked).transpose()?;
    let wire = Wire::open(base, wire::headers(&[(KEY, key)])?).await?;
    let mut listed = organizations(&wire, key).await?;
    let organization = match organization {
        Some(id) if listed.iter().any(|listed| listed.id == id) => id.to_owned(),
        Some(_) => return Err(Fault::Invalid),
        None if listed.len() > 1 => return Ok(Enrollment::Choose(listed)),
        None => listed.pop().ok_or(Fault::Invalid)?.id,
    };
    let scope = resolve(wire, key, organization).await?;
    scope.seal(key).map(Enrollment::Ready)
}

/// The vault's plaintext for `key` in place of the current one, once
/// Composio says that it has exactly the scope `current`.
pub(super) async fn rotate(
    base: Cow<'static, str>,
    key: &str,
    current: &Scope,
) -> Result<Zeroizing<String>, Fault> {
    let wire = Wire::open(base, wire::headers(&[(KEY, key)])?).await?;
    let listed = organizations(&wire, key).await?;
    if listed
        .iter()
        .all(|listed| listed.id != current.organization)
    {
        return Err(Fault::Conflict);
    }
    let scope = resolve(wire, key, current.organization.clone())
        .await
        .map_err(|fault| match fault {
            Fault::Invalid => Fault::Conflict,
            fault => fault,
        })?;
    if scope != *current {
        return Err(Fault::Conflict);
    }
    scope.seal(key)
}

/// Every organization of the key's owner. An unreadable one fails them all:
/// left out, another could pass as the only one.
async fn organizations(wire: &Wire, key: &str) -> Result<Vec<Organization>, Fault> {
    #[derive(Deserialize)]
    struct Page {
        organizations: Vec<Organization>,
        #[serde(default)]
        next_cursor: Option<String>,
    }

    let mut found: Vec<Organization> = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut query = vec![("limit", PAGE)];
        if let Some(cursor) = &cursor {
            query.push(("cursor", cursor));
        }
        let page: Page = wire.get("/org/list", &query).await?.json(Fault::Invalid)?;
        for Organization { id, name } in page.organizations {
            checked(&id).map_err(|_| Fault::Unavailable)?;
            // Pages may overlap when the list changes in between.
            if found.iter().any(|found| found.id == id) {
                continue;
            }
            let name = identity(&name)
                .filter(|name| !name.contains(key))
                .map_or_else(
                    || id.clone(),
                    |name| name[..name.floor_char_boundary(MAX_NAME)].to_owned(),
                );
            found.push(Organization { id, name });
        }
        cursor = next(page.next_cursor)?;
        if cursor.is_none() {
            return Ok(found);
        }
    }
    Err(Fault::Unavailable)
}

/// The consumer project of `organization` and the key owner's user in it.
async fn resolve(wire: Wire, key: &str, organization: String) -> Result<Scope, Fault> {
    #[derive(Deserialize)]
    struct Resolved {
        org_id: String,
        project_type: String,
        project_nano_id: String,
        consumer_user_id: String,
    }

    let resolved: Resolved = wire
        .under(wire::headers(&[
            (KEY, key),
            (ORGANIZATION, organization.as_str()),
        ])?)
        .post("/org/consumer/project/resolve", &json!({}))
        .await?
        .json(Fault::Invalid)?;
    if resolved.org_id != organization || resolved.project_type != "CONSUMER" {
        return Err(Fault::Forbidden);
    }
    checked(&resolved.project_nano_id).map_err(|_| Fault::Unavailable)?;
    checked_user(&resolved.consumer_user_id, key).map_err(|_| Fault::Unavailable)?;
    Ok(Scope {
        organization,
        project: resolved.project_nano_id,
        user: resolved.consumer_user_id,
    })
}
