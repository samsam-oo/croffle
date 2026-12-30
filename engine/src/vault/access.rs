//! Search opens no files. Resolution checks effective access and the exact
//! revision before opening anything. No lock or DB connection is held over
//! a provider lookup: check again before releasing the result.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::db::PgPool;
use sqlx::{Postgres, Transaction};

use super::store::{self, Entry};
use super::values::{self, Values};
use super::{
    Field, Item, Provider, StoredProvider, covers, providers, validate_fields, validate_origin,
};
use crate::auth::{Auth, Kind};
use crate::{Fault, nodes::Hub};

pub(super) fn now() -> Result<i64, Fault> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Fault::Unavailable)?;
    i64::try_from(elapsed.as_secs()).map_err(|_| Fault::Unavailable)
}

pub(crate) fn check_expiry(expires_at: Option<i64>) -> Result<(), Fault> {
    if let Some(expires) = expires_at
        && now()? >= expires
    {
        return Err(Fault::Forbidden);
    }
    Ok(())
}

/// Pin the exact item and provider revisions through the caller's final
/// dispatch checks. It checks the returned expiry again after waiting on
/// any other locks: a row lock cannot stop the clock.
pub(crate) async fn recheck(
    tx: &mut Transaction<'_, Postgres>,
    item_id: &str,
) -> Result<Option<i64>, Fault> {
    store::shared(tx).await?;
    let item: Item = Entry::get(tx, "item", item_id).await?.parse()?;
    check_expiry(item.expires_at)?;
    Ok(item.expires_at)
}

pub(super) fn granted(
    item: Item,
    provider: Option<&Provider>,
    bot: i64,
    origin: &str,
    at: i64,
) -> Option<Item> {
    if origin.is_empty() || item.origin != origin {
        return None;
    }
    effective_grant(item, provider, bot, at)
}

/// A desktop has no origin to match: the item's own setting stands for it.
pub(super) fn desktop_granted(
    item: Item,
    provider: Option<&Provider>,
    bot: i64,
    at: i64,
) -> Option<Item> {
    if !item.desktop {
        return None;
    }
    effective_grant(item, provider, bot, at).filter(|item| item.approval == "auto")
}

/// Command consent is distinct from desktop consent and grants no website.
pub(super) fn command_granted(
    item: Item,
    provider: Option<&Provider>,
    bot: i64,
    at: i64,
) -> Option<Item> {
    if !item.commands || !item.origin.is_empty() {
        return None;
    }
    effective_grant(item, provider, bot, at)
}

fn effective_grant(mut item: Item, provider: Option<&Provider>, bot: i64, at: i64) -> Option<Item> {
    if item.expires_at.is_some_and(|expires| at >= expires) {
        return None;
    }
    match (&item.provider, provider) {
        (None, None) => {}
        (Some(id), Some(provider))
            if *id == provider.id
                && provider.allows_links()
                && covers(provider.bots.as_deref(), bot) =>
        {
            item.inherit_grant(provider);
        }
        _ => return None,
    }
    covers(item.bots.as_deref(), bot).then_some(item)
}

#[derive(sqlx::FromRow)]
struct Candidate {
    public_id: String,
    metadata: String,
    provider_id: Option<String>,
    provider: Option<String>,
}

impl Candidate {
    fn select(
        self,
        grant: impl FnOnce(Item, Option<&Provider>) -> Option<Item>,
    ) -> Result<Option<Item>, Fault> {
        let item = store::parse(&self.metadata)?;
        let provider = self
            .provider
            .as_deref()
            .map(store::parse::<StoredProvider>)
            .transpose()?;
        grant(item, provider.as_ref().map(|stored| &stored.provider))
            .map(|item| item.public(self.public_id, self.provider_id))
            .transpose()
    }
}

