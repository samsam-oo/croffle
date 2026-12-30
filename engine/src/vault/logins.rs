//! Live Login choices for one request, from the reader itself or from the
//! names that are [kept](super::inventory). List only at discovery; inspect
//! fields and resolve values only for the selected Login.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::db::PgPool;
use croffle_provider::{Browse, Choice, Listing};
use futures_util::future::join_all;
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};

use super::inventory::{self, Ask, Names, Want};
use super::{Field, Item, MAX_ITEMS, Values, access, catalog, covers, providers, store, trust};
use crate::{Fault, nodes::Hub};

#[derive(Default)]
pub(crate) struct Logins {
    pub entries: Vec<Login>,
    pub unavailable: bool,
    /// The query dropped a login whose username the reader didn't tell.
    pub unnamed: bool,
    /// More names are on their way, to the kept ones.
    pub loading: bool,
    /// Found among kept names, which permit nothing without the user.
    pub kept: bool,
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

    /// The role of each field, unless one has none or two have the same.
    pub(crate) fn all(fields: &[Field]) -> Option<Vec<Self>> {
        let mut roles = Vec::with_capacity(fields.len());
        for field in fields {
            let role = Self::requested(field)?;
            if roles.contains(&role) {
                return None;
            }
            roles.push(role);
        }
        Some(roles)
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
    let roles = Role::all(fields)?;
    let mapped = fields.iter().zip(roles).map(|(field, role)| Field {
        id: field.id.clone(),
        kind: field.kind.clone(),
        label: match role {
            Role::Username => "Username",
            Role::Password => "Password",
            Role::Otp => "One-time code",
        }
        .into(),
    });
    Some(mapped.collect())
}

/// Who looks for logins that fit a form, and which.
#[derive(Clone, Copy)]
pub(crate) struct Search<'a> {
    pub device: i64,
    pub epoch: i64,
    pub bot: i64,
    pub origin: &'a str,
    pub fields: &'a [Field],
    pub query: &'a str,
    pub names: Names,
}

/// Empty fields are a metadata search, never a grant to resolve an item.
/// The query only filters the answer: readers always list the whole site.
pub(crate) async fn logins(
    pool: &PgPool,
    nodes: &Hub,
    search: Search<'_>,
) -> Result<Logins, Fault> {
    super::validate_origin(search.origin)?;
    if !search.fields.is_empty() {
        super::validate_fields(search.fields)?;
    }
    let browse = Browse::Logins {
        origin: search.origin.into(),
    };
    let query = search.query.trim().to_lowercase();
    discover(pool, nodes, search, browse, &query).await
}

/// One exact-site connection for a tool template. Fresh names only; a partial
/// or ambiguous result must never select an arbitrary account.
pub(super) async fn tool_login(
    pool: &PgPool,
    nodes: &Hub,
    search: Search<'_>,
    revision: &str,
) -> Result<Login, Fault> {
    super::validate_origin(search.origin)?;
    let fields = mapped(search.fields).ok_or(Fault::Invalid)?;
    super::validate_fields(&fields)?;
    let connection = catalog::connections(pool, nodes, search.device, search.epoch, search.bot)
        .await?
        .into_iter()
        .find(|connection| connection.id == revision)
        .ok_or(Fault::Forbidden)?;
    let lookup = Arc::new(Browse::Logins {
        origin: search.origin.into(),
    });
    let listing = providers::browse(
        pool,
        nodes,
        search.device,
        search.epoch,
        Some(search.bot),
        revision,
        &lookup,
    )
    .await?;
    if listing.partial || listing.entries.len() != 1 {
        return Err(Fault::Conflict);
    }
    let mut result = Logins::default();
    result.add(
        &listing.entries[0],
        &connection,
        &lookup,
        search.bot,
        &fields,
        "",
    )?;
    result.entries.pop().ok_or(Fault::Conflict)
}

