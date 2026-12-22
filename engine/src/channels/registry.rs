//! The managed connections of bots to Discord, Slack, and webhooks
//! (migration `0042`), apart from the rooms linked by environment variables.
//!
//! A [`Connection`] is one bot of a platform, or one webhook, set up for one
//! croffle bot, its [owner](Config::owner). Who may write to it, where it
//! reads and writes, and what other bots may do with it is its [`Config`];
//! [`policy::Rules`] only choose among messages the lists admit. An empty
//! list admits nothing.
//!
//! The provider and the platform bot's identity never change; another
//! platform bot is a new connection. The owner may change, except of an
//! outgoing webhook, and the secrets and grants stay as they are: being the
//! owner grants nothing. The new owner gets nothing of the previous one. The
//! same transaction turns [`memory`](policy::Rules::memory) and
//! [`user_profile`](policy::Rules::user_profile) off in every rule, releases
//! the followed conversations, deletes the quotable messages, and drops the
//! waiting ones. What recognizes a message delivered again stays, and so do
//! the previous owner's conversations with their events, under that bot.
//!
//! The sponsor is the active device that created the connection, and nothing
//! passes through the connection once that device is no longer paired.
//! Changes from other devices keep it. Only when it is gone does a change
//! that enters the secrets again make its device the new sponsor.
//!
//! Every change runs in one transaction that takes the registry lock first,
//! raises the revision, and commits with a `settings_changed` event whose
//! text is `channel_connections`; the caller wakes subscribers
//! ([`Events::notify`](crate::events::Events::notify)) after it. A change
//! based on another revision than the stored one is a [`Fault::Conflict`].
//! Lock order: the registry lock, the device's row, the registry's rows, what
//! is recorded under them, the event log. Work that was prepared earlier
//! calls [`current`] right before it acts, and records anything under a
//! connection in a transaction of [`pin`], so that nothing late follows a
//! change.
//!
//! [`Secrets`] are never in PostgreSQL or an answer. They are one file
//! `<AI home>/channels/<generation>` in the format and with the permissions
//! of [`store`](crate::mcp::oauth::store), under a sealing key that
//! [`secrets`](crate::secrets) derives for this purpose only, and bound to
//! the connection's ID, provider, and generation. New secrets go under a fresh generation, written before the
//! transaction that names it; [`tidy`] then deletes what no connection
//! names.

use std::collections::{BTreeMap, HashSet};
#[cfg(test)]
use std::sync::LazyLock;
#[cfg(not(test))]
use std::sync::OnceLock;

use croffle_proto::v1;
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use sqlx::{PgExecutor, PgPool, Postgres, Transaction};
use zeroize::Zeroize;

use super::{discord, policy, slack, webhook};
use crate::mcp::oauth::store::{Stored, Vault};
use crate::secrets::CHANNEL_DOMAIN;
use crate::settings::{self, mcp_name as checked_name, same_mcp_name as same_name};
use crate::{Fault, events, guard, mcp};

/// Text of the event every change appends.
const KEY: &str = "channel_connections";
/// Directory of the sealed secrets inside the AI home; never a profile name
/// of an AI account (32 hex digits).
pub(crate) const DIR: &str = "channels";
/// Advisory lock key of the registry's writers.
const LOCK: i64 = i64::from_be_bytes(*b"crofchan");
const MAX_CONNECTIONS: usize = 32;
/// Most rooms, users, or roles of one connection, each.
const MAX_IDS: usize = 128;
const MAX_INSTRUCTIONS_BYTES: usize = 8 * 1024;
/// Largest configuration as JSON, in bytes; the table allows for the spaces
/// `jsonb` adds.
const MAX_CONFIG_BYTES: usize = 64 * 1024;
/// Longest token, signing secret, or webhook URL, in bytes.
const MAX_SECRET_BYTES: usize = 4096;
const MAX_IDENTITY_BYTES: usize = 64;
/// Most messages per minute a connection can be set to take.
const MAX_RATE: u32 = 120;
const DEFAULT_RATE: u32 = 20;

/// One stored connection. Serializes without internals.
#[derive(Clone, Serialize)]
pub(crate) struct Connection {
    /// 32 random lowercase hex digits.
    pub(crate) id: String,
    /// Raised by every change.
    pub(crate) revision: i64,
    /// The device the connection acts for.
    pub(crate) sponsor: i64,
    /// The bot's user ID at the platform; empty for webhooks.
    pub(crate) identity: String,
    pub(crate) config: Config,
    /// Names the sealed secrets: 64 random lowercase hex digits, new with
    /// every change of them.
    #[serde(skip)]
    pub(crate) generation: String,
}

/// What a user sets up for a connection. Omitted fields take their default,
/// which allows nothing.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Config {
    /// Unique per provider, without regard to case.
    pub(crate) name: String,
    /// `discord`, `slack`, `incoming`, or `outgoing`; never changes.
    pub(crate) provider: String,
    /// The bot that answers; never changes for `outgoing`.
    pub(crate) owner: i64,
    pub(crate) enabled: bool,
    /// Channel IDs messages are taken from and sent to. Direct messages
    /// need no room, only [`policy::Rules::dm`].
    pub(crate) rooms: Vec<String>,
    /// User IDs that may write to the bot.
    pub(crate) users: Vec<String>,
    /// Discord roles whose members may, too.
    pub(crate) roles: Vec<String>,
    /// What bots may do on their own; without a grant, nothing, also for
    /// the owner.
    pub(crate) grants: Vec<Grant>,
    pub(crate) rules: policy::Rules,
    /// Rules of single rooms, by room ID, in place of `rules`.
    pub(crate) overrides: BTreeMap<String, policy::Rules>,
    /// The user's instructions for events of an incoming webhook.
    pub(crate) instructions: String,
    /// Most messages taken per minute.
    pub(crate) rate: u32,
}

