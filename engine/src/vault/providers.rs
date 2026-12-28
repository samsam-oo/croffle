//! Resolve saved references or browse a saved reader's metadata. The device
//! cannot choose a program or URL, and credentials never fall back to another host.

use std::sync::LazyLock;

use croffle_provider::{Browse, Choice, Config, Listing, MAX_VALUE, Registry, Schema};
use serde::Serialize;
use sqlx::{PgPool, Postgres, Transaction};
use zeroize::Zeroizing;

use super::store::{self, Entry};
use super::{Provider, StoredProvider};
use crate::Fault;
use crate::auth::{Auth, Kind};
use crate::node_wire::MCP;
use crate::nodes::Hub;

static ENGINE: LazyLock<Registry> = LazyLock::new(|| Registry::load(false));

#[derive(Serialize)]
pub(super) struct Available {
    node: Option<i64>,
    #[serde(flatten)]
    schema: Schema,
}

/// The workspace binding, never a directory role or a provider supplied by
/// the client, decides which engine readers may receive its credentials.
pub(super) struct Readers<'a> {
    pool: &'a PgPool,
    nodes: &'a Hub,
    primary: bool,
}

enum Target {
    Engine,
    Node { node: i64, conn: u64 },
}

fn matches_schema(provider: &Provider, schema: &Schema) -> bool {
    schema.kind == provider.kind
        && schema.fields.len() == provider.fields.len()
        && schema
            .fields
            .iter()
            .zip(&provider.fields)
            .all(|(a, b)| a.id == b.id && a.label == b.label && a.kind == b.kind)
}

impl<'a> Readers<'a> {
    pub(super) fn new(pool: &'a PgPool, nodes: &'a Hub) -> Result<Self, Fault> {
        let account = crate::accounts::for_pool(pool).ok_or(Fault::Unavailable)?;
        let primary = account.is_primary();
        match (primary, nodes.member_pool()) {
            (true, None) => {}
            (false, Some(member)) if std::ptr::eq(pool.options(), member.options()) => {}
            _ => return Err(Fault::Forbidden),
        }
        Ok(Self {
            pool,
            nodes,
            primary,
        })
    }

    // A replacement operator reader can have the same kind and schema.
    // Check the current registry even for a previously saved connection.
    pub(super) fn allows_engine(&self, kind: &str) -> bool {
        self.primary || ENGINE.is_managed_login(kind)
    }

    pub(super) fn available(&self) -> Vec<Available> {
        let mut available = Vec::new();
        let mut add = |node, schema: &Schema| {
            // Even metadata supplied by a paired node is untrusted.
            if super::label(&schema.kind).is_ok()
                && schema.fields.iter().all(|field| {
                    crate::guard::check(&field.id).is_ok() && super::label(&field.label).is_ok()
                })
            {
                available.push(Available {
                    node,
                    schema: schema.clone(),
                });
            }
        };
        for schema in ENGINE.schemas() {
            if self.allows_engine(&schema.kind) {
                add(None, schema);
            }
        }
        self.nodes
            .provider_catalog(self.pool, |node, schema| add(Some(node), schema));
        available.sort_unstable_by_key(|item| item.node);
        available
    }

    // Never open credentials, inspect external records or ping an endpoint for
    // the overview. A matching advertisement alone doesn't prove authentication.
    pub(super) fn state(&self, stored: &StoredProvider) -> &'static str {
        if !stored.registered() {
            return "unavailable";
        }
        let provider = &stored.provider;
        let matches = |schema: &Schema| matches_schema(provider, schema);
        match provider.node {
            Some(node) => self
                .nodes
                .provider_state(self.pool, node, &provider.id, matches),
            None if self.allows_engine(&provider.kind) && ENGINE.schemas().any(matches) => {
                self.nodes.provider_outcome(&provider.id, None)
            }
            None => "unavailable",
        }
    }

    fn target(&self, provider: &Provider, config: &Config) -> Option<Target> {
        let matches = |schema: &Schema| matches_schema(provider, schema) && schema.accepts(config);
        match provider.node {
            Some(node) => self
                .nodes
                .provider_connection(self.pool, node, matches)
                .map(|conn| Target::Node { node, conn }),
            None if self.allows_engine(&provider.kind) && ENGINE.schemas().any(matches) => {
                Some(Target::Engine)
            }
            None => None,
        }
    }

    pub(super) fn validate(&self, provider: &Provider, config: &Config) -> Result<(), Fault> {
        self.target(provider, config).ok_or(Fault::Invalid)?;
        Ok(())
    }
}