pub(crate) async fn eligible(
    pool: &PgPool,
    bot: i64,
    origin: &str,
    epoch: i64,
) -> Result<Vec<Item>, Fault> {
    let mut tx = pool.begin().await?;
    super::require_unlocked(&mut tx, epoch).await?;
    let items = eligible_in(&mut tx, bot, origin).await?;
    tx.commit().await?;
    Ok(items)
}

/// Reuse the caller's Vault lock when checking for a new exact match at dispatch.
pub(super) async fn eligible_in(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    origin: &str,
) -> Result<Vec<Item>, Fault> {
    validate_origin(origin)?;
    store::active_bot(tx, bot).await?;
    let rows: Vec<Candidate> = sqlx::query_as(
        "SELECT i.public_id, i.metadata, i.provider_id, i.provider_metadata AS provider FROM croffle.vault_index i \
         WHERE i.kind = 'item' AND i.metadata::jsonb ->> 'origin' = $1 ORDER BY i.created_at, i.id",
    ).bind(origin).fetch_all(&mut **tx).await?;
    let at = now()?;
    let mut items = Vec::new();
    for row in rows {
        if let Some(item) = row.select(|item, provider| granted(item, provider, bot, origin, at))? {
            items.push(item);
        }
    }
    Ok(items)
}

