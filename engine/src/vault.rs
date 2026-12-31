//! Workspace credentials. Only paired devices can manage the registry; the
//! secret-input tool can search permitted metadata and use a specific revision
//! through the browser or execution-only tool templates. Of an item for automatic use it also reads the fields
//! that are no secrets. Only paired devices can edit a live provider item.
//! Browsing returns validated metadata, including Login usernames, not secrets.

use std::collections::{BTreeMap, HashSet};

use crate::db::PgPool;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use croffle_provider::{Browse, Edit, Listing};
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};

use crate::api::{device, read_json_within, respond};
use crate::http::{self, AppState};
use crate::{Fault, guard, mcp};

mod access;
mod catalog;
mod control;
mod inventory;
mod keys;
mod logins;
pub(crate) mod providers;
mod store;
pub(crate) mod tool;
pub(crate) mod trust;
mod values;

pub(crate) use access::{
    check_expiry, desktop_items, eligible, permitted, recheck, resolve, resolve_auto,
    resolve_desktop,
};
pub(crate) use catalog::{Catalog, catalog};
pub(crate) use control::{require_unlocked, unlocked};
pub(crate) use inventory::{Inventory, Names};
pub(crate) use logins::{Login, Logins, Role, Search, logins, other_logins, warm_up};
pub(crate) use store::check_files;
use store::{Entry, Writer};
pub(crate) use values::{MAX_TOTAL, Values};

pub(crate) const DIR: &str = "vault";
pub(crate) const DOMAIN: &[u8] = b"croffle.vault.values.v1";
/// Stands for the origin in the activity of a value typed on a node's desktop.
pub(crate) const DESKTOP: &str = "desktop";
pub(crate) const MAX_BYTES: usize = 256 * 1024;
const MAX_ITEMS: i64 = 256;
const MAX_PROVIDERS: i64 = 32;
const MAX_FIELDS: usize = 16;

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Field {
    pub id: String,
    pub label: String,
    pub kind: String,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Item {
    pub id: String,
    pub name: String,
    pub origin: String,
    pub fields: Vec<Field>,
    /// The bots that may use it, in ascending order. `None` is every bot,
    /// later ones included.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub bots: Option<Vec<i64>>,
    pub approval: String,
    /// Its bots may type the values into any app on a node's desktop. Never
    /// a grant for a website or for commands.
    #[serde(default)]
    pub desktop: bool,
    /// Explicit command opt-in, never a grant for desktop typing or a site.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub commands: bool,
    // Clearing either is an explicit choice, not an omitted edit field.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub expires_at: Option<i64>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub provider: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Provider {
    pub id: String,
    pub name: String,
    pub kind: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub node: Option<i64>,
    /// As for an [`Item`].
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub bots: Option<Vec<i64>>,
    pub fields: Vec<Field>,
}

/// Whether a grant to `bots` covers `bot`. That does not prove that `bot`
/// exists: see [`store::active_bot`].
fn covers(bots: Option<&[i64]>, bot: i64) -> bool {
    bots.is_none_or(|bots| bots.contains(&bot))
}

/// Whether `bots` has any, be it a later one, that `grant` does not cover.
fn exceeds(bots: Option<&[i64]>, grant: Option<&[i64]>) -> bool {
    grant.is_some() && bots.is_none_or(|bots| bots.iter().any(|bot| !covers(grant, *bot)))
}

// `dcli` used to be available to custom, reference-only readers. Even an
// identical schema must not turn their credentials or grants into a live
// account. This marker is sealed with the metadata, never supplied by clients.
#[derive(Deserialize, Serialize)]
struct StoredProvider {
    #[serde(flatten)]
    provider: Provider,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    dashlane: bool,
}

impl StoredProvider {
    fn bind(provider: Provider, previous: Option<Self>) -> Self {
        Self {
            dashlane: provider.kind == "dcli" && previous.is_none_or(|old| old.dashlane),
            provider,
        }
    }

    fn registered(&self) -> bool {
        self.provider.kind != "dcli" || self.dashlane
    }
}

#[derive(Clone, Deserialize, Serialize, sqlx::FromRow)]
pub(crate) struct Activity {
    pub at: i64,
    pub bot: i64,
    pub origin: String,
    pub outcome: String,
}

#[derive(Serialize)]
struct Overview {
    locked: bool,
    epoch: i64,
    key_version: i64,
    protected_bots: Vec<i64>,
    provider_states: BTreeMap<String, &'static str>,
    items: Vec<Item>,
    providers: Vec<Provider>,
    available: Vec<providers::Available>,
    trusted_sites: Vec<trust::Site>,
    activity: Vec<Activity>,
}

// Values are deliberately separate from every type serialized to a client.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Op {
    Lock {},
    Unlock {
        epoch: i64,
    },
    RotateKey {
        epoch: i64,
    },
    SaveItem {
        epoch: i64,
        item: Item,
        values: Values,
    },
    DeleteItem {
        id: String,
    },
    SaveProvider {
        epoch: i64,
        provider: Provider,
        values: Values,
    },
    BrowseProvider {
        epoch: i64,
        id: String,
        browse: Browse,
    },
    EditProviderItem {
        epoch: i64,
        id: String,
        edit: Edit,
    },
    DeleteProvider {
        id: String,
    },
    RevokeTrustedSite {
        id: String,
    },
}