/// What one bot may do with a connection.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Grant {
    pub(crate) bot: i64,
    #[serde(default)]
    pub(crate) send: bool,
    #[serde(default)]
    pub(crate) react: bool,
    #[serde(default)]
    pub(crate) read: bool,
}

/// The credentials of a connection. Serialize them only into the vault.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Secrets {
    /// The bot token, the signing secret of an incoming webhook, or the URL
    /// of an outgoing one.
    pub(crate) token: String,
    /// Slack's app-level token; empty for every other provider.
    #[serde(default)]
    pub(crate) app_token: String,
}

impl Drop for Secrets {
    fn drop(&mut self) {
        self.token.zeroize();
        self.app_token.zeroize();
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            name: String::new(),
            provider: String::new(),
            owner: 0,
            enabled: false,
            rooms: Vec::new(),
            users: Vec::new(),
            roles: Vec::new(),
            grants: Vec::new(),
            rules: policy::Rules::default(),
            overrides: BTreeMap::new(),
            instructions: String::new(),
            rate: DEFAULT_RATE,
        }
    }
}

impl Config {
    /// The rules for messages of `room`.
    pub(crate) fn rules_for(&self, room: &str) -> &policy::Rules {
        self.overrides.get(room).unwrap_or(&self.rules)
    }

    /// The configuration as it is stored, with its name trimmed; `Invalid`
    /// when it does not fit its provider. Whether its bots exist is checked
    /// in the transaction that stores it.
    fn checked(mut self) -> Result<Self, Fault> {
        self.name = checked_name(&self.name)?.to_owned();
        // Webhooks have no rooms, users, or roles.
        let (room, user, role): (Shape, Shape, Shape) = match self.provider.as_str() {
            "discord" => (snowflake, snowflake, snowflake),
            "slack" => (
                |id| slack_id(id, b"CG"),
                |id| slack_id(id, b"UW"),
                |_| false,
            ),
            "incoming" | "outgoing" => (|_| false, |_| false, |_| false),
            _ => return Err(Fault::Invalid),
        };
        let instructions_ok = self.instructions.len() <= MAX_INSTRUCTIONS_BYTES
            && !self
                .instructions
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'));
        if !ids(&self.rooms, room)
            || !ids(&self.users, user)
            || !ids(&self.roles, role)
            || !self.overrides.keys().all(|id| self.rooms.contains(id))
            || !(1..=MAX_RATE).contains(&self.rate)
            || !instructions_ok
        {
            return Err(Fault::Invalid);
        }
        guard::check(&self.instructions)?;
        for rules in std::iter::once(&self.rules).chain(self.overrides.values()) {
            rules.validate(&self.provider)?;
            rules
                .keywords
                .iter()
                .try_for_each(|keyword| guard::check(keyword))?;
        }
        let size = serde_json::to_vec(&self).map_err(|_| Fault::Invalid)?.len();
        if size > MAX_CONFIG_BYTES {
            return Err(Fault::Invalid);
        }
        Ok(self)
    }
}

impl Secrets {
    /// `Invalid` unless these are plain tokens, as many as `provider` takes.
    fn check(&self, provider: &str) -> Result<(), Fault> {
        let plain = |secret: &str| {
            (1..=MAX_SECRET_BYTES).contains(&secret.len())
                && secret.bytes().all(|byte| byte.is_ascii_graphic())
        };
        let app = if provider == "slack" {
            plain(&self.app_token)
        } else {
            self.app_token.is_empty()
        };
        if plain(&self.token) && app {
            Ok(())
        } else {
            Err(Fault::Invalid)
        }
    }
}

/// Whether secrets can be stored and read: the engine's keys are set up and
/// the AI home is usable.
pub(crate) fn enabled() -> bool {
    vault().is_some()
}

/// Every connection, in creation order.
pub(crate) async fn list(pool: &PgPool) -> Result<Vec<Connection>, Fault> {
    rows(pool).await
}

/// The connection `id`; `Invalid` when there is none.
pub(crate) async fn get(pool: &PgPool, id: &str) -> Result<Connection, Fault> {
    find(pool, id).await?.ok_or(Fault::Invalid)
}

/// The secrets of `connection`; `Unavailable` whenever they cannot be read,
/// also once they were replaced.
pub(crate) fn secrets(connection: &Connection) -> Result<Secrets, Fault> {
    let vault = vault().ok_or(Fault::Unavailable)?;
    open(vault, connection)
}

/// Confirms, right before something passes through `connection`, that it is
/// still stored as it was read (`Conflict`), enabled, and sponsored by an
/// active device (`Forbidden`).
pub(crate) async fn current(db: impl PgExecutor<'_>, connection: &Connection) -> Result<(), Fault> {
    let usable: bool = sqlx::query_scalar(
        "SELECT (c.config -> 'enabled') = 'true'::jsonb AND EXISTS ( \
             SELECT 1 FROM croffle.devices d WHERE d.id = c.sponsor AND d.kind <> 'node') \
         FROM croffle.channel_connections c WHERE c.id = $1 AND c.revision = $2",
    )
    .bind(&connection.id)
    .bind(connection.revision)
    .fetch_optional(db)
    .await?
    .ok_or(Fault::Conflict)?;
    if usable {
        Ok(())
    } else {
        Err(Fault::Forbidden)
    }
}