/// What `bot` may type into a node's desktop now, with or without an origin.
pub(crate) async fn desktop_items(pool: &PgPool, bot: i64, epoch: i64) -> Result<Vec<Item>, Fault> {
    let mut tx = pool.begin().await?;
    super::require_unlocked(&mut tx, epoch).await?;
    store::active_bot(&mut tx, bot).await?;
    let rows: Vec<Candidate> = sqlx::query_as(
        "SELECT i.public_id, i.metadata, i.provider_id, i.provider_metadata AS provider FROM croffle.vault_index i \
         WHERE i.kind = 'item' AND i.metadata::jsonb -> 'desktop' = 'true' ORDER BY i.created_at, i.id",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let at = now()?;
    rows.into_iter()
        .filter_map(|row| {
            row.select(|item, provider| desktop_granted(item, provider, bot, at))
                .transpose()
        })
        .collect()
}

/// Metadata only; command consent never creates desktop or website consent.
pub(super) async fn command_items(
    pool: &PgPool,
    device: i64,
    bot: i64,
    epoch: i64,
) -> Result<Vec<Item>, Fault> {
    let mut tx = store::authorized(pool, device).await?;
    super::require_unlocked(&mut tx, epoch).await?;
    store::active_bot(&mut tx, bot).await?;
    let rows: Vec<Candidate> = sqlx::query_as(
        "SELECT i.public_id, i.metadata, i.provider_id, i.provider_metadata AS provider \
         FROM croffle.vault_index i WHERE i.kind = 'item' \
         AND i.metadata::jsonb -> 'commands' = 'true' \
         AND (i.provider_metadata::jsonb ->> 'node' IS NULL OR EXISTS ( \
             SELECT 1 FROM croffle.devices d JOIN croffle.node_grants g ON g.node_id = d.id \
             WHERE d.id = (i.provider_metadata::jsonb ->> 'node')::bigint AND d.kind = 'node' \
             AND (g.scopes & $1) <> 0 AND (g.bot_ids IS NULL OR $2 = ANY(g.bot_ids)) FOR SHARE \
         )) ORDER BY i.created_at, i.id",
    )
    .bind(crate::node_wire::MCP as i32)
    .bind(bot)
    .fetch_all(&mut *tx)
    .await?;
    let at = now()?;
    let mut items = Vec::new();
    for row in rows {
        if let Some(item) = row.select(|item, provider| command_granted(item, provider, bot, at))? {
            items.push(item);
        }
    }
    tx.commit().await?;
    Ok(items)
}

// A different site is eligible only for the paired picker or a matching
// trust record, never for ordinary search. Preserve the original grant
// and public revision: resolution still checks the saved origin.
pub(super) fn other_granted(
    item: Item,
    provider: Option<&Provider>,
    bot: i64,
    destination: &str,
    fields: &[Field],
    at: i64,
) -> Option<Item> {
    if item.origin == destination || validate_origin(&item.origin).is_err() {
        return None;
    }
    effective_grant(item, provider, bot, at).filter(|item| permitted(item, fields, false))
}

pub(super) async fn other_items(
    pool: &PgPool,
    (device, epoch): (i64, i64),
    bot: i64,
    destination: &str,
    fields: &[Field],
    query: &str,
) -> Result<Vec<Item>, Fault> {
    Auth::new(pool.clone()).check(device, Kind::Device).await?;
    let mut tx = store::authorized(pool, device).await?;
    super::require_unlocked(&mut tx, epoch).await?;
    let rows: Vec<Candidate> = sqlx::query_as(
        "SELECT i.public_id, i.metadata, i.provider_id, i.provider_metadata AS provider \
         FROM croffle.vault_index i JOIN croffle.bots b ON b.id = $1 \
         WHERE i.kind = 'item' AND i.metadata::jsonb ->> 'origin' <> $2 \
         AND (i.provider_metadata::jsonb ->> 'node' IS NULL OR EXISTS ( \
             SELECT 1 FROM croffle.devices d \
             JOIN croffle.node_grants g ON g.node_id = d.id \
             WHERE d.id = (i.provider_metadata::jsonb ->> 'node')::bigint \
             AND d.kind = 'node' AND (g.scopes & $3) <> 0 \
             AND (g.bot_ids IS NULL OR b.id = ANY(g.bot_ids)) FOR SHARE \
         )) ORDER BY i.created_at, i.id FOR SHARE OF b",
    )
    .bind(bot)
    .bind(destination)
    .bind(crate::node_wire::MCP as i32)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let at = now()?;
    let mut items = Vec::new();
    for row in rows {
        if let Some(item) = row
            .select(|item, provider| other_granted(item, provider, bot, destination, fields, at))?
            && (query.is_empty() || item.name.to_lowercase().contains(query))
        {
            items.push(item);
        }
    }
    Ok(items)
}

/// For a specific revision approved by the paired user.
pub(crate) async fn resolve(
    pool: &PgPool,
    nodes: &Hub,
    (device, epoch): (i64, i64),
    bot: i64,
    origin: &str,
    item_id: &str,
    fields: &[Field],
) -> Result<BTreeMap<String, String>, Fault> {
    Access {
        pool,
        nodes,
        device,
        epoch,
        bot,
        destination: Destination::Site(origin),
        item_id,
        fields,
    }
    .read(false)
    .await
}

/// Autonomous use additionally requires an effective automatic grant.
pub(crate) async fn resolve_auto(
    pool: &PgPool,
    nodes: &Hub,
    (device, epoch): (i64, i64),
    bot: i64,
    origin: &str,
    item_id: &str,
    fields: &[Field],
) -> Result<BTreeMap<String, String>, Fault> {
    Access {
        pool,
        nodes,
        device,
        epoch,
        bot,
        destination: Destination::Site(origin),
        item_id,
        fields,
    }
    .read(true)
    .await
}

/// [`resolve_auto`] for typing into a node's desktop: the item must allow
/// that, whatever its origin.
pub(crate) async fn resolve_desktop(
    pool: &PgPool,
    nodes: &Hub,
    (device, epoch): (i64, i64),
    bot: i64,
    item_id: &str,
    fields: &[Field],
) -> Result<BTreeMap<String, String>, Fault> {
    Access {
        pool,
        nodes,
        device,
        epoch,
        bot,
        destination: Destination::Desktop,
        item_id,
        fields,
    }
    .read(true)
    .await
}

/// Resolves only the explicit command grant, never desktop consent.
pub(super) async fn resolve_commands(
    pool: &PgPool,
    nodes: &Hub,
    (device, epoch): (i64, i64),
    bot: i64,
    item_id: &str,
    fields: &[Field],
) -> Result<BTreeMap<String, String>, Fault> {
    Access {
        pool,
        nodes,
        device,
        epoch,
        bot,
        destination: Destination::Commands,
        item_id,
        fields,
    }
    .read(false)
    .await
}

/// Where the values go, which decides the grant they need.
enum Destination<'a> {
    Site(&'a str),
    Desktop,
    Commands,
}

struct Access<'a> {
    pool: &'a PgPool,
    nodes: &'a Hub,
    device: i64,
    epoch: i64,
    bot: i64,
    destination: Destination<'a>,
    item_id: &'a str,
    fields: &'a [Field],
}