pub(crate) async fn get(State(state): State<AppState>, request: Request) -> Response {
    match device(&state, request.headers()).await {
        Ok(device) => answer(&state, device).await,
        Err(fault) => http::fault(fault),
    }
}

pub(crate) async fn post(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let op = match read_json_within(request, MAX_BYTES).await {
        Ok(op) => op,
        Err(response) => return response,
    };
    match apply(&state, device, op).await {
        Ok(Some(mut listing)) => {
            // References authenticate field choices on the private wire only.
            for entry in &mut listing.entries {
                entry.reference = None;
            }
            respond(StatusCode::OK, &listing)
        }
        Ok(None) => answer(&state, device).await,
        Err(fault) => http::fault(fault),
    }
}

async fn answer(state: &AppState, device: i64) -> Response {
    match overview(state, device).await {
        Ok(overview) => respond(StatusCode::OK, &overview),
        Err(fault) => http::fault(fault),
    }
}

#[derive(sqlx::FromRow)]
struct OverviewRow {
    kind: String,
    public_id: String,
    provider_id: Option<String>,
    metadata: String,
    generation: String,
}

impl Provider {
    fn grants_items(&self) -> bool {
        self.kind == "op"
    }

    fn allows_links(&self) -> bool {
        self.kind != "dcli"
    }
}

impl Item {
    // Only apply this to a view of the item, never to the metadata used to
    // open its sealed file. Old 1Password links may have narrower grants.
    fn inherit_grant(&mut self, provider: &Provider) {
        if provider.grants_items() {
            if self.origin.is_empty() && !self.desktop && !self.commands {
                self.bots = Some(Vec::new());
            } else {
                self.bots.clone_from(&provider.bots);
            }
            let approval = if self.grants_nobody() { "ask" } else { "auto" };
            approval.clone_into(&mut self.approval);
        }
    }

    fn grants_nobody(&self) -> bool {
        self.bots.as_ref().is_some_and(Vec::is_empty)
    }

    fn public(mut self, id: String, provider_id: Option<String>) -> Result<Self, Fault> {
        if self.provider.is_some() != provider_id.is_some() {
            return Err(Fault::Unavailable);
        }
        self.id = id;
        self.provider = provider_id;
        Ok(self)
    }
}

