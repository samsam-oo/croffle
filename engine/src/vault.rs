//! Workspace credentials. Only paired devices can manage the registry; the
//! secret-input tool can search permitted metadata and use a specific revision
//! through the browser. Neither interface reads values back to its caller.
//! The only place an external credential is fetched is [`resolve`].

use std::collections::{BTreeMap, HashSet};

use axum::Extension;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};

use crate::api::{device, read_json_within, respond};
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::{Fault, guard};

mod access;
mod control;
mod keys;
pub(crate) mod passkey;
pub(crate) mod providers;
mod store;
mod values;

pub(crate) use access::{check_expiry, eligible, permitted, recheck, resolve, resolve_auto};
pub(crate) use control::{require_unlocked, unlocked};
pub(crate) use store::check_files;
use store::{Entry, Writer};
pub(crate) use values::{MAX_TOTAL, Values};

pub(crate) const DIR: &str = "vault";
pub(crate) const DOMAIN: &[u8] = b"croffle.vault.values.v1";
pub(crate) const MAX_BYTES: usize = 256 * 1024;
const MAX_ITEMS: i64 = 256;
const MAX_TEMPLATES: i64 = 64;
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
    pub bots: Vec<i64>,
    pub approval: String,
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
    pub bots: Vec<i64>,
    pub fields: Vec<Field>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Template {
    pub id: String,
    pub name: String,
    pub fields: Vec<Field>,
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
    templates: Vec<Template>,
    providers: Vec<Provider>,
    available: Vec<providers::Available>,
    activity: Vec<Activity>,
}

// Values are deliberately separate from every type serialized to a client.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Op {
    Lock {},
    Unlock {
        epoch: i64,
        passkey: Option<Box<passkey::Assertion>>,
    },
    RotateKey {
        epoch: i64,
        passkey: Option<Box<passkey::Assertion>>,
    },
    SaveItem {
        epoch: i64,
        item: Item,
        values: Values,
        passkey: Option<Box<passkey::Assertion>>,
    },
    DeleteItem {
        id: String,
    },
    SaveTemplate {
        epoch: i64,
        template: Template,
    },
    DeleteTemplate {
        id: String,
    },
    SaveProvider {
        epoch: i64,
        provider: Provider,
        values: Values,
        passkey: Option<Box<passkey::Assertion>>,
    },
    DeleteProvider {
        id: String,
    },
}

pub(crate) async fn get(State(state): State<AppState>, request: Request) -> Response {
    match device(&state, request.headers()).await {
        Ok(device) => answer(&state, device).await,
        Err(fault) => http::fault(fault),
    }
}

pub(crate) async fn post(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    request: Request,
) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let rp = passkey::browser_origin(request.headers(), &client);
    let op = match read_json_within(request, MAX_BYTES).await {
        Ok(op) => op,
        Err(response) => return response,
    };
    match apply(&state, device, rp, op).await {
        Ok(()) => answer(&state, device).await,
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
    generation: Option<String>,
}

impl Item {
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
    let mut templates = Vec::new();
    let (mut tx, files) = store::reader(&state.pool, device).await?;
    let rows: Vec<OverviewRow> = sqlx::query_as(
        "SELECT kind, public_id, provider_id, metadata, generation FROM croffle.vault_index ORDER BY created_at, id",
    )
    .fetch_all(&mut *tx).await?;
    let mut referenced = HashSet::with_capacity(rows.len());
    for row in rows {
        match row.kind.as_str() {
            "item" => items
                .push(store::parse::<Item>(&row.metadata)?.public(row.public_id, row.provider_id)?),
            "template" => templates.push(store::parse(&row.metadata)?),
            "provider" => {
                let mut provider: Provider = store::parse(&row.metadata)?;
                provider.id = row.public_id;
                providers.push(provider);
            }
            _ => return Err(Fault::Unavailable),
        }
        if let Some(file) = row.generation {
            referenced.insert(file);
        }
    }
    files.sweep(&referenced);
    let activity = sqlx::query_as(
        "SELECT at, bot, origin, outcome FROM croffle.vault_activity ORDER BY position DESC LIMIT 100",
    ).fetch_all(&mut *tx).await?;
    let protected_bots =
        sqlx::query_scalar("SELECT bot FROM croffle.vault_protected_browsers ORDER BY bot")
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
        provider_states: providers::states(&state.pool, &state.nodes, &providers),
        items,
        providers,
        templates,
        available: providers::available(&state.nodes),
        activity,
    })
}

async fn writable(pool: &PgPool, device: i64, epoch: i64) -> Result<Writer, Fault> {
    let mut writer = Writer::begin(pool, device).await?;
    require_unlocked(&mut writer.tx, epoch).await?;
    Ok(writer)
}