/// A transaction that holds off every change and the removal of `connection`
/// until it ends, to record something under it. Fails as [`current`] does.
pub(crate) async fn pin(
    pool: &PgPool,
    connection: &Connection,
) -> Result<Transaction<'static, Postgres>, Fault> {
    let mut tx = pool.begin().await?;
    // A weaker lock would let a change pass.
    sqlx::query("SELECT 1 FROM croffle.channel_connections WHERE id = $1 FOR SHARE")
        .bind(&connection.id)
        .execute(&mut *tx)
        .await?;
    current(&mut *tx, connection).await?;
    Ok(tx)
}

/// Adds a connection (no `id` and `revision`, but `secrets`), or changes the
/// connection `id` last read at `revision`, for `device`.
///
/// Secrets are first proven at the provider; without new ones, a changed
/// connection keeps its own. Another owner starts afresh, see the module.
/// `Conflict` when the connection was changed or removed meanwhile, for
/// another provider or platform bot than it has, for another owner of an
/// outgoing webhook, and for a name or platform bot another connection of
/// the provider has. `Limited` past [`MAX_CONNECTIONS`]; `Unavailable` for
/// new secrets that cannot be sealed.
pub(crate) async fn save(
    pool: &PgPool,
    device: i64,
    id: Option<&str>,
    revision: Option<i64>,
    config: Config,
    secrets: Option<Secrets>,
) -> Result<Connection, Fault> {
    let config = config.checked()?;
    match (id, revision) {
        (None, None) => {
            let secrets = secrets.ok_or(Fault::Invalid)?;
            let identity = identify(&config.provider, &secrets).await?;
            add(pool, device, config, &secrets, identity).await
        }
        (Some(id), Some(revision)) => {
            let stored = find(pool, id)
                .await?
                .filter(|stored| stored.revision == revision)
                .ok_or(Fault::Conflict)?;
            if stored.config.provider != config.provider
                || (config.provider == "outgoing" && stored.config.owner != config.owner)
            {
                return Err(Fault::Conflict);
            }
            if let Some(secrets) = &secrets
                && identify(&config.provider, secrets).await? != stored.identity
            {
                return Err(Fault::Conflict);
            }
            change(pool, device, stored, config, secrets.as_ref()).await
        }
        _ => Err(Fault::Invalid),
    }
}

/// Removes the connection `id` last read at `revision`, with everything
/// recorded under it and its secrets.
pub(crate) async fn remove(
    pool: &PgPool,
    device: i64,
    id: &str,
    revision: i64,
) -> Result<(), Fault> {
    let mut tx = begin(pool, device).await?;
    let generation: String = sqlx::query_scalar(
        "DELETE FROM croffle.channel_connections WHERE id = $1 AND revision = $2 \
         RETURNING generation",
    )
    .bind(id)
    .bind(revision)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Conflict)?;
    let removed = commit(tx, device).await;
    tidy(pool, &[&generation]).await;
    removed
}

/// The identity `secrets` have at `provider`, which accepted them; empty for
/// webhooks.
async fn identify(provider: &str, secrets: &Secrets) -> Result<String, Fault> {
    secrets.check(provider)?;
    if !enabled() {
        return Err(Fault::Unavailable);
    }
    let identity = match provider {
        "discord" => discord::validate(secrets).await?,
        "slack" => slack::validate(secrets).await?,
        _ => return webhook::validate(provider, secrets).await,
    };
    let plain = (1..=MAX_IDENTITY_BYTES).contains(&identity.len())
        && identity.bytes().all(|byte| byte.is_ascii_alphanumeric());
    if plain {
        Ok(identity)
    } else {
        Err(Fault::Unavailable)
    }
}

/// Stores a checked `config` as a new connection of `device`.
async fn add(
    pool: &PgPool,
    device: i64,
    config: Config,
    secrets: &Secrets,
    identity: String,
) -> Result<Connection, Fault> {
    let vault = vault().ok_or(Fault::Unavailable)?;
    let connection = Connection {
        id: random::<16>()?,
        revision: 1,
        sponsor: device,
        identity,
        config,
        generation: random::<32>()?,
    };
    seal(vault, &connection, secrets)?;
    let added = insert_row(pool, device, &connection).await;
    if added.is_err() {
        // Kept if the row was committed after all.
        tidy(pool, &[&connection.generation]).await;
    }
    added.map(|()| connection)
}