async fn overview(state: &AppState, device: i64) -> Result<Overview, Fault> {
    let mut items = Vec::new();
    let mut providers = Vec::new();
    let mut provider_states = BTreeMap::new();
    let readers = providers::Readers::new(&state.pool, &state.nodes)?;
    let (mut tx, files) = store::reader(&state.pool, device).await?;
    let rows: Vec<OverviewRow> = sqlx::query_as(
        "SELECT kind, public_id, provider_id, metadata, generation FROM croffle.vault_index ORDER BY created_at, id",
    )
    .fetch_all(&mut *tx).await?;
    // Grants are part of the authenticated metadata. Filter only the
    // public view; never rewrite a sealed entry to retire a bot.
    let bots: Vec<i64> = sqlx::query_scalar("SELECT id FROM croffle.bots ORDER BY id")
        .fetch_all(&mut *tx)
        .await?;
    let retire = |grant: &mut Option<Vec<i64>>| {
        if let Some(ids) = grant {
            ids.retain(|id| bots.binary_search(id).is_ok());
        }
    };
    let mut referenced = HashSet::with_capacity(rows.len());
    for row in rows {
        match row.kind.as_str() {
            "item" => items
                .push(store::parse::<Item>(&row.metadata)?.public(row.public_id, row.provider_id)?),
            "provider" => {
                let mut stored: StoredProvider = store::parse(&row.metadata)?;
                stored.provider.id = row.public_id;
                retire(&mut stored.provider.bots);
                let status = readers.state(&stored);
                provider_states.insert(stored.provider.id.clone(), status);
                providers.push(stored.provider);
            }
            _ => return Err(Fault::Unavailable),
        }
        referenced.insert(row.generation);
    }
    for item in &mut items {
        retire(&mut item.bots);
        if item.grants_nobody() && item.approval == "auto" {
            "ask".clone_into(&mut item.approval);
        }
        if let Some(id) = &item.provider {
            let provider = providers
                .iter()
                .find(|provider| provider.id == *id)
                .ok_or(Fault::Unavailable)?;
            item.inherit_grant(provider);
        }
    }
    files.sweep(&referenced);
    // Unlike grants, keep records that no longer match anything, even for
    // a deleted bot: the user must be able to see and revoke them.
    let trusted_sites = trust::list(&mut tx).await?;
    let activity = sqlx::query_as(
        "SELECT at, bot, origin, outcome FROM croffle.vault_activity ORDER BY position DESC LIMIT 100",
    ).fetch_all(&mut *tx).await?;
    let protected_bots = sqlx::query_scalar(
        "SELECT bot FROM croffle.vault_protected_browsers p \
             JOIN croffle.bots b ON b.id = p.bot ORDER BY bot",
    )
    .fetch_all(&mut *tx)
    .await?;
    let (locked, epoch) =
        sqlx::query_as("SELECT locked, epoch FROM croffle.vault_control WHERE singleton")
            .fetch_one(&mut *tx)
            .await?;
    tx.commit().await?;
    Ok(Overview {
        locked,
        epoch,
        key_version: files.version(),
        protected_bots,
        provider_states,
        items,
        providers,
        available: readers.available(),
        trusted_sites,
        activity,
    })
}

/// After what `device` did opened the way to more login names.
fn warm_up_soon(state: &AppState, device: i64) {
    let (pool, nodes) = (state.pool.clone(), state.nodes.clone());
    tokio::spawn(warm_up(pool, nodes, Some(device)));
}

async fn writable(pool: &PgPool, device: i64, epoch: i64) -> Result<Writer, Fault> {
    let mut writer = Writer::begin(pool, device).await?;
    require_unlocked(&mut writer.tx, epoch).await?;
    Ok(writer)
}