pub(super) fn validate_reference(provider: &Provider, reference: &str) -> Result<(), Fault> {
    if croffle_provider::valid_reference(&provider.kind, reference) {
        Ok(())
    } else {
        Err(Fault::Invalid)
    }
}

/// Only this module can construct a private provider request. Ordinary tool
/// callers cannot hand arbitrary bytes to the node's secret reader.
#[derive(Serialize)]
pub(crate) struct Request<'a> {
    kind: &'a str,
    config: &'a Config,
    #[serde(flatten)]
    operation: Operation<'a>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Operation<'a> {
    Resolve { reference: &'a str },
    Browse { browse: &'a Browse },
}

// Pick one existing bot in the intersection of the two grants. On return,
// check only that same bot; a different grant cannot authorize this reply.
async fn granted_bot(
    tx: &mut Transaction<'_, Postgres>,
    node: i64,
    bots: &[i64],
) -> Result<i64, Fault> {
    sqlx::query_scalar(
        "SELECT b.id FROM croffle.devices d \
         JOIN croffle.node_grants g ON g.node_id = d.id \
         JOIN croffle.bots b ON g.bot_ids IS NULL OR b.id = ANY(g.bot_ids) \
         WHERE d.id = $1 AND d.kind = 'node' AND (g.scopes & $2) <> 0 \
         AND b.id = ANY($3) ORDER BY b.id LIMIT 1 FOR SHARE",
    )
    .bind(node)
    .bind(MCP as i32)
    .bind(bots)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Forbidden)
}

fn guarded(entry: &Choice) -> bool {
    let safe = |text: &str| crate::guard::check(text).is_ok();
    safe(&entry.id) && safe(&entry.label) && entry.reference.as_deref().is_none_or(safe)
}

fn node_listing(
    raw: String,
    kind: &str,
    config: &Config,
    browse: &Browse,
) -> Result<Listing, Fault> {
    let raw = Zeroizing::new(raw);
    if raw.len() > MAX_VALUE {
        return Err(Fault::Unavailable);
    }
    let listing: Listing = serde_json::from_str(&raw).map_err(|_| Fault::Unavailable)?;
    // Validate against the requested vault and item, not just the wire shape.
    // Check decoded strings too: a node could JSON-escape the credential.
    if !listing.valid_for(kind, browse)
        || config.values().any(|secret| listing.contains(secret))
        || !listing.entries.iter().all(guarded)
    {
        return Err(Fault::Unavailable);
    }
    Ok(listing)
}

/// Pin a live connection under the caller's shared Vault lock. A bot may
/// not borrow another bot's node grant, even on a shared connection.
pub(super) async fn connection(
    tx: &mut Transaction<'_, Postgres>,
    id: &str,
    requesting_bot: Option<i64>,
) -> Result<(Entry, Provider), Fault> {
    let row = Entry::get(tx, "provider", id).await?;
    let stored: StoredProvider = row.parse()?;
    if !stored.registered() || !croffle_provider::is_live(&stored.provider.kind) {
        return Err(Fault::Invalid);
    }
    let provider = stored.provider;
    if let Some(bot) = requesting_bot {
        if !provider.bots.contains(&bot) {
            return Err(Fault::Forbidden);
        }
        if let Some(node) = provider.node {
            granted_bot(tx, node, &[bot]).await?;
        }
    }
    Ok((row, provider))
}

pub(super) async fn browse(
    pool: &PgPool,
    nodes: &Hub,
    device: i64,
    epoch: i64,
    requesting_bot: Option<i64>,
    id: &str,
    browse: &Browse,
) -> Result<Listing, Fault> {
    let auth = Auth::new(pool.clone());
    auth.check(device, Kind::Device).await?;
    let (mut tx, files) = store::reader(pool, device).await?;
    super::require_unlocked(&mut tx, epoch).await?;
    let (row, provider) = connection(&mut tx, id, requesting_bot).await?;
    if !browse.valid_for(&provider.kind) {
        return Err(Fault::Invalid);
    }
    let readers = Readers::new(pool, nodes)?;
    let config = row.open(&files)?;
    drop(files);
    let link = match readers
        .target(&provider, &config.0)
        .ok_or(Fault::Unavailable)?
    {
        Target::Engine => None,
        Target::Node { node, conn } => {
            let bot = match requesting_bot {
                Some(bot) => bot,
                None => granted_bot(&mut tx, node, &provider.bots).await?,
            };
            Some((node, conn, bot))
        }
    };
    tx.commit().await?;

    let result = if let Some((node, conn, bot)) = link {
        let request = Request {
            kind: &provider.kind,
            config: &config.0,
            operation: Operation::Browse { browse },
        };
        nodes
            .provider_value(pool, (device, epoch), bot, node, conn, request)
            .await
            .and_then(|raw| node_listing(raw, &provider.kind, &config.0, browse))
    } else {
        ENGINE
            .browse(&provider.kind, &config.0, browse)
            .await
            .filter(|listing| listing.entries.iter().all(guarded))
            .ok_or(Fault::Unavailable)
    };
    drop(config);

    // No lock or connection spans the reader call. The public revision binds
    // both authenticated metadata (including grants) and sealed generation.
    auth.check(device, Kind::Device).await?;
    let mut tx = store::authorized(pool, device).await?;
    super::require_unlocked(&mut tx, epoch).await?;
    Entry::get(&mut tx, "provider", id).await?;
    if let Some((node, conn, bot)) = link {
        granted_bot(&mut tx, node, &[bot]).await?;
        if nodes.provider_connection(pool, node, |schema| matches_schema(&provider, schema))
            != Some(conn)
        {
            return Err(Fault::Unavailable);
        }
    }
    tx.commit().await?;
    if matches!(result, Ok(_) | Err(Fault::Unavailable)) {
        nodes.record_provider(id, link.map(|(_, conn, _)| conn), result.is_ok());
    }
    result
}

pub(super) async fn resolve(
    pool: &PgPool,
    nodes: &Hub,
    (device, epoch): (i64, i64),
    bot: i64,
    provider: &Provider,
    config: &Config,
    reference: &str,
) -> Result<String, Fault> {
    if !provider.bots.contains(&bot) {
        return Err(Fault::Forbidden);
    }
    validate_reference(provider, reference)?;
    let readers = Readers::new(pool, nodes)?;
    match readers.target(provider, config).ok_or(Fault::Unavailable)? {
        Target::Engine => {
            let auth = Auth::new(pool.clone());
            auth.check(device, Kind::Device).await?;
            if super::unlocked(pool).await? != epoch {
                return Err(Fault::Forbidden);
            }
            let result = ENGINE.resolve(&provider.kind, config, reference).await;
            nodes.record_provider(&provider.id, None, result.is_some());
            let mut value = Zeroizing::new(result.ok_or(Fault::Unavailable)?);
            auth.check(device, Kind::Device).await?;
            Ok(std::mem::take(&mut *value))
        }
        Target::Node { node, conn } => {
            let request = Request {
                kind: &provider.kind,
                config,
                operation: Operation::Resolve { reference },
            };
            let result = nodes
                .provider_value(pool, (device, epoch), bot, node, conn, request)
                .await;
            if matches!(result, Ok(_) | Err(Fault::Unavailable)) {
                nodes.record_provider(&provider.id, Some(conn), result.is_ok());
            }
            result
        }
    }
}
