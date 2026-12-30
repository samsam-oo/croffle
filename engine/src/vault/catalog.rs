//! Private bot discovery. Only the connection list is local; every deeper
//! page is projected from a fresh, authorized reader response.

use crate::db::PgPool;
use croffle_provider::Browse;
use serde_json::{Value, json};

use super::{providers, require_unlocked, store};
use crate::auth::{Auth, Kind};
use crate::nodes::Hub;
use crate::{Fault, guard};

const PAGE: usize = 20;

pub(crate) struct Catalog<'a> {
    pub provider_id: Option<&'a str>,
    pub vault: Option<&'a str>,
    pub item: Option<&'a str>,
    pub query: &'a str,
    pub offset: usize,
}

impl Catalog<'_> {
    fn page<T>(
        &self,
        rows: Vec<T>,
        terms: impl Fn(&T) -> (&str, Option<&str>),
        project: impl Fn(T) -> Value,
    ) -> Value {
        let query = self.query.trim().to_lowercase();
        let mut matches = rows
            .into_iter()
            .filter(|row| {
                let (label, username) = terms(row);
                query.is_empty()
                    || label.to_lowercase().contains(&query)
                    || username.is_some_and(|name| name.to_lowercase().contains(&query))
            })
            .skip(self.offset);
        let entries = matches.by_ref().take(PAGE).map(project).collect();
        let next = matches.next().map(|_| self.offset + PAGE);
        let mut result = json!({"next":next});
        result["entries"] = Value::Array(entries);
        result
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct Connection {
    pub id: String,
    pub name: String,
    pub kind: String,
}

// Discover grants within the workspace's current reader scope. This needs
// neither the sealed configuration nor a live connection to a granted node.
pub(super) async fn connections(
    pool: &PgPool,
    nodes: &Hub,
    device: i64,
    epoch: i64,
    bot: i64,
) -> Result<Vec<Connection>, Fault> {
    Auth::new(pool.clone()).check(device, Kind::Device).await?;
    let mut tx = store::authorized(pool, device).await?;
    require_unlocked(&mut tx, epoch).await?;
    let readers = providers::Readers::new(pool, nodes)?;
    let rows: Vec<Connection> = sqlx::query_as(
        "SELECT i.public_id AS id, \
             CASE WHEN p.kind = 'op' THEN '1Password' ELSE p.name END AS name, p.kind \
         FROM croffle.vault_index i \
         CROSS JOIN LATERAL jsonb_to_record(i.metadata::jsonb) \
             AS p(kind text, name text, node bigint, bots bigint[], dashlane boolean) \
         JOIN croffle.bots b ON b.id = $1 AND (p.bots IS NULL OR b.id = ANY(p.bots)) \
         WHERE i.kind = 'provider' AND ( \
             (p.kind = 'op' AND (p.node IS NOT NULL OR $2)) OR \
             (p.kind = 'dcli' AND p.dashlane AND (p.node IS NOT NULL OR $3)) \
         ) AND (p.node IS NULL OR EXISTS ( \
             SELECT 1 FROM croffle.devices d \
             JOIN croffle.node_grants g ON g.node_id = d.id \
             WHERE d.id = p.node AND d.kind = 'node' AND (g.scopes & $4) <> 0 \
             AND (g.bot_ids IS NULL OR b.id = ANY(g.bot_ids)) FOR SHARE \
         )) ORDER BY i.created_at, i.id FOR SHARE OF b",
    )
    .bind(bot)
    .bind(readers.allows_engine("op"))
    .bind(readers.allows_engine("dcli"))
    .bind(crate::node_wire::MCP as i32)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    for row in &rows {
        guard::check(&row.name).map_err(|_| Fault::Unavailable)?;
    }
    Ok(rows)
}

pub(crate) async fn catalog(
    pool: &PgPool,
    nodes: &Hub,
    device: i64,
    epoch: i64,
    bot: i64,
    options: Catalog<'_>,
) -> Result<Value, Fault> {
    guard::check(options.query)?;
    for selector in [options.provider_id, options.vault, options.item]
        .into_iter()
        .flatten()
    {
        guard::check(selector)?;
    }
    let (id, browse) = match (options.provider_id, options.vault, options.item) {
        (None, None, None) => {
            let rows = connections(pool, nodes, device, epoch, bot).await?;
            return Ok(options.page(
                rows,
                |row| (&row.name, None),
                |row| json!({"id":row.id,"name":row.name}),
            ));
        }
        (Some(id), None, None) => (id, Browse::Vaults),
        (Some(id), Some(vault), None) => (
            id,
            Browse::Items {
                vault: vault.into(),
            },
        ),
        (Some(id), Some(vault), Some(item)) => (
            id,
            Browse::Fields {
                vault: vault.into(),
                item: item.into(),
            },
        ),
        _ => return Err(Fault::Invalid),
    };
    let listing = providers::browse(pool, nodes, device, epoch, Some(bot), id, &browse).await?;
    let partial = listing.partial;
    let mut page = options.page(
        listing.entries,
        |row| (&row.label, row.username.as_deref()),
        |row| match (row.kind, row.username) {
            (Some(kind), _) => json!({"label":row.label,"kind":kind}),
            (None, Some(username)) => json!({"id":row.id,"label":row.label,"username":username}),
            (None, None) => json!({"id":row.id,"label":row.label}),
        },
    );
    if partial {
        page["partial"] = json!(true);
    }
    Ok(page)
}
