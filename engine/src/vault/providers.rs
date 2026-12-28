//! Resolve only saved references. The device cannot choose a program or URL,
//! and a credential for one provider must never fall back to another host.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use croffle_provider::{Config, Registry, Schema};
use serde::Serialize;
use sqlx::PgPool;
use zeroize::Zeroizing;

use super::Provider;
use crate::Fault;
use crate::auth::{Auth, Kind};
use crate::nodes::Hub;

static ENGINE: LazyLock<Registry> = LazyLock::new(|| Registry::load(false));

#[derive(Serialize)]
pub(super) struct Available {
    node: Option<i64>,
    #[serde(flatten)]
    schema: Schema,
}

pub(super) fn available(nodes: &Hub) -> Vec<Available> {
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
    if nodes.engine_providers() {
        for schema in ENGINE.schemas() {
            add(None, schema);
        }
    }
    nodes.provider_catalog(|node, schema| add(Some(node), schema));
    available.sort_unstable_by_key(|item| item.node);
    available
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

// Never open credentials, inspect external records or ping an endpoint for
// the overview. A matching advertisement alone doesn't prove authentication.
pub(super) fn states(
    pool: &PgPool,
    nodes: &Hub,
    providers: &[Provider],
) -> BTreeMap<String, &'static str> {
    providers
        .iter()
        .map(|provider| {
            let matches = |schema: &Schema| matches_schema(provider, schema);
            let state = match provider.node {
                Some(node) => nodes.provider_state(pool, node, &provider.id, matches),
                None if nodes.engine_providers()
                    && crate::accounts::for_pool(pool)
                        .is_some_and(|account| account.is_primary())
                    && ENGINE.schemas().any(matches) =>
                {
                    nodes.provider_outcome(&provider.id, None)
                }
                None => "unavailable",
            };
            (provider.id.clone(), state)
        })
        .collect()
}

fn target(nodes: &Hub, provider: &Provider, config: &Config) -> Option<Target> {
    let matches = |schema: &Schema| matches_schema(provider, schema) && schema.accepts(config);
    match provider.node {
        Some(node) => nodes
            .provider_connection(node, matches)
            .map(|conn| Target::Node { node, conn }),
        None if nodes.engine_providers() && ENGINE.schemas().any(matches) => Some(Target::Engine),
        None => None,
    }
}

pub(super) fn validate(nodes: &Hub, provider: &Provider, config: &Config) -> Result<(), Fault> {
    target(nodes, provider, config)
        .map(|_| ())
        .ok_or(Fault::Invalid)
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
    reference: &'a str,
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
    match target(nodes, provider, config).ok_or(Fault::Unavailable)? {
        Target::Engine => {
            if !crate::accounts::for_pool(pool).is_some_and(|account| account.is_primary()) {
                return Err(Fault::Forbidden);
            }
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
                reference,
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