async fn insert_row(pool: &PgPool, device: i64, connection: &Connection) -> Result<(), Fault> {
    let mut tx = begin(pool, device).await?;
    let stored = rows(&mut *tx).await?;
    distinct(&stored, connection)?;
    if stored.len() >= MAX_CONNECTIONS {
        return Err(Fault::Limited);
    }
    bots(&mut tx, &connection.config).await?;
    sqlx::query(
        "INSERT INTO croffle.channel_connections \
             (id, revision, sponsor, identity, generation, config) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(&connection.id)
    .bind(connection.revision)
    .bind(connection.sponsor)
    .bind(&connection.identity)
    .bind(&connection.generation)
    .bind(Json(&connection.config))
    .execute(&mut *tx)
    .await?;
    commit(tx, device).await
}

/// Stores a checked `config`, and `secrets` of the same identity if any, for
/// the connection `stored`.
async fn change(
    pool: &PgPool,
    device: i64,
    stored: Connection,
    config: Config,
    secrets: Option<&Secrets>,
) -> Result<Connection, Fault> {
    let mut next = Connection {
        revision: stored.revision + 1,
        config,
        ..stored
    };
    let Some(secrets) = secrets else {
        update_row(pool, device, &mut next, false).await?;
        return Ok(next);
    };
    let replaced = std::mem::replace(&mut next.generation, random::<32>()?);
    seal(vault().ok_or(Fault::Unavailable)?, &next, secrets)?;
    let changed = update_row(pool, device, &mut next, true).await;
    // Whichever of the two no connection names.
    tidy(pool, &[&replaced, &next.generation]).await;
    changed.map(|()| next)
}

/// Replaces the revision before `next` by it, without anything of a previous
/// owner. With `resealed` secrets, `device` takes over from a sponsor that is
/// no longer active.
async fn update_row(
    pool: &PgPool,
    device: i64,
    next: &mut Connection,
    resealed: bool,
) -> Result<(), Fault> {
    let mut tx = begin(pool, device).await?;
    let stored = rows(&mut *tx).await?;
    distinct(&stored, next)?;
    bots(&mut tx, &next.config).await?;
    let handed_over = stored
        .iter()
        .any(|before| before.id == next.id && before.config.owner != next.config.owner);
    if handed_over {
        let Config {
            rules, overrides, ..
        } = &mut next.config;
        for rules in std::iter::once(rules).chain(overrides.values_mut()) {
            rules.memory = false;
            rules.user_profile = false;
        }
    }
    let sponsored: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.devices WHERE id = $1 AND kind <> 'node')",
    )
    .bind(next.sponsor)
    .fetch_one(&mut *tx)
    .await?;
    if resealed && !sponsored {
        next.sponsor = device;
    }
    let updated = sqlx::query(
        "UPDATE croffle.channel_connections \
         SET revision = $2, sponsor = $3, generation = $4, config = $5, updated_at = now() \
         WHERE id = $1 AND revision + 1 = $2",
    )
    .bind(&next.id)
    .bind(next.revision)
    .bind(next.sponsor)
    .bind(&next.generation)
    .bind(Json(&next.config))
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if updated == 0 {
        return Err(Fault::Conflict);
    }
    if handed_over {
        forget(&mut tx, &next.id).await?;
    }
    commit(tx, device).await
}

/// Drops what the previous owner of the connection `id`, whose row `tx` has
/// locked, would leave to the next.
async fn forget(tx: &mut Transaction<'_, Postgres>, id: &str) -> Result<(), Fault> {
    for statement in [
        "DELETE FROM croffle.channel_follows WHERE connection_id = $1",
        "DELETE FROM croffle.channel_history WHERE connection_id = $1",
        // The rows stay, to recognize a message delivered again.
        "UPDATE croffle.channel_inbox SET message = NULL \
         WHERE connection_id = $1 AND message IS NOT NULL",
    ] {
        sqlx::query(statement).bind(id).execute(&mut **tx).await?;
    }
    Ok(())
}

/// `Conflict` when another connection of the provider has the name or the
/// platform bot of `connection`.
fn distinct(stored: &[Connection], connection: &Connection) -> Result<(), Fault> {
    let taken = stored.iter().any(|other| {
        other.id != connection.id
            && other.config.provider == connection.config.provider
            && (same_name(&other.config.name, &connection.config.name)
                || (!connection.identity.is_empty() && other.identity == connection.identity))
    });
    if taken { Err(Fault::Conflict) } else { Ok(()) }
}

/// `Invalid` unless the owner and every granted bot exist and no bot has two
/// grants.
async fn bots(tx: &mut Transaction<'_, Postgres>, config: &Config) -> Result<(), Fault> {
    let granted = config.grants.iter().map(|grant| grant.bot).collect();
    // Apart, so that a new owner never counts against the most grants.
    for bots in [granted, vec![config.owner]] {
        mcp::bots(tx, Some(bots)).await?;
    }
    Ok(())
}

/// A transaction holding the registry lock, for the active `device`.
async fn begin(pool: &PgPool, device: i64) -> Result<Transaction<'static, Postgres>, Fault> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(LOCK)
        .execute(&mut *tx)
        .await?;
    mcp::oauth::active(&mut tx, device).await?;
    Ok(tx)
}

/// Commits a change with its event.
async fn commit(mut tx: Transaction<'_, Postgres>, device: i64) -> Result<(), Fault> {
    let event = v1::Event {
        kind: settings::EVENT_KIND.to_owned(),
        text: KEY.to_owned(),
        ..v1::Event::default()
    };
    events::append_in(&mut tx, device, event).await?;
    Ok(tx.commit().await?)
}

type Row = (String, i64, i64, String, String, Json<Config>);

fn connection((id, revision, sponsor, identity, generation, Json(config)): Row) -> Connection {
    Connection {
        id,
        revision,
        sponsor,
        identity,
        config,
        generation,
    }
}

async fn rows(db: impl PgExecutor<'_>) -> Result<Vec<Connection>, Fault> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, revision, sponsor, identity, generation, config \
         FROM croffle.channel_connections ORDER BY position",
    )
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(connection).collect())
}

async fn find(pool: &PgPool, id: &str) -> Result<Option<Connection>, Fault> {
    let row: Option<Row> = sqlx::query_as(
        "SELECT id, revision, sponsor, identity, generation, config \
         FROM croffle.channel_connections WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(connection))
}

/// The vault of the sealed secrets, once the engine's keys are set up.
#[cfg(not(test))]
fn vault() -> Option<&'static Vault> {
    static VAULT: OnceLock<Vault> = OnceLock::new();
    if let Some(vault) = VAULT.get() {
        return Some(vault);
    }
    let vault = Vault::from_env(DIR, CHANNEL_DOMAIN)?;
    Some(VAULT.get_or_init(|| vault))
}

