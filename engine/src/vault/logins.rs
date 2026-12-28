//! Live Login choices for one request. List only at discovery; inspect
//! fields and resolve values only for the selected Login.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use croffle_provider::{Browse, Choice, Listing};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};

use super::{Field, Item, MAX_ITEMS, Values, access, catalog, providers, store, trust};
use crate::{Fault, nodes::Hub};

#[derive(Default)]
pub(crate) struct Logins {
    pub entries: Vec<Login>,
    pub unavailable: bool,
    /// The query dropped a login whose username the reader didn't tell.
    pub unnamed: bool,
}

#[derive(Clone)]
pub(crate) struct Login {
    pub item: Item,
    // Only the request-local random ID in `item` can be sent back as a choice.
    // Pin the exact discovery operation, including the real destination
    // even when the public choice has no matching website.
    lookup: Arc<Browse>,
    locator: String,
    title: String,
    username: Option<String>,
}

#[derive(Clone, Copy)]
enum Selection<'a> {
    Paired,
    SoleMatch,
    Trusted(&'a trust::Site),
}

/// What a sign-in field is for.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Role {
    Username,
    Password,
    Otp,
}

impl Role {
    pub(crate) fn requested(field: &Field) -> Option<Self> {
        match field.kind.as_str() {
            "email" => Some(Self::Username),
            "text"
                if ["username", "email", "user", "login"]
                    .iter()
                    .any(|id| field.id.eq_ignore_ascii_case(id)) =>
            {
                Some(Self::Username)
            }
            "password" => Some(Self::Password),
            "otp" => Some(Self::Otp),
            _ => None,
        }
    }

    // Only standard Login fields, never a custom field with the same label.
    // Reader-specific validation binds each reference to the requested item
    // and field, and requires a generated code for OTPs.
    fn reference(self, listing: &Listing) -> Option<&str> {
        let mut matches = listing.entries.iter().filter(|row| match self {
            Self::Username => {
                row.id == "username" && matches!(row.kind.as_deref(), Some("text" | "email"))
            }
            Self::Password => row.id == "password" && row.kind.as_deref() == Some("password"),
            Self::Otp => row.kind.as_deref() == Some("otp"),
        });
        let reference = matches.next()?.reference.as_deref()?;
        matches.next().is_none().then_some(reference)
    }
}

fn mapped(fields: &[Field]) -> Option<Vec<Field>> {
    let mut mapped = Vec::with_capacity(fields.len());
    for (index, field) in fields.iter().enumerate() {
        let role = Role::requested(field)?;
        if fields[..index]
            .iter()
            .any(|f| Role::requested(f) == Some(role))
        {
            return None;
        }
        let label = match role {
            Role::Username => "Username",
            Role::Password => "Password",
            Role::Otp => "One-time code",
        };
        mapped.push(Field {
            id: field.id.clone(),
            kind: field.kind.clone(),
            label: label.into(),
        });
    }
    Some(mapped)
}

/// Empty fields are a metadata search, never a grant to resolve an item.
/// The query only filters the answer: readers always list the whole site.
pub(crate) async fn logins(
    pool: &PgPool,
    nodes: &Hub,
    device_epoch: (i64, i64),
    bot: i64,
    origin: &str,
    fields: &[Field],
    query: &str,
) -> Result<Logins, Fault> {
    super::validate_origin(origin)?;
    if !fields.is_empty() {
        super::validate_fields(fields)?;
    }
    discover(
        pool,
        nodes,
        device_epoch,
        bot,
        fields,
        Browse::Logins {
            origin: origin.into(),
        },
        &query.trim().to_lowercase(),
    )
    .await
}

/// Private discovery for the paired picker or a destination's existing trust.
/// Readers narrow by the query before they look up any username. Load saved
/// revisions after the external calls, so a slow reader cannot keep a revoked
/// saved choice alive.
pub(crate) async fn other_logins(
    pool: &PgPool,
    nodes: &Hub,
    device_epoch: (i64, i64),
    bot: i64,
    origin: &str,
    fields: &[Field],
    query: &str,
) -> Result<(Vec<Item>, Logins), Fault> {
    super::validate_origin(origin)?;
    super::validate_fields(fields)?;
    let query = query.trim();
    let browse = Browse::OtherLogins {
        origin: origin.into(),
        query: (!query.is_empty()).then(|| query.into()),
    };
    if !browse.valid() {
        return Err(Fault::Invalid);
    }
    let query = query.to_lowercase();
    let mut live = discover(pool, nodes, device_epoch, bot, fields, browse, &query).await?;
    let saved = access::other_items(pool, device_epoch, bot, origin, fields, &query).await?;
    let remaining = MAX_ITEMS as usize - saved.len();
    if live.entries.len() > remaining {
        live.unavailable = true;
        live.entries.truncate(remaining);
    }
    Ok((saved, live))
}