/// Private discovery for the paired picker or a destination's existing trust.
/// Readers narrow by the query before they look up any username. Load saved
/// revisions after the external calls, so a slow reader cannot keep a revoked
/// saved choice alive.
pub(crate) async fn other_logins(
    pool: &PgPool,
    nodes: &Hub,
    search: Search<'_>,
) -> Result<(Vec<Item>, Logins), Fault> {
    let Search {
        device,
        epoch,
        bot,
        origin,
        fields,
        ..
    } = search;
    super::validate_origin(origin)?;
    super::validate_fields(fields)?;
    let query = search.query.trim();
    let browse = Browse::OtherLogins {
        origin: origin.into(),
        query: (!query.is_empty()).then(|| query.into()),
    };
    if !browse.valid() {
        return Err(Fault::Invalid);
    }
    let query = query.to_lowercase();
    let mut live = discover(pool, nodes, search, browse, &query).await?;
    let saved = access::other_items(pool, (device, epoch), bot, origin, fields, &query).await?;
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
    search: Search<'_>,
    browse: Browse,
    query: &str,
) -> Result<Logins, Fault> {
    let Search {
        device,
        epoch,
        bot,
        names,
        ..
    } = search;
    let mut result = Logins::default();
    let Some(fields) = mapped(search.fields) else {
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
    match names {
        Names::Fresh => {
            let discover = async {
                let mut calls = stream::iter(connections)
                    .map(|connection| async move {
                        let revision = &connection.id;
                        let bot = Some(bot);
                        let listing =
                            providers::browse(pool, nodes, device, epoch, bot, revision, lookup)
                                .await;
                        (connection.id, listing)
                    })
                    .buffer_unordered(4);
                while let Some((id, listing)) = calls.next().await {
                    match listing {
                        Ok(listing) => {
                            result.unavailable |= listing.partial;
                            found.insert(id, listing.entries);
                        }
                        Err(_) => result.unavailable = true,
                    }
                }
            };
            if tokio::time::timeout(inventory::WAIT, discover)
                .await
                .is_err()
            {
                result.unavailable = true;
            }
        }
        Names::Kept(need) => {
            result.kept = true;
            let exact = matches!(**lookup, Browse::Logins { .. });
            let calls = connections.into_iter().map(|connection| async move {
                let want = Want {
                    exact,
                    origin: search.origin.into(),
                    query: query.into(),
                };
                let matches =
                    |choice: &Choice| named(choice, &connection).1.to_lowercase().contains(query);
                let from = inventory::Connection {
                    epoch,
                    revision: &connection.id,
                    usernames: connection.kind == "op",
                };
                let ask = asking(pool, nodes, (device, epoch), Some(bot), &connection.id);
                let names = nodes.login_names();
                let answer = names
                    .find(from, want, need, matches, MAX_ITEMS as usize + 1, ask)
                    .await;
                (connection.id, answer)
            });
            for (id, answer) in join_all(calls).await {
                result.unavailable |= answer.unavailable;
                result.unnamed |= answer.unnamed;
                result.loading |= answer.loading;
                found.insert(id, answer.choices);
            }
        }
    }

    // Earlier successes may have been revoked while another reader ran.
    // Recheck the device, epoch and all grants together in connection order.
    for connection in catalog::connections(pool, nodes, device, epoch, bot).await? {
        let Some(choices) = found.remove(&connection.id) else {
            // A newly granted or revised connection was never queried.
            result.unavailable = true;
            continue;
        };
        for choice in &choices {
            if !result.add(choice, &connection, lookup, bot, &fields, query)? {
                return Ok(result);
            }
        }
    }
    Ok(result)
}

/// The account and full name of a listed login. Without its username a
/// 1Password login has no account, never the connection's name instead.
fn named<'a>(choice: &'a Choice, connection: &'a catalog::Connection) -> (Option<&'a str>, String) {
    let account = match connection.kind.as_str() {
        "op" => choice.username.as_deref(),
        _ => Some(connection.name.as_str()),
    };
    let name = match account {
        Some(account) => format!("{} · {account}", choice.label),
        None => choice.label.clone(),
    };
    (account, name)
}

/// Asks one connection in the background, in the name of `device`. Every step
/// checks it, the lock and the grants anew, before and after the reader.
fn asking(
    pool: &PgPool,
    nodes: &Hub,
    (device, epoch): (i64, i64),
    bot: Option<i64>,
    revision: &str,
) -> Ask {
    let (pool, nodes, revision) = (pool.clone(), nodes.clone(), Arc::<str>::from(revision));
    Arc::new(move |browse| {
        let (pool, nodes, revision) = (pool.clone(), nodes.clone(), revision.clone());
        Box::pin(async move {
            providers::browse(&pool, &nodes, device, epoch, bot, &revision, &browse).await
        })
    })
}

/// Lists the logins of 1Password connections that a bot may use, ahead of any
/// form: titles, sites and versions, no usernames yet. In the name of the
/// device that opened the way or, without one, of the last that connected.
/// Nothing waits for it, and a form looks itself for what is missing.
pub(crate) async fn warm_up(pool: PgPool, nodes: Hub, device: Option<i64>) {
    if let Err(fault) = warm(&pool, &nodes, device).await
        && fault != Fault::Forbidden
    {
        tracing::warn!(fault = %fault, "login names not looked up ahead");
    }
}