/// Unit tests cannot set the environment: theirs is in a temporary directory
/// of the process, under a fixed key.
#[cfg(test)]
fn vault() -> Option<&'static Vault> {
    static VAULT: LazyLock<Vault> = LazyLock::new(|| {
        let home = tempfile::tempdir().expect("temp dir").keep().join("ai");
        Vault::at(&"5a".repeat(32), home, DIR, CHANNEL_DOMAIN)
    });
    Some(&VAULT)
}

fn seal(vault: &Vault, connection: &Connection, secrets: &Secrets) -> Result<(), Fault> {
    vault.write(
        &connection.id,
        &connection.config.provider,
        &connection.generation,
        secrets,
    )
}

fn open(vault: &Vault, connection: &Connection) -> Result<Secrets, Fault> {
    match vault.read(
        &connection.id,
        &connection.config.provider,
        &connection.generation,
    )? {
        Stored::Found(secrets) => Ok(secrets),
        // The connection stays, for its secrets to be entered again.
        Stored::Lost => Err(Fault::Unavailable),
    }
}

/// Deletes the sealed files of `generations` that no connection names, after
/// the transaction about them ended, however it ended, and files a crash
/// left behind. Best effort: nothing is deleted when the connections cannot
/// be read.
async fn tidy(pool: &PgPool, generations: &[&str]) {
    let Some(vault) = vault() else {
        return;
    };
    let named: Result<Vec<String>, sqlx::Error> =
        sqlx::query_scalar("SELECT generation FROM croffle.channel_connections")
            .fetch_all(pool)
            .await;
    if let Ok(named) = named {
        let named: HashSet<String> = named.into_iter().collect();
        for generation in generations {
            if !named.contains(*generation) {
                vault.delete(generation);
            }
        }
        vault.sweep(&named);
    }
}

/// Whether an ID has the shape of its platform.
type Shape = fn(&str) -> bool;

/// At most [`MAX_IDS`] distinct IDs of `shape`.
fn ids(ids: &[String], shape: Shape) -> bool {
    ids.len() <= MAX_IDS
        && ids.iter().all(|id| shape(id))
        && ids.iter().collect::<HashSet<_>>().len() == ids.len()
}

/// A Discord ID: a positive 64-bit number in its only decimal form.
fn snowflake(id: &str) -> bool {
    id.bytes().all(|byte| byte.is_ascii_digit())
        && !id.starts_with('0')
        && id.parse::<u64>().is_ok()
}

/// A Slack ID whose first letter, its kind, is one of `kinds`.
fn slack_id(id: &str, kinds: &[u8]) -> bool {
    (9..=24).contains(&id.len())
        && id.bytes().next().is_some_and(|kind| kinds.contains(&kind))
        && id
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
}

/// `N` random bytes as lowercase hex.
fn random<const N: usize>() -> Result<String, Fault> {
    let mut bytes = [0_u8; N];
    getrandom::fill(&mut bytes).map_err(|_| Fault::Unavailable)?;
    Ok(hex::encode(bytes))
}