async fn discover(
    pool: &PgPool,
    nodes: &Hub,
    (device, epoch): (i64, i64),
    bot: i64,
    fields: &[Field],
    browse: Browse,
    query: &str,
) -> Result<Logins, Fault> {
    let mut result = Logins::default();
    let Some(fields) = mapped(fields) else {
        return Ok(result);
    };
    let connections = catalog::connections(pool, nodes, device, epoch, bot).await?;
    if connections.is_empty() {
        return Ok(result);
    }

    // Share one reader deadline across all connections. Don't let a slow
    // reader hide a successful one or indefinitely delay manual entry.
    let lookup = &Arc::new(browse);
    let mut found = BTreeMap::new();
    let discover = async {
        let mut calls = stream::iter(connections)
            .map(|catalog::Connection { id, .. }| async move {
                let listing =
                    providers::browse(pool, nodes, device, epoch, Some(bot), &id, lookup).await;
                (id, listing)
            })
            .buffer_unordered(4);
        while let Some((id, listing)) = calls.next().await {
            match listing {
                Ok(listing) => {
                    found.insert(id, listing.entries);
                }
                Err(_) => result.unavailable = true,
            }
        }
    };
    if tokio::time::timeout(Duration::from_secs(15), discover)
        .await
        .is_err()
    {
        result.unavailable = true;
    }

    // Earlier successes may have been revoked while another reader ran.
    // Recheck the device, epoch and all grants together in connection order.
    for connection in catalog::connections(pool, nodes, device, epoch, bot).await? {
        let Some(entries) = found.remove(&connection.id) else {
            // A newly granted or revised connection was never queried.
            result.unavailable = true;
            continue;
        };
        for choice in entries {
            if !result.add(choice, &connection, lookup, bot, &fields, query)? {
                return Ok(result);
            }
        }
    }
    Ok(result)
}

impl Logins {
    // Only a matching choice beyond the cap makes the result incomplete.
    fn add(
        &mut self,
        choice: Choice,
        connection: &catalog::Connection,
        lookup: &Arc<Browse>,
        bot: i64,
        fields: &[Field],
        query: &str,
    ) -> Result<bool, Fault> {
        let account = match connection.kind.as_str() {
            "op" => choice.username.as_deref(),
            _ => Some(connection.name.as_str()),
        };
        let name = match account {
            Some(account) => format!("{} · {account}", choice.label),
            None => choice.label.clone(),
        };
        if !query.is_empty() && !name.to_lowercase().contains(query) {
            self.unnamed |= account.is_none();
            return Ok(true);
        }
        if !fields.is_empty() && self.entries.len() == MAX_ITEMS as usize {
            self.unavailable = true;
            return Ok(false);
        }
        let origin = match lookup.as_ref() {
            Browse::Logins { origin } => origin.clone(),
            Browse::OtherLogins { .. } => String::new(),
            _ => return Err(Fault::Invalid),
        };
        self.entries.push(Login {
            lookup: Arc::clone(lookup),
            item: Item {
                id: format!("{}:{}", connection.kind, store::random::<16>()?),
                name,
                origin,
                fields: fields.to_vec(),
                bots: vec![bot],
                approval: "ask".into(),
                desktop: false,
                expires_at: None,
                provider: Some(connection.id.clone()),
            },
            locator: choice.id,
            title: choice.label,
            username: choice.username,
        });
        Ok(true)
    }
}

impl Login {
    /// Whether discovery matched the request's own origin, not another site.
    pub(crate) fn exact(&self) -> bool {
        matches!(*self.lookup, Browse::Logins { .. })
    }

    fn revision(&self, bot: i64) -> Result<&str, Fault> {
        if !self.item.bots.contains(&bot) {
            return Err(Fault::Forbidden);
        }
        self.item.provider.as_deref().ok_or(Fault::Invalid)
    }

    /// Polls and dispatch pin device and epoch in the caller's transaction.
    /// Recheck grants only, without polling the external account.
    pub(crate) async fn recheck(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        bot: i64,
    ) -> Result<(), Fault> {
        let revision = self.revision(bot)?;
        store::shared(tx).await?;
        providers::connection(tx, revision, Some(bot)).await?;
        Ok(())
    }

    /// Only the Vault's trust registry needs the private, versioned locator.
    pub(super) fn trust_identity(&self) -> Result<(&str, &str, &str, Option<&str>), Fault> {
        let Browse::OtherLogins { origin, .. } = self.lookup.as_ref() else {
            return Err(Fault::Forbidden);
        };
        Ok((origin, &self.locator, &self.title, self.username.as_deref()))
    }