async fn warm(pool: &PgPool, nodes: &Hub, device: Option<i64>) -> Result<(), Fault> {
    let epoch = super::unlocked(pool).await?;
    let connections: Vec<(String, Option<i64>)> = sqlx::query_as(
        "SELECT i.public_id, p.node FROM croffle.vault_index i \
         CROSS JOIN LATERAL jsonb_to_record(i.metadata::jsonb) \
             AS p(kind text, node bigint, bots bigint[]) \
         WHERE i.kind = 'provider' AND p.kind = 'op' \
         AND EXISTS (SELECT 1 FROM croffle.bots b WHERE p.bots IS NULL OR b.id = ANY(p.bots)) \
         ORDER BY i.created_at, i.id",
    )
    .fetch_all(pool)
    .await?;
    if connections.is_empty() {
        return Ok(());
    }
    let device = match device {
        Some(device) => device,
        None => sqlx::query_scalar(
            "SELECT id FROM croffle.devices WHERE kind = 'device' AND revoked_at IS NULL \
             ORDER BY last_connected_at DESC NULLS LAST, id DESC LIMIT 1",
        )
        .fetch_optional(pool)
        .await?
        .ok_or(Fault::Forbidden)?,
    };
    let readers = providers::Readers::new(pool, nodes)?;
    for (revision, node) in connections {
        // A node that connects later starts this again.
        let online = match node {
            Some(node) => nodes
                .provider_connection(pool, node, |schema| schema.kind == "op")
                .is_some(),
            None => readers.allows_engine("op"),
        };
        if online {
            let connection = inventory::Connection {
                epoch,
                revision: &revision,
                usernames: true,
            };
            let ask = asking(pool, nodes, (device, epoch), None, &revision);
            nodes.login_names().warm(connection, ask);
        }
    }
    Ok(())
}

impl Logins {
    /// The list may lack logins that a later search can still find.
    pub(crate) fn incomplete(&self) -> bool {
        self.unavailable || self.loading
    }

    /// Adds what is kept to an answer that wasn't complete, and still isn't.
    pub(crate) fn fill(&mut self, kept: Self) {
        for login in kept.entries {
            if !self.entries.iter().any(|known| known.same(&login)) {
                self.entries.push(login);
            }
        }
        self.loading = kept.loading;
        self.kept = true;
    }

    /// Gives logins that `listed` has their IDs there, so that a choice made
    /// from it stays valid.
    pub(crate) fn keep_ids(&mut self, listed: &[Login]) {
        for login in &mut self.entries {
            if let Some(known) = listed.iter().find(|known| known.same(login)) {
                login.item.id.clone_from(&known.item.id);
            }
        }
    }

    // Only a matching choice beyond the cap makes the result incomplete.
    fn add(
        &mut self,
        choice: &Choice,
        connection: &catalog::Connection,
        lookup: &Arc<Browse>,
        bot: i64,
        fields: &[Field],
        query: &str,
    ) -> Result<bool, Fault> {
        let (account, name) = named(choice, connection);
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
                bots: Some(vec![bot]),
                approval: "ask".into(),
                desktop: false,
                commands: false,
                expires_at: None,
                provider: Some(connection.id.clone()),
            },
            locator: choice.id.clone(),
            title: choice.label.clone(),
            username: choice.username.clone(),
        });
        Ok(true)
    }
}

impl Login {
    fn same(&self, other: &Self) -> bool {
        self.item.provider == other.item.provider
            && self.locator == other.locator
            && self.exact() == other.exact()
    }

    /// Whether discovery matched the request's own origin, not another site.
    pub(crate) fn exact(&self) -> bool {
        matches!(*self.lookup, Browse::Logins { .. })
    }

    /// Whether it is this site's own login with that whole username, in any
    /// case, as 1Password told it. No other reader tells one.
    pub(crate) fn is_account(&self, account: &str) -> bool {
        self.exact()
            && self
                .username
                .as_ref()
                .is_some_and(|name| name.to_lowercase() == account.to_lowercase())
    }

    /// The same login for the fields of another step at its destination.
    pub(crate) fn for_fields(&self, fields: &[Field]) -> Option<Self> {
        let fields = mapped(fields)?;
        let mut login = self.clone();
        login.item.fields = fields;
        Some(login)
    }

    fn revision(&self, bot: i64) -> Result<&str, Fault> {
        if !covers(self.item.bots.as_deref(), bot) {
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
        if matches!(selection, Selection::SoleMatch)
            && (listing.partial || listing.entries.len() != 1)
        {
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
        let confirm = || async {
            let listing =
                providers::browse(pool, nodes, device, epoch, Some(bot), revision, &lookup).await?;
            // Names found earlier are no better than this login's was.
            self.confirm(listing, selection)
                .inspect_err(|_| nodes.login_names().outdate(revision))
        };
        confirm().await?;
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
        confirm().await?;
        Ok(selected)
    }
}

#[cfg(test)]
mod tests;