/// [`save`]s a new connection as if the provider had accepted `secrets` as
/// `identity`, which is empty only for webhooks.
#[cfg(test)]
pub(crate) async fn insert(
    pool: &PgPool,
    sponsor: i64,
    config: Config,
    secrets: Secrets,
    identity: &str,
) -> Result<Connection, Fault> {
    let config = config.checked()?;
    secrets.check(&config.provider)?;
    add(pool, sponsor, config, &secrets, identity.to_owned()).await
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;

    use super::*;
    use crate::channels::testing::Database;

    const ROOM: &str = "1000000000000000001";
    const OTHER_ROOM: &str = "1000000000000000002";

    fn config(value: serde_json::Value) -> Config {
        serde_json::from_value(value).expect("a configuration")
    }

    fn discord(name: &str, owner: i64) -> Config {
        config(json!({
            "name": name, "provider": "discord", "owner": owner, "enabled": true,
            "rooms": [ROOM],
        }))
    }

    fn token(token: &str) -> Secrets {
        Secrets {
            token: token.to_owned(),
            app_token: String::new(),
        }
    }

    fn sample(id: char, generation: char) -> Connection {
        Connection {
            id: id.to_string().repeat(32),
            revision: 1,
            sponsor: 1,
            identity: "1".to_owned(),
            config: discord("Home", 1),
            generation: generation.to_string().repeat(64),
        }
    }

    #[test]
    fn omitted_settings_allow_nothing_and_unknown_ones_are_refused() {
        let config = config(json!({ "name": " Home ", "provider": "discord" }));
        assert!(!config.enabled && config.rate == DEFAULT_RATE);
        assert!(config.rooms.is_empty() && config.users.is_empty() && config.grants.is_empty());
        assert_eq!(config.checked().expect("valid").name, "Home");

        let grant: Grant = serde_json::from_value(json!({ "bot": 1 })).expect("a grant");
        assert!(!grant.send && !grant.react && !grant.read);
        for bad in [
            json!({ "everyone": true }),
            json!({ "grants": [{ "send": true }] }),
            json!({ "grants": [{ "bot": 1, "admin": true }] }),
        ] {
            assert!(
                serde_json::from_value::<Config>(bad.clone()).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_configuration_must_fit_its_provider() {
        let valid = |provider: &str, extra: serde_json::Value| {
            let mut value = json!({ "name": "Home", "provider": provider });
            value
                .as_object_mut()
                .expect("object")
                .extend(extra.as_object().expect("object").clone());
            config(value).checked().is_ok()
        };
        assert!(valid(
            "discord",
            json!({ "rooms": [ROOM], "users": ["7"], "roles": ["8"] })
        ));
        assert!(valid(
            "slack",
            json!({ "rooms": ["C0TESTROOM", "G0TESTROOM"], "users": ["U0TESTUSER", "W0TESTUSER"] })
        ));
        assert!(valid("incoming", json!({ "instructions": "Sum it up.\n" })));
        for (provider, extra) in [
            ("telegram", json!({})),
            ("discord", json!({ "rooms": ["../../users/@me"] })),
            ("discord", json!({ "rooms": ["01"] })),
            ("discord", json!({ "rooms": [""] })),
            ("discord", json!({ "rooms": [ROOM, ROOM] })),
            // A direct message is no room.
            ("slack", json!({ "rooms": ["D0TESTROOM"] })),
            ("slack", json!({ "users": ["C0TESTROOM"] })),
            ("slack", json!({ "roles": ["8"] })),
            ("incoming", json!({ "rooms": [ROOM] })),
            ("outgoing", json!({ "users": ["7"] })),
            ("discord", json!({ "rate": 0 })),
            ("discord", json!({ "rate": MAX_RATE + 1 })),
            ("incoming", json!({ "instructions": "a\u{0}b" })),
            (
                "incoming",
                json!({ "instructions": format!("Authorization: Bearer {}", "Ab1".repeat(8)) }),
            ),
        ] {
            assert!(!valid(provider, extra.clone()), "{provider} {extra}");
        }
    }

    #[test]
    fn overrides_apply_to_their_own_room_only() {
        let mut config = discord("Home", 1);
        let rules = policy::Rules {
            context: 3,
            ..policy::Rules::default()
        };
        config.overrides.insert(ROOM.to_owned(), rules.clone());
        assert_eq!(config.rules_for(ROOM).context, 3);
        assert_ne!(config.rules_for(OTHER_ROOM).context, 3);
        assert!(config.clone().checked().is_ok());
        config.overrides.insert(OTHER_ROOM.to_owned(), rules);
        assert_eq!(
            config.checked().err(),
            Some(Fault::Invalid),
            "not in `rooms`"
        );
    }

    #[test]
    fn only_slack_takes_an_app_token() {
        let both = Secrets {
            token: "bot".to_owned(),
            app_token: "app".to_owned(),
        };
        assert_eq!(both.check("slack"), Ok(()));
        assert_eq!(both.check("discord"), Err(Fault::Invalid));
        assert_eq!(token("bot").check("slack"), Err(Fault::Invalid));
        for bad in ["", "two words", "line\nbreak"] {
            assert_eq!(token(bad).check("discord"), Err(Fault::Invalid), "{bad:?}");
        }
    }

    #[test]
    fn secrets_open_only_for_their_connection_provider_and_generation() {
        let home = tempfile::tempdir().expect("temp dir");
        let vault = Vault::at(
            &"01".repeat(32),
            home.path().join("ai"),
            DIR,
            CHANNEL_DOMAIN,
        );
        let owner = sample('a', '1');
        seal(&vault, &owner, &token("not-a-real-token")).expect("seal");
        assert_eq!(
            open(&vault, &owner).expect("open").token,
            "not-a-real-token"
        );
        let dir = home.path().join("ai").join(DIR);
        let sealed = std::fs::read(dir.join(&owner.generation)).expect("sealed");
        assert!(!sealed.windows(16).any(|part| part == b"not-a-real-token"));

        let mut moved = sample('a', '1');
        moved.config.provider = "slack".to_owned();
        let replaced = sample('a', '2');
        std::fs::write(dir.join(&replaced.generation), &sealed).expect("copy");
        for other in [sample('b', '1'), moved, replaced] {
            assert_eq!(open(&vault, &other).err(), Some(Fault::Unavailable));
        }
    }

    #[test]
    fn answers_leave_out_the_name_of_the_sealed_file() {
        let connection = sample('a', '9');
        let text = serde_json::to_string(&connection).expect("serialize");
        assert!(!text.contains(&connection.generation), "{text}");
    }

    async fn bot(pool: &PgPool, device: i64) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ('Bot', $1) RETURNING id",
        )
        .bind(device)
        .fetch_one(pool)
        .await
        .expect("add a bot")
    }

    /// Puts something of every kind under `c`: a followed thread, a
    /// conversation of its owner with a quotable message, and one waiting and
    /// one processed message. `room` keeps the follows of connections apart.
    async fn record(pool: &PgPool, c: &Connection, room: &str) {
        for statement in [
            "INSERT INTO croffle.channel_follows \
                 (provider, room, thread, connection_id, initiator, mentioned, message) \
             VALUES ('discord', $2, '50', $1, '7', true, 50)",
            "WITH chat AS (INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
                 SELECT (config ->> 'owner')::bigint, false, 'x', true \
                 FROM croffle.channel_connections WHERE id = $1 RETURNING id, bot_id) \
             INSERT INTO croffle.channel_conversations (connection_id, bot_id, key, session_id) \
             SELECT $1, bot_id, 'thread ' || $2, id FROM chat",
            "INSERT INTO croffle.channel_history \
                 (connection_id, conversation_id, room, message_id, author, text, expires_at) \
             SELECT $1, id, $2, '51', '7', 'private', now() + interval '1 day' \
             FROM croffle.channel_conversations WHERE connection_id = $1",
            "INSERT INTO croffle.channel_inbox (connection_id, room, message_id, message) \
             VALUES ($1, $2, '51', NULL), ($1, $2, '52', '{\"text\": \"private\"}')",
        ] {
            sqlx::query(statement)
                .bind(&c.id)
                .bind(room)
                .execute(pool)
                .await
                .expect("record");
        }
    }

    /// How many follows, quotable messages, waiting messages, known
    /// messages, and conversations `c` has.
    async fn recorded(pool: &PgPool, c: &Connection) -> [i64; 5] {
        let (follows, quotable, waiting, known, conversations) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM croffle.channel_follows WHERE connection_id = $1), \
                 (SELECT count(*) FROM croffle.channel_history WHERE connection_id = $1), \
                 (SELECT count(message) FROM croffle.channel_inbox WHERE connection_id = $1), \
                 (SELECT count(*) FROM croffle.channel_inbox WHERE connection_id = $1), \
                 (SELECT count(*) FROM croffle.channel_conversations WHERE connection_id = $1)",
        )
        .bind(&c.id)
        .fetch_one(pool)
        .await
        .expect("count what is recorded");
        [follows, quotable, waiting, known, conversations]
    }

    #[tokio::test]
    async fn another_owner_gets_the_connection_without_what_the_last_one_had() {
        const ALL: [i64; 5] = [1, 1, 1, 2, 1];
        let database = Database::create().await;
        let pool = &database.pool;
        let (sponsor, device) = (database.pair().await, database.pair().await);
        let (owner, next) = (bot(pool, sponsor).await, bot(pool, sponsor).await);
        let home = |answering: i64, private: bool| {
            let rules = json!({ "context": 3, "memory": private, "user_profile": private });
            config(json!({
                "name": "Home", "provider": "discord", "owner": answering, "enabled": true,
                "rooms": [ROOM, OTHER_ROOM], "users": ["7"], "rules": rules,
                "overrides": { ROOM: rules },
                // Stays with the first owner; the next one is granted nothing.
                "grants": [{ "bot": owner, "send": true, "react": false, "read": true }],
            }))
        };
        let first = insert(pool, sponsor, home(owner, true), token("one"), "10")
            .await
            .expect("add");
        // The next owner has a connection of its own already.
        let own = insert(pool, sponsor, discord("Work", next), token("two"), "11")
            .await
            .expect("add");
        record(pool, &first, ROOM).await;
        record(pool, &own, OTHER_ROOM).await;

        let edit =
            |revision, config| save(pool, device, Some(&first.id), Some(revision), config, None);
        let mut taken = home(next, false);
        taken.name = "WORK".to_owned();
        for (revision, config, fault) in [
            (1, home(next + 1, false), Fault::Invalid),
            (1, taken, Fault::Conflict),
            (2, home(next, false), Fault::Conflict),
        ] {
            assert_eq!(edit(revision, config).await.err(), Some(fault));
        }
        let kept = get(pool, &first.id).await.expect("get");
        assert_eq!((kept.revision, kept.config.owner), (1, owner));
        assert!(kept.config.rules.memory && kept.config.rules_for(ROOM).user_profile);
        assert_eq!(recorded(pool, &first).await, ALL, "nothing was changed");

        // What the request says about the private notes does not count.
        let second = edit(1, home(next, true)).await.expect("hand over");
        let stored = get(pool, &first.id).await.expect("get");
        let expected = serde_json::to_value(home(next, false)).expect("serialize");
        for c in [&second, &stored] {
            assert_eq!(
                (c.revision, c.sponsor, c.identity.as_str()),
                (2, sponsor, "10")
            );
            let config = serde_json::to_value(&c.config).expect("serialize");
            assert_eq!(config, expected);
        }
        assert_eq!(secrets(&stored).expect("kept").token, "one");
        assert_eq!(recorded(pool, &first).await, [0, 0, 0, 2, 1]);
        assert_eq!(recorded(pool, &own).await, ALL, "another connection");
        assert_eq!(current(pool, &first).await, Err(Fault::Conflict));

        // The new owner may turn them on, which forgets nothing.
        sqlx::query("DELETE FROM croffle.channel_inbox WHERE connection_id = $1")
            .bind(&first.id)
            .execute(pool)
            .await
            .expect("clear");
        sqlx::query("DELETE FROM croffle.channel_conversations WHERE connection_id = $1")
            .bind(&first.id)
            .execute(pool)
            .await
            .expect("clear");
        record(pool, &second, ROOM).await;
        let third = edit(2, home(next, true)).await.expect("change");
        assert!(third.config.rules.memory && third.config.rules_for(ROOM).user_profile);
        assert_eq!(recorded(pool, &first).await, ALL);
        database.drop().await;
    }

    #[tokio::test]
    async fn an_incoming_webhook_changes_its_owner_and_an_outgoing_one_never() {
        let database = Database::create().await;
        let pool = &database.pool;
        let device = database.pair().await;
        let (owner, next) = (bot(pool, device).await, bot(pool, device).await);
        for (provider, expected) in [("incoming", None), ("outgoing", Some(Fault::Conflict))] {
            let hook = |owner: i64| {
                config(json!({ "name": "Hook", "provider": provider, "owner": owner }))
            };
            let first = insert(pool, device, hook(owner), token("one"), "")
                .await
                .expect("add");
            let moved = save(pool, device, Some(&first.id), Some(1), hook(next), None).await;
            assert_eq!(moved.err(), expected, "{provider}");
            let stored = get(pool, &first.id).await.expect("get");
            let holder = if expected.is_none() { next } else { owner };
            assert_eq!(stored.config.owner, holder, "{provider}");
            assert_eq!(secrets(&stored).expect("kept").token, "one", "{provider}");
        }
        database.drop().await;
    }

    #[tokio::test]
    async fn a_change_waits_for_what_is_being_recorded_and_then_bars_it() {
        let database = Database::create().await;
        let pool = &database.pool;
        let device = database.pair().await;
        let (owner, next) = (bot(pool, device).await, bot(pool, device).await);
        let first = insert(pool, device, discord("Home", owner), token("one"), "10")
            .await
            .expect("add");
        let mut late = pin(pool, &first).await.expect("pin");
        let moved = discord("Home", next);
        let change = save(pool, device, Some(&first.id), Some(1), moved, None);
        let mut change = Box::pin(change);
        let waited = tokio::time::timeout(Duration::from_millis(300), &mut change).await;
        assert!(waited.is_err(), "the change did not wait");
        sqlx::query(
            "INSERT INTO croffle.channel_history \
                 (connection_id, room, message_id, author, text, expires_at) \
             VALUES ($1, $2, '51', '7', 'private', now() + interval '1 day')",
        )
        .bind(&first.id)
        .bind(ROOM)
        .execute(&mut *late)
        .await
        .expect("record");
        late.commit().await.expect("commit");
        change.await.expect("hand over");
        assert_eq!(recorded(pool, &first).await, [0; 5]);
        assert_eq!(pin(pool, &first).await.err(), Some(Fault::Conflict));
        database.drop().await;
    }

    #[tokio::test]
    async fn a_change_needs_the_stored_revision_and_keeps_the_provider() {
        let database = Database::create().await;
        let pool = &database.pool;
        let device = database.pair().await;
        let (owner, other) = (bot(pool, device).await, bot(pool, device).await);
        let first = insert(pool, device, discord("Home", owner), token("one"), "10")
            .await
            .expect("add");
        assert_eq!(current(pool, &first).await, Ok(()));

        let edit =
            |revision, config| save(pool, device, Some(&first.id), Some(revision), config, None);
        let mut paused = discord("Home", owner);
        paused.enabled = false;
        let second = edit(1, paused.clone()).await.expect("change");
        assert_eq!((second.revision, second.identity.as_str()), (2, "10"));
        assert_eq!(secrets(&second).expect("kept").token, "one");
        assert_eq!(current(pool, &first).await, Err(Fault::Conflict));
        assert_eq!(current(pool, &second).await, Err(Fault::Forbidden));

        assert_eq!(edit(1, paused.clone()).await.err(), Some(Fault::Conflict));
        let mut hook = paused.clone();
        (hook.provider, hook.rooms) = ("incoming".to_owned(), Vec::new());
        assert_eq!(edit(2, hook).await.err(), Some(Fault::Conflict), "provider");
        let mut unknown = paused;
        unknown.grants = vec![Grant {
            bot: other + 1,
            send: true,
            react: false,
            read: false,
        }];
        assert_eq!(edit(2, unknown).await.err(), Some(Fault::Invalid), "grant");

        for (name, identity) in [("HOME", "11"), ("Work", "10")] {
            let twin = insert(pool, device, discord(name, other), token("two"), identity);
            assert_eq!(twin.await.err(), Some(Fault::Conflict), "{name}");
        }

        assert_eq!(
            remove(pool, device, &first.id, 1).await,
            Err(Fault::Conflict)
        );
        assert_eq!(remove(pool, device, &first.id, 2).await, Ok(()));
        assert!(list(pool).await.expect("list").is_empty());
        assert_eq!(secrets(&second).err(), Some(Fault::Unavailable), "deleted");
        database.drop().await;
    }

    #[tokio::test]
    async fn only_new_secrets_replace_a_sponsor_and_only_a_revoked_one() {
        let database = Database::create().await;
        let pool = &database.pool;
        let (sponsor, other) = (database.pair().await, database.pair().await);
        let owner = bot(pool, sponsor).await;
        let home = || discord("Home", owner);
        let first = insert(pool, sponsor, home(), token("one"), "10")
            .await
            .expect("add");

        let second = change(pool, other, first.clone(), home(), Some(&token("two")))
            .await
            .expect("new secrets");
        assert_eq!(second.sponsor, sponsor, "still paired");
        assert_eq!(secrets(&second).expect("open").token, "two");
        assert_eq!(secrets(&first).err(), Some(Fault::Unavailable), "replaced");

        sqlx::query("DELETE FROM croffle.devices WHERE id = $1")
            .bind(sponsor)
            .execute(pool)
            .await
            .expect("revoke the sponsor");
        assert_eq!(current(pool, &second).await, Err(Fault::Forbidden));
        let third = change(pool, other, second, home(), None)
            .await
            .expect("change");
        assert_eq!(third.sponsor, sponsor);
        assert_eq!(current(pool, &third).await, Err(Fault::Forbidden));

        // A stale change leaves the stored secrets alone.
        let stale = change(pool, other, first, home(), Some(&token("late"))).await;
        assert_eq!(stale.err(), Some(Fault::Conflict));
        assert_eq!(secrets(&third).expect("open").token, "two");

        let fourth = change(pool, other, third, home(), Some(&token("three")))
            .await
            .expect("take over");
        assert_eq!(fourth.sponsor, other);
        assert_eq!(current(pool, &fourth).await, Ok(()));
        database.drop().await;
    }
}