async fn apply(state: &AppState, device: i64, op: Op) -> Result<Option<Listing>, Fault> {
    match op {
        Op::BrowseProvider { epoch, id, browse } => {
            // A live Login locator belongs to the engine, not the browse API.
            if matches!(browse, Browse::Logins { .. } | Browse::OtherLogins { .. }) {
                return Err(Fault::Invalid);
            }
            return providers::browse(&state.pool, &state.nodes, device, epoch, None, &id, &browse)
                .await
                .map(Some);
        }
        Op::EditProviderItem { epoch, id, edit } => {
            providers::edit(&state.pool, &state.nodes, device, epoch, &id, &edit).await
        }
        Op::Lock {} => control::lock(state, device).await,
        Op::Unlock { epoch } => {
            control::change(state, device, control::Action::Unlock, epoch).await
        }
        Op::RotateKey { epoch } => {
            control::change(state, device, control::Action::RotateKey, epoch).await
        }
        Op::SaveProvider {
            epoch,
            mut provider,
            values,
        } => {
            let mut writer = writable(&state.pool, device, epoch).await?;
            label(&provider.name)?;
            label(&provider.kind)?;
            if !provider.fields.is_empty() {
                validate_fields(&provider.fields)?;
            }
            let replaced = std::mem::take(&mut provider.id);
            let (id, old) = writer.prepare("provider", &replaced, MAX_PROVIDERS).await?;
            let previous: Option<StoredProvider> = old.as_ref().map(Entry::parse).transpose()?;
            let expands = match &previous {
                Some(previous) => provider_expands(&previous.provider, &provider)?,
                None => false,
            };
            provider.bots = mcp::bots(&mut writer.tx, provider.bots).await?;
            provider.id = id;
            let mut config = values;
            let mut require_online = true;
            if let Some(row) = &old {
                if config.0.is_empty() {
                    // Revocation must work even when the node is offline.
                    require_online = expands;
                    config = row.open(&writer.files)?;
                } else {
                    // Even changing one server address could send an existing
                    // token to a new host. Require a full, unlinked config.
                    writer.unlinked(&provider.id).await?;
                }
            }
            config.check(&provider.fields, 16 * 1024)?;
            let stored = StoredProvider::bind(provider, previous);
            if require_online {
                if !stored.registered() {
                    return Err(Fault::Conflict);
                }
                providers::Readers::new(&state.pool, &state.nodes)?
                    .validate(&stored.provider, &config.0)?;
            }
            writer
                .save("provider", &stored.provider.id, &stored, &config.0, old)
                .await?;
            state.nodes.login_names().forget(&replaced);
            warm_up_soon(state, device);
            Ok(())
        }
        Op::SaveItem {
            epoch,
            mut item,
            mut values,
        } => {
            let mut writer = writable(&state.pool, device, epoch).await?;
            validate_item(&item)?;
            let (id, old) = writer.prepare("item", &item.id, MAX_ITEMS).await?;
            item.id = id;
            let provider = if let Some(id) = &item.provider {
                let stored: StoredProvider =
                    Entry::get(&mut writer.tx, "provider", id).await?.parse()?;
                let provider = stored.provider;
                if !provider.allows_links() {
                    return Err(Fault::Invalid);
                }
                item.provider = Some(provider.id.clone());
                Some(provider)
            } else {
                None
            };
            if provider.as_ref().is_some_and(Provider::grants_items) {
                // Don't persist client grants or a snapshot of the connection.
                item.bots = Some(Vec::new());
                "ask".clone_into(&mut item.approval);
            } else {
                item.bots = mcp::bots(&mut writer.tx, item.bots).await?;
                if let Some(provider) = &provider
                    && exceeds(item.bots.as_deref(), provider.bots.as_deref())
                {
                    return Err(Fault::Forbidden);
                }
            }
            if let Some(row) = &old
                && !values.complete(&item.fields)
            {
                let previous: Item = row.parse()?;
                values.retain_unchanged(&item, &previous, row.open(&writer.files)?)?;
            }
            values.check(&item.fields, MAX_TOTAL)?;
            if let Some(provider) = provider {
                for reference in values.0.values() {
                    if reference.len() > 2048 {
                        return Err(Fault::Invalid);
                    }
                    providers::validate_reference(&provider, reference)?;
                }
            } else {
                for field in &item.fields {
                    values::validate_local(field, &values.0[&field.id])?;
                }
            }
            writer.save("item", &item.id, &item, &values.0, old).await
        }
        // Removing access remains possible during an emergency lock. Each
        // delete still names the exact revision seen by the device.
        Op::DeleteProvider { id } => {
            Writer::begin(&state.pool, device)
                .await?
                .delete("provider", &id)
                .await?;
            state.nodes.login_names().forget(&id);
            Ok(())
        }
        Op::DeleteItem { id } => {
            Writer::begin(&state.pool, device)
                .await?
                .delete("item", &id)
                .await
        }
        Op::RevokeTrustedSite { id } => trust::revoke(&state.pool, device, &id).await,
    }?;
    Ok(None)
}