    /// The listing that must still name this Login. Among other sites' logins
    /// ask by its own title, whatever search found it. An exact match may
    /// have to be proven the only one, so never narrow that.
    fn lookup(&self, bot: i64, selection: Selection<'_>) -> Result<Browse, Fault> {
        let origin = match (selection, self.lookup.as_ref()) {
            (Selection::Paired | Selection::SoleMatch, exact @ Browse::Logins { .. }) => {
                return Ok(exact.clone());
            }
            (Selection::Paired, Browse::OtherLogins { origin, .. }) => origin,
            (Selection::Trusted(site), Browse::OtherLogins { origin, .. })
                if site.bot == bot && site.origin == *origin && site.matches_live(self) =>
            {
                origin
            }
            _ => return Err(Fault::Forbidden),
        };
        Ok(Browse::OtherLogins {
            origin: origin.clone(),
            query: Some(self.title.trim().into()),
        })
    }

    fn confirm(&self, listing: Listing, selection: Selection<'_>) -> Result<(), Fault> {
        // Unrelated logins in OtherLogins are not candidates for this site.
        if matches!(selection, Selection::SoleMatch) && listing.entries.len() != 1 {
            return Err(Fault::Conflict);
        }
        // The locator pins vault, item and version. Readers may run out of
        // time for usernames, so only two different ones are a change.
        let same_username = |found: Option<&str>| {
            self.username
                .as_deref()
                .zip(found)
                .is_none_or(|(known, found)| known == found)
        };
        if listing.entries.iter().any(|row| {
            row.id == self.locator
                && row.label == self.title
                && same_username(row.username.as_deref())
        }) {
            Ok(())
        } else {
            Err(Fault::Conflict)
        }
    }

    pub(crate) async fn resolve(
        &self,
        pool: &PgPool,
        nodes: &Hub,
        device: i64,
        epoch: i64,
        bot: i64,
        automatic: bool,
    ) -> Result<Values, Fault> {
        let selection = if automatic {
            Selection::SoleMatch
        } else {
            Selection::Paired
        };
        self.read(pool, nodes, (device, epoch), bot, selection)
            .await
    }

    /// The caller checks uniqueness across exact and trusted choices and
    /// pins the trust record alongside the provider at dispatch.
    pub(crate) async fn resolve_trusted(
        &self,
        pool: &PgPool,
        nodes: &Hub,
        device_epoch: (i64, i64),
        bot: i64,
        site: &trust::Site,
    ) -> Result<Values, Fault> {
        self.read(pool, nodes, device_epoch, bot, Selection::Trusted(site))
            .await
    }

    async fn read(
        &self,
        pool: &PgPool,
        nodes: &Hub,
        (device, epoch): (i64, i64),
        bot: i64,
        selection: Selection<'_>,
    ) -> Result<Values, Fault> {
        let revision = self.revision(bot)?;
        let fields = &self.item.fields;
        if fields.is_empty() {
            return Err(Fault::Forbidden);
        }
        let lookup = self.lookup(bot, selection)?;
        let list = || providers::browse(pool, nodes, device, epoch, Some(bot), revision, &lookup);
        self.confirm(list().await?, selection)?;
        // The validated locator is vault ID / item ID / positive version.
        let (vault, rest) = self.locator.split_once('/').ok_or(Fault::Unavailable)?;
        let (item, _) = rest.split_once('/').ok_or(Fault::Unavailable)?;
        let details = Browse::Fields {
            vault: vault.into(),
            item: item.into(),
        };
        let listing =
            providers::browse(pool, nodes, device, epoch, Some(bot), revision, &details).await?;
        // Establish a complete mapping before requesting even one value.
        let references = fields
            .iter()
            .map(|field| Role::requested(field)?.reference(&listing))
            .collect::<Option<Vec<_>>>()
            .ok_or(Fault::Unavailable)?;

        let (mut tx, files) = store::reader(pool, device).await?;
        super::require_unlocked(&mut tx, epoch).await?;
        let (row, mut provider) = providers::connection(&mut tx, revision, Some(bot)).await?;
        let config = row.open(&files)?;
        // As for saved links, attribute reader outcomes to the public revision.
        revision.clone_into(&mut provider.id);
        drop(files);
        tx.commit().await?;

        let mut selected = Values::default();
        let mut total = 0;
        for (index, (field, reference)) in fields.iter().zip(references).enumerate() {
            if index != 0 {
                let mut tx = store::authorized(pool, device).await?;
                super::require_unlocked(&mut tx, epoch).await?;
                providers::connection(&mut tx, revision, Some(bot)).await?;
                tx.commit().await?;
            }
            let value = providers::resolve(
                pool,
                nodes,
                (device, epoch),
                bot,
                &provider,
                &config.0,
                reference,
            )
            .await?;
            selected.insert_resolved(field, value, &mut total)?;
        }
        drop(config);
        // A reference names a field, not a version. Discard all values if
        // the Login changed or left the chosen site scope during the reads.
        self.confirm(list().await?, selection)?;
        Ok(selected)
    }
}

#[cfg(test)]
mod tests;