async fn apply(state: &AppState, device: i64, rp: Option<url::Url>, op: Op) -> Result<(), Fault> {
    match op {
        Op::Lock {} => control::lock(state, device).await,
        Op::Unlock { epoch, passkey } => {
            control::change(state, device, rp, control::Action::Unlock, epoch, passkey).await
        }
        Op::RotateKey { epoch, passkey } => {
            control::change(
                state,
                device,
                rp,
                control::Action::RotateKey,
                epoch,
                passkey,
            )
            .await
        }
        Op::SaveTemplate {
            epoch,
            mut template,
        } => {
            let mut writer = writable(&state.pool, device, epoch).await?;
            label(&template.name)?;
            validate_fields(&template.fields)?;
            let (id, old) = writer
                .prepare("template", &template.id, MAX_TEMPLATES)
                .await?;
            template.id = id;
            writer
                .save("template", &template.id, &template, None::<&()>, old)
                .await
        }
        Op::SaveProvider {
            epoch,
            mut provider,
            values,
            passkey,
        } => {
            let mut writer = writable(&state.pool, device, epoch).await?;
            label(&provider.name)?;
            label(&provider.kind)?;
            if !provider.fields.is_empty() {
                validate_fields(&provider.fields)?;
            }
            let (id, old) = writer
                .prepare("provider", &provider.id, MAX_PROVIDERS)
                .await?;
            let previous: Option<Provider> = old.as_ref().map(Entry::parse).transpose()?;
            let expands = match &previous {
                Some(previous) => provider_expands(previous, &provider)?,
                None => false,
            };
            // Re-adding a bot can reactivate a linked automatic grant.
            // Verify the exact client revision before normalizing the IDs.
            if expands {
                passkey::verify_grant(
                    &state.passkeys,
                    &mut writer.tx,
                    device,
                    rp,
                    passkey::Grant::Provider(&provider),
                    passkey.map(|proof| *proof),
                )
                .await?;
            } else if passkey.is_some() {
                return Err(Fault::Invalid);
            }
            writer.bots(&mut provider.bots).await?;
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
            if require_online {
                providers::validate(&state.nodes, &provider, &config.0)?;
            }
            writer
                .save("provider", &provider.id, &provider, Some(&config.0), old)
                .await
        }
        Op::SaveItem {
            epoch,
            mut item,
            mut values,
            passkey,
        } => {
            let mut writer = writable(&state.pool, device, epoch).await?;
            validate_item(&item)?;
            let (id, old) = writer.prepare("item", &item.id, MAX_ITEMS).await?;
            // Also gate new Auto items: supplying a reference is not proof
            // that the device knows the corresponding provider secret.
            if item.approval == "auto" {
                passkey::verify_grant(
                    &state.passkeys,
                    &mut writer.tx,
                    device,
                    rp,
                    passkey::Grant::Item(&item),
                    passkey.map(|proof| *proof),
                )
                .await?;
            } else if passkey.is_some() {
                return Err(Fault::Invalid);
            }
            writer.bots(&mut item.bots).await?;
            item.id = id;
            let provider = if let Some(id) = &item.provider {
                let provider: Provider =
                    Entry::get(&mut writer.tx, "provider", id).await?.parse()?;
                if item.bots.iter().any(|bot| !provider.bots.contains(bot)) {
                    return Err(Fault::Forbidden);
                }
                item.provider = Some(provider.id.clone());
                Some(provider)
            } else {
                None
            };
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
            writer
                .save("item", &item.id, &item, Some(&values.0), old)
                .await
        }
        // Removing access remains possible during an emergency lock. Each
        // delete still names the exact revision seen by the device.
        Op::DeleteProvider { id } => {
            Writer::begin(&state.pool, device)
                .await?
                .delete("provider", &id)
                .await
        }
        Op::DeleteItem { id } => {
            Writer::begin(&state.pool, device)
                .await?
                .delete("item", &id)
                .await
        }
        Op::DeleteTemplate { id } => {
            Writer::begin(&state.pool, device)
                .await?
                .delete("template", &id)
                .await
        }
    }
}

/// Existing credentials and references are pinned to the original host
/// and schema. Even supplying new credentials cannot retarget a link.
fn provider_expands(previous: &Provider, next: &Provider) -> Result<bool, Fault> {
    if previous.kind != next.kind || previous.node != next.node || previous.fields != next.fields {
        return Err(Fault::Conflict);
    }
    Ok(next.bots.iter().any(|bot| !previous.bots.contains(bot)))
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
        || !origin.starts_with("https://")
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
        || (item.approval == "auto" && item.bots.is_empty())
        || item
            .expires_at
            .is_some_and(|at| !(1..=253_402_300_799).contains(&at))
    {
        return Err(Fault::Invalid);
    }
    if !item.origin.is_empty() || !item.bots.is_empty() {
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
        bots: vec![bot],
        approval: "ask".to_owned(),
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
    (device, epoch, approval): (i64, i64, &passkey::Approval),
    bot: i64,
    origin: &str,
    title: &str,
    fields: &[Field],
    values: &BTreeMap<String, String>,
) -> Result<(), Fault> {
    let mut item = input_item(bot, origin, title, fields, values)?;
    let mut writer = writable(pool, device, epoch).await?;
    approval.recheck(&mut writer.tx).await?;
    writer.bots(&mut item.bots).await?;
    (item.id, _) = writer.prepare("item", &item.id, MAX_ITEMS).await?;
    let selected = values::Selected {
        fields: &item.fields,
        values,
    };
    writer
        .save("item", &item.id, &item, Some(&selected), None)
        .await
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
    Ok(tx.commit().await?)
}

/// The authorization transaction records dispatch before waiting on the
/// browser. Cancellation or an ambiguous result must not erase the alert.
pub(crate) async fn dispatch(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    origin: &str,
    automatic: bool,
) -> Result<i64, Fault> {
    activity(tx, bot, origin, "dispatched", automatic).await
}

async fn activity(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    origin: &str,
    outcome: &str,
    automatic: bool,
) -> Result<i64, Fault> {
    validate_origin(origin)?;
    // Serialize pruning independently of the file lock. A dispatch may
    // already hold a shared file lock and must never try to upgrade it.
    sqlx::query("LOCK TABLE croffle.vault_activity IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut **tx)
        .await?;
    let position = sqlx::query_scalar(
        "INSERT INTO croffle.vault_activity (bot, origin, outcome, dispatched_at_ms, automatic) \
         VALUES ($1, $2, $3, CASE WHEN $3 = 'dispatched' THEN floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint END, $4) \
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
    Ok(())
}

#[cfg(test)]
mod tests;