/// Existing credentials and references are pinned to the original host
/// and schema. Even supplying new credentials cannot retarget a link.
fn provider_expands(previous: &Provider, next: &Provider) -> Result<bool, Fault> {
    if previous.kind != next.kind || previous.node != next.node || previous.fields != next.fields {
        return Err(Fault::Conflict);
    }
    Ok(exceeds(next.bots.as_deref(), previous.bots.as_deref()))
}

fn label(text: &str) -> Result<(), Fault> {
    if text.trim() != text
        || text.is_empty()
        || text.chars().count() > 120
        || text.chars().any(char::is_control)
    {
        return Err(Fault::Invalid);
    }
    guard::check(text)
}

pub(crate) fn validate_origin(origin: &str) -> Result<(), Fault> {
    if origin.len() > 512
        || !(origin.starts_with("https://") || origin.starts_with("http://"))
        || !url::Url::parse(origin).is_ok_and(|url| url.origin().ascii_serialization() == origin)
    {
        return Err(Fault::Invalid);
    }
    guard::check(origin)
}

pub(crate) fn validate_fields(fields: &[Field]) -> Result<(), Fault> {
    if !(1..=MAX_FIELDS).contains(&fields.len()) {
        return Err(Fault::Invalid);
    }
    for (index, field) in fields.iter().enumerate() {
        let id = &field.id;
        if id.len() > 48
            || !id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            || fields[..index].iter().any(|other| other.id == *id)
            || !matches!(
                field.kind.as_str(),
                "text"
                    | "email"
                    | "url"
                    | "password"
                    | "concealed"
                    | "otp"
                    | "api_key"
                    | "ssh_key"
                    | "file"
                    | "custom"
            )
        {
            return Err(Fault::Invalid);
        }
        guard::check(id)?;
        label(&field.label)?;
    }
    Ok(())
}

fn validate_item(item: &Item) -> Result<(), Fault> {
    label(&item.name)?;
    validate_fields(&item.fields)?;
    if !matches!(item.approval.as_str(), "ask" | "auto")
        || (item.approval == "auto" && item.grants_nobody())
        || (item.desktop && item.approval != "auto")
        || item
            .expires_at
            .is_some_and(|at| !(1..=253_402_300_799).contains(&at))
    {
        return Err(Fault::Invalid);
    }
    if item.commands && !item.origin.is_empty() {
        return Err(Fault::Invalid);
    }
    if !item.origin.is_empty() || !(item.grants_nobody() || item.desktop || item.commands) {
        validate_origin(&item.origin)?;
    }
    Ok(())
}

/// Explicit opt-in from a manual form. A typed one-time code is not a
/// generator seed; it never crosses into storage, even alongside a password.
fn input_item(
    bot: i64,
    origin: &str,
    title: &str,
    fields: &[Field],
    values: &BTreeMap<String, String>,
) -> Result<Item, Fault> {
    validate_fields(fields)?;
    values::check(fields, values, MAX_TOTAL)?;
    let item = Item {
        id: String::new(),
        name: title.to_owned(),
        origin: origin.to_owned(),
        fields: fields
            .iter()
            .filter(|field| field.kind != "otp")
            .cloned()
            .collect(),
        bots: Some(vec![bot]),
        approval: "ask".to_owned(),
        desktop: false,
        commands: false,
        expires_at: None,
        provider: None,
    };
    validate_item(&item)?;
    for field in &item.fields {
        values::validate_local(field, &values[&field.id])?;
    }
    Ok(item)
}