pub(crate) fn permitted(item: &Item, fields: &[Field], automatic: bool) -> bool {
    (item.approval == "auto" || (!automatic && item.approval == "ask"))
        && fields.iter().all(|requested| {
            item.fields
                .iter()
                .any(|stored| stored.id == requested.id && stored.kind == requested.kind)
        })
}

impl Access<'_> {
    async fn read(self, automatic: bool) -> Result<BTreeMap<String, String>, Fault> {
        if let Destination::Site(origin) = self.destination {
            validate_origin(origin)?;
        }
        validate_fields(self.fields)?;
        let (mut tx, files) = store::reader(self.pool, self.device).await?;
        super::require_unlocked(&mut tx, self.epoch).await?;
        store::active_bot(&mut tx, self.bot).await?;
        let row = Entry::get(&mut tx, "item", self.item_id).await?;
        let item: Item = row.parse()?;
        let linked = match &item.provider {
            Some(id) => Some(Entry::linked(&mut tx, id).await?),
            None => None,
        };
        let provider = linked
            .as_ref()
            .map(|(row, _)| row.parse::<StoredProvider>())
            .transpose()?
            .map(|stored| stored.provider);
        let at = now()?;
        let item = match self.destination {
            Destination::Site(origin) => granted(item, provider.as_ref(), self.bot, origin, at),
            Destination::Desktop => desktop_granted(item, provider.as_ref(), self.bot, at),
            Destination::Commands => command_granted(item, provider.as_ref(), self.bot, at),
        }
        .ok_or(Fault::Forbidden)?;
        if !permitted(&item, self.fields, automatic) {
            return Err(Fault::Forbidden);
        }
        let mut stored = row.open(&files)?;
        let mut selected = Values::default();
        if let (Some((binding, revision)), Some(mut provider)) = (linked, provider) {
            let config = binding.open(&files)?;
            // Use stable IDs for grant checks and authentication, but bind
            // lookup outcomes to the public revision, never a future edit.
            provider.id = revision;
            tx.commit().await?;
            let mut total = 0;
            for field in self.fields {
                check_expiry(item.expires_at)?;
                let reference = stored.0.get(&field.id).ok_or(Fault::Unavailable)?;
                let value = providers::resolve(
                    self.pool,
                    self.nodes,
                    (self.device, self.epoch),
                    self.bot,
                    &provider,
                    &config.0,
                    reference,
                )
                .await?;
                selected.insert_resolved(field, value, &mut total)?;
                // Recheck after each call, before asking for any more.
                // Both item and provider generations contribute to the ID.
                let mut tx = store::authorized(self.pool, self.device).await?;
                super::require_unlocked(&mut tx, self.epoch).await?;
                Entry::get(&mut tx, "item", self.item_id).await?;
                tx.commit().await?;
            }
        } else {
            for field in self.fields {
                let (id, value) = if field.kind == "otp" {
                    let seed = stored.0.get(&field.id).ok_or(Fault::Unavailable)?;
                    (field.id.clone(), values::totp(seed, at as u64)?)
                } else {
                    stored.0.remove_entry(&field.id).ok_or(Fault::Unavailable)?
                };
                selected.0.insert(id, value);
            }
            tx.commit().await?;
        }
        check_expiry(item.expires_at)?;
        Ok(std::mem::take(&mut selected.0))
    }
}
