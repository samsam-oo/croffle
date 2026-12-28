//! Search opens no files. Resolution checks effective access and the exact
//! revision before opening anything. No lock or DB connection is held over
//! a provider lookup: check again before releasing the result.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use sqlx::{PgPool, Postgres, Transaction};

use super::store::{self, Entry};
use super::values::{self, Values};
use super::{Field, Item, Provider, providers, validate_fields, validate_origin};
use crate::{Fault, nodes::Hub};

fn now() -> Result<i64, Fault> {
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
    mut item: Item,
    provider: Option<&Provider>,
    bot: i64,
    origin: &str,
    at: i64,
) -> Option<Item> {
    if origin.is_empty()
        || item.origin != origin
        || item.expires_at.is_some_and(|expires| at >= expires)
    {
        return None;
    }
    match (&item.provider, provider) {
        (None, None) => {}
        (Some(id), Some(provider)) if *id == provider.id && provider.bots.contains(&bot) => {
            item.inherit_grant(provider);
        }
        _ => return None,
    }
    item.bots.contains(&bot).then_some(item)
}

#[derive(sqlx::FromRow)]
struct Candidate {
    public_id: String,
    metadata: String,
    provider_id: Option<String>,
    provider: Option<String>,
}

pub(crate) async fn eligible(
    pool: &PgPool,
    bot: i64,
    origin: &str,
    epoch: i64,
) -> Result<Vec<Item>, Fault> {
    validate_origin(origin)?;
    let mut tx = pool.begin().await?;
    super::require_unlocked(&mut tx, epoch).await?;
    let rows: Vec<Candidate> = sqlx::query_as(
        "SELECT i.public_id, i.metadata, i.provider_id, i.provider_metadata AS provider FROM croffle.vault_index i \
         WHERE i.kind = 'item' AND i.metadata::jsonb ->> 'origin' = $1 ORDER BY i.created_at, i.id",
    ).bind(origin).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let at = now()?;
    let mut items = Vec::new();
    for row in rows {
        let item: Item = store::parse(&row.metadata)?;
        let provider = row.provider.as_deref().map(store::parse).transpose()?;
        if let Some(item) = granted(item, provider.as_ref(), bot, origin, at) {
            items.push(item.public(row.public_id, row.provider_id)?);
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
        origin,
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
        origin,
        item_id,
        fields,
    }
    .read(true)
    .await
}

struct Access<'a> {
    pool: &'a PgPool,
    nodes: &'a Hub,
    device: i64,
    epoch: i64,
    bot: i64,
    origin: &'a str,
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
        validate_origin(self.origin)?;
        validate_fields(self.fields)?;
        let (mut tx, files) = store::reader(self.pool, self.device).await?;
        super::require_unlocked(&mut tx, self.epoch).await?;
        let row = Entry::get(&mut tx, "item", self.item_id).await?;
        let item: Item = row.parse()?;
        let linked = match &item.provider {
            Some(id) => Some(Entry::linked(&mut tx, id).await?),
            None => None,
        };
        let provider: Option<Provider> = linked.as_ref().map(|(row, _)| row.parse()).transpose()?;
        let at = now()?;
        let item =
            granted(item, provider.as_ref(), self.bot, self.origin, at).ok_or(Fault::Forbidden)?;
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
                selected.0.insert(field.id.clone(), value);
                // A provider must return a live OTP code, never a seed or
                // otpauth URI. Never submit a seed to the relying party.
                let value = &selected.0[&field.id];
                total += value.len();
                if total > values::MAX_TOTAL
                    || (field.kind == "otp"
                        && (!(6..=8).contains(&value.len())
                            || !value.bytes().all(|b| b.is_ascii_digit())))
                {
                    return Err(Fault::Unavailable);
                }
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