pub(crate) async fn save_input(
    pool: &PgPool,
    (device, epoch): (i64, i64),
    bot: i64,
    origin: &str,
    title: &str,
    fields: &[Field],
    values: &BTreeMap<String, String>,
) -> Result<(), Fault> {
    let mut item = input_item(bot, origin, title, fields, values)?;
    let mut writer = writable(pool, device, epoch).await?;
    item.bots = mcp::bots(&mut writer.tx, item.bots).await?;
    (item.id, _) = writer.prepare("item", &item.id, MAX_ITEMS).await?;
    let selected = values::Selected {
        fields: &item.fields,
        values,
    };
    writer.save("item", &item.id, &item, &selected, None).await
}

/// No request title, item, field, value or provider response is recorded.
pub(crate) async fn audit(
    pool: &PgPool,
    bot: i64,
    origin: &str,
    outcome: &str,
) -> Result<(), Fault> {
    if !matches!(outcome, "failed" | "cancelled" | "expired" | "denied") {
        return Err(Fault::Invalid);
    }
    let mut tx = pool.begin().await?;
    activity(&mut tx, bot, origin, outcome, false).await?;
    tx.commit().await?;
    crate::rpc::changes::publish(pool, croffle_proto::v1::RpcMethod::VaultGet);
    crate::rpc::changes::publish(pool, croffle_proto::v1::RpcMethod::InboxGet);
    Ok(())
}

/// The authorization transaction records dispatch before waiting on the
/// browser. Cancellation or an ambiguous result must not erase the notice.
pub(crate) async fn dispatch(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    origin: &str,
    automatic: bool,
) -> Result<i64, Fault> {
    activity(tx, bot, origin, "dispatched", automatic).await
}

/// Records values without secrets that a bot gets to read itself. The audit
/// stays unconditional; only an opted-in use gets an Inbox notice.
pub(crate) async fn record_read(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    origin: &str,
) -> Result<(), Fault> {
    activity(tx, bot, origin, "read", true).await.map(drop)
}

async fn activity(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    origin: &str,
    outcome: &str,
    automatic: bool,
) -> Result<i64, Fault> {
    if origin != DESKTOP && origin != "command" {
        validate_origin(origin)?;
    }
    // Serialize pruning independently of the file lock. A dispatch may
    // already hold a shared file lock and must never try to upgrade it.
    sqlx::query("LOCK TABLE croffle.vault_activity IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut **tx)
        .await?;
    let position = sqlx::query_scalar(
        "INSERT INTO croffle.vault_activity (bot, origin, outcome, dispatched_at_ms, automatic, notice_at) \
         SELECT $1, $2, $3, CASE WHEN $3 = 'dispatched' THEN floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint END, $4, \
             CASE WHEN $3 IN ('dispatched', 'read') AND EXISTS ( \
                 SELECT FROM croffle.settings WHERE key = 'notifications.security' AND value = 'true' \
             ) THEN clock_timestamp() END \
         RETURNING position",
    )
    .bind(bot)
    .bind(origin)
    .bind(outcome)
    .bind(automatic)
    .fetch_one(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM croffle.vault_activity WHERE position <= (SELECT position FROM croffle.vault_activity ORDER BY position DESC OFFSET 100 LIMIT 1)")
        .execute(&mut **tx).await?;
    Ok(position)
}

pub(crate) async fn finish_dispatch(
    pool: &PgPool,
    position: i64,
    outcome: &str,
) -> Result<(), Fault> {
    if !matches!(outcome, "submitted" | "failed") {
        return Err(Fault::Invalid);
    }
    // Never recreate an entry pruned during a long wait.
    sqlx::query(
        "UPDATE croffle.vault_activity SET outcome = $2 WHERE position = $1 AND outcome = 'dispatched'",
    )
    .bind(position)
    .bind(outcome)
    .execute(pool)
    .await?;
    crate::rpc::changes::publish(pool, croffle_proto::v1::RpcMethod::VaultGet);
    crate::rpc::changes::publish(pool, croffle_proto::v1::RpcMethod::InboxGet);
    Ok(())
}

#[cfg(test)]
mod tests;
