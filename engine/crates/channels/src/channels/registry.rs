//! The managed connections of bots to Discord, Slack, and webhooks
//! (migration `0042`), apart from the rooms linked by environment variables.
//!
//! A [`Connection`] is one bot of a platform, or one webhook, set up for one
//! croffle bot, its [owner](Config::owner). Who may write to it, where it
//! reads and writes, and what other bots may do with it is its [`Config`];
//! [`policy::Rules`] only choose among messages the lists admit. An empty
//! list admits nothing; only [`all_rooms`](Config::all_rooms) and
//! [`all_users`](Config::all_users) open a connection to everything but
//! their own lists of exceptions. [`Config::allows_room`] and
//! [`Config::allows_user`] alone tell which lists count.
//!
//! The provider and the platform bot's identity never change; another
//! platform bot is a new connection. The owner may change, except of an
//! outgoing webhook, and the secrets and grants stay as they are. On Discord
//! and Slack, only the owner may read retained messages; grants continue to
//! control other bots' send, react, and history permissions. The rules stay
//! as they are set, also whose answers use notes: with
//! [`memory`](policy::Rules::memory) those are the new owner's own MEMORY.
//! Only [`platform_history`](policy::Rules::platform_history) goes off in
//! every rule. The same transaction releases the followed conversations,
//! deletes the quotable messages, and drops the waiting ones. What recognizes
//! a message delivered again stays, and so do the previous owner's
//! conversations with their events, under that bot.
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

use crate::db::PgPool;
use croffle_proto::v1;
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use sqlx::{PgExecutor, Postgres, Transaction};
use zeroize::Zeroize;

use super::{discord, policy, slack, webhook};
use crate::mcp::oauth::store::{Stored, Vault};
use crate::secrets::{CHANNEL_DIR as DIR, CHANNEL_DOMAIN};
use crate::settings::{self, mcp_name as checked_name, same_mcp_name as same_name};
use crate::{Fault, events, guard, mcp};

/// Text of the event every change appends.
const KEY: &str = "channel_connections";
/// Advisory lock key of the registry's writers.
const LOCK: i64 = i64::from_be_bytes(*b"crofchan");
const MAX_CONNECTIONS: usize = 32;
/// Most IDs in one list, and most rooms with rules of their own.
const MAX_IDS: usize = 128;
const MAX_INSTRUCTIONS_BYTES: usize = 8 * 1024;
/// Largest configuration as JSON, in bytes; the table allows for the spaces
/// `jsonb` adds.
const MAX_CONFIG_BYTES: usize = 64 * 1024;
/// Longest token, signing secret, or webhook URL, in bytes.
const MAX_SECRET_BYTES: usize = 4096;
const MAX_IDENTITY_BYTES: usize = 64;
/// Highest limit of answers a connection can be set to, in all or to one
/// user.
const MAX_RATE: u32 = 1000;
/// Longest time such a limit can count over, in minutes: a day.
const MAX_RATE_MINUTES: u32 = 24 * 60;

/// One stored connection. Serializes without internals.
#[derive(Clone, Serialize)]
pub struct Connection {
    /// 32 lowercase hex digits. A member's incoming webhook ID starts
    /// with a public workspace route; only its HMAC authenticates a delivery.
    pub id: String,
    /// Raised by every change.
    pub revision: i64,
    /// The device the connection acts for.
    pub sponsor: i64,
    /// The bot's user ID at the platform; empty for webhooks.
    pub identity: String,
    pub config: Config,
    /// Names the sealed secrets: 64 random lowercase hex digits, new with
    /// every change of them.
    #[serde(skip)]
    pub generation: String,
}

/// What a user sets up for a connection. Omitted fields take their default,
/// which allows nothing.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Unique per provider, without regard to case.
    pub name: String,
    /// `discord`, `slack`, `incoming`, or `outgoing`; never changes.
    pub provider: String,
    /// The bot that answers; never changes for `outgoing`.
    pub owner: i64,
    pub enabled: bool,
    /// Take messages from and send to every channel the platform bot can
    /// reach except `blocked_rooms`, instead of `rooms` only.
    pub all_rooms: bool,
    /// Let everyone write to the bot except `blocked_users` and
    /// `blocked_roles`, instead of `users` and `roles` only.
    pub all_users: bool,
    /// Channel IDs messages are taken from and sent to. Direct messages
    /// need no room, only [`policy::Rules::dm`]. This list and the next two
    /// are kept, but admit nobody, while their switch above is on.
    pub rooms: Vec<String>,
    /// User IDs that may write to the bot. On Slack also the IDs of apps
    /// (`B…`), whose messages the rules can let in.
    pub users: Vec<String>,
    /// Discord roles whose members may, too.
    pub roles: Vec<String>,
    /// The exceptions, of the same kinds of IDs. They are kept, but bar
    /// nobody, while their switch above is off.
    pub blocked_rooms: Vec<String>,
    pub blocked_users: Vec<String>,
    /// Discord does not tell the roles of who writes a direct message; only
    /// `blocked_users` bars someone there.
    pub blocked_roles: Vec<String>,
    /// What bots may do on their own; without a grant, nothing, also for
    /// the owner. [`open_answer_defaults`] gives the owner of a new
    /// connection its own.
    pub grants: Vec<Grant>,
    /// Fine-grained channel platform permissions, scoped to each bot.
    #[serde(
        default,
        deserialize_with = "permissions",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub permissions: BTreeMap<i64, BTreeMap<String, bool>>,
    pub rules: policy::Rules,
    /// Rules of single rooms, by room ID, in place of `rules`.
    pub overrides: BTreeMap<String, policy::Rules>,
    /// The user's instructions for events of an incoming webhook.
    pub instructions: String,
    /// Most messages taken in any `rate_minutes` minutes; 0 sets no limit.
    pub rate: u32,
    pub rate_minutes: u32,
    /// Most messages taken from one user in any `user_rate_minutes` minutes;
    /// 0 sets no limit.
    pub user_rate: u32,
    pub user_rate_minutes: u32,
}

/// What one bot may do with a connection.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub bot: i64,
    #[serde(default)]
    pub send: bool,
    #[serde(default)]
    pub react: bool,
    /// Read older messages of the allowed channels from the platform, also
    /// ones from before the connection; never direct messages. Apart from
    /// [`policy::Rules::platform_history`]. Discord and Slack only.
    #[serde(default)]
    pub history: bool,
}

/// The credentials of a connection. Serialize them only into the vault.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Secrets {
    /// The bot token, the signing secret of an incoming webhook, or the URL
    /// of an outgoing one.
    pub token: String,
    /// Slack's app-level token; empty for every other provider.
    #[serde(default)]
    pub app_token: String,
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
            all_rooms: false,
            all_users: false,
            rooms: Vec::new(),
            users: Vec::new(),
            roles: Vec::new(),
            blocked_rooms: Vec::new(),
            blocked_users: Vec::new(),
            blocked_roles: Vec::new(),
            grants: Vec::new(),
            permissions: BTreeMap::new(),
            rules: policy::Rules::default(),
            overrides: BTreeMap::new(),
            instructions: String::new(),
            rate: 0,
            rate_minutes: 1,
            user_rate: 0,
            user_rate_minutes: 1,
        }
    }
}

impl Config {
    /// Whether `bot` has an explicit channel permission for `node`.
    /// The most specific matching rule wins; an explicit false is meaningful.
    pub fn permits(&self, bot: i64, node: &str) -> bool {
        let rules = self.permissions.get(&bot);
        if let Some(value) = rules.and_then(|rules| rules.get(node)) {
            return *value;
        }

        let mut best: Option<(&str, bool)> = None;
        for (key, value) in rules.into_iter().flatten() {
            if key == "*" {
                best = Some((key, *value));
            } else if let Some(prefix) = key.strip_suffix(".*")
                && node.starts_with(prefix)
                && node.as_bytes().get(prefix.len()) == Some(&b'.')
                && best.is_none_or(|(current, _)| current == "*" || current.len() < prefix.len())
            {
                best = Some((key, *value));
            }
        }
        if let Some((_, value)) = best {
            return value;
        }

        let grant = self.grants.iter().find(|grant| grant.bot == bot);
        match node {
            "files.source.node"
            | "files.source.image"
            | "files.source.url"
            | "files.source.inline" => true,
            "files.upload" | "messages.rich" => {
                bot == self.owner || grant.is_some_and(|grant| grant.send)
            }
            "files.read" | "messages.link" | "channels.info" => {
                bot == self.owner || grant.is_some_and(|grant| grant.history)
            }
            _ => bot == self.owner,
        }
    }

    /// Whether the user configured any permission for `bot`.
    pub fn has_permissions(&self, bot: i64) -> bool {
        self.permissions
            .get(&bot)
            .is_some_and(|rules| !rules.is_empty())
    }

    /// The rules for messages of `room`.
    pub fn rules_for(&self, room: &str) -> &policy::Rules {
        self.overrides.get(room).unwrap_or(&self.rules)
    }

    /// Whether messages may be taken from and sent to the channel `room`,
    /// the parent of a thread. On Discord the ID of a thread or a direct
    /// message looks the same as a channel's: with `all_rooms`, a caller
    /// whose ID the platform did not report as a server channel has to look
    /// it up first.
    pub fn allows_room(&self, room: &str) -> bool {
        let listed = |rooms: &[String]| rooms.iter().any(|id| id == room);
        if self.all_rooms {
            room_id(&self.provider, room) && !listed(&self.blocked_rooms)
        } else {
            listed(&self.rooms)
        }
    }

    /// Whether `sender`, who has `roles` on Discord, may write to the bot in
    /// an allowed room or, with `dm`, directly. Whether direct messages and
    /// messages of other bots are taken at all is up to the rules.
    pub(crate) fn allows_user(&self, sender: &str, roles: &[String], dm: bool) -> bool {
        let named = |users: &[String], listed: &[String]| {
            users.iter().any(|id| id == sender)
                || (self.provider == "discord"
                    && !dm
                    && roles.iter().any(|role| listed.contains(role)))
        };
        if self.all_users {
            user_id(&self.provider, sender) && !named(&self.blocked_users, &self.blocked_roles)
        } else {
            named(&self.users, &self.roles)
        }
    }

    /// The configuration as it is stored, with its name trimmed; `Invalid`
    /// when it does not fit its provider. Whether its bots exist is checked
    /// in the transaction that stores it.
    fn checked(mut self) -> Result<Self, Fault> {
        self.name = checked_name(&self.name)?.to_owned();
        let provider = self.provider.as_str();
        // Webhooks have no rooms, users, or roles.
        let access_ok = match provider {
            "discord" | "slack" => true,
            "incoming" | "outgoing" => !self.all_rooms && !self.all_users && self.user_rate == 0,
            _ => false,
        };
        let history_ok = matches!(provider, "discord" | "slack")
            || !self.grants.iter().any(|grant| grant.history);
        let permissions_ok = matches!(provider, "discord" | "slack") || self.permissions.is_empty();
        let role = |id: &str| provider == "discord" && snowflake(id);
        let instructions_ok = self.instructions.len() <= MAX_INSTRUCTIONS_BYTES
            && !self
                .instructions
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'));
        if !access_ok
            || !history_ok
            || !permissions_ok
            || self.permissions.len() > MAX_IDS
            || self.permissions.iter().any(|(bot, rules)| {
                *bot <= 0 || rules.len() > MAX_IDS || !rules.keys().all(|key| permission_key(key))
            })
            || ![&self.rooms, &self.blocked_rooms]
                .into_iter()
                .all(|list| ids(list, |id| room_id(provider, id)))
            || ![&self.users, &self.blocked_users]
                .into_iter()
                .all(|list| ids(list, |id| user_id(provider, id)))
            || ![&self.roles, &self.blocked_roles]
                .into_iter()
                .all(|list| ids(list, role))
            || self.overrides.len() > MAX_IDS
            || !self.overrides.keys().all(|id| self.allows_room(id))
            || self.rate.max(self.user_rate) > MAX_RATE
            || ![self.rate_minutes, self.user_rate_minutes]
                .iter()
                .all(|minutes| (1..=MAX_RATE_MINUTES).contains(minutes))
            || !instructions_ok
        {
            return Err(Fault::Invalid);
        }
        guard::check(&self.instructions)?;
        for rules in std::iter::once(&self.rules).chain(self.overrides.values()) {
            rules.validate(provider)?;
            if !ids(&rules.memory_users, |id| person_id(provider, id)) {
                return Err(Fault::Invalid);
            }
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

/// Fill only the absent base rules and grants of a new Slack or Discord
/// connection; without `grants`, its owner may send, react, and read platform
/// history. An invalid config, rules, or owner is left for normal validation
/// to reject; room overrides and every explicit choice, also no grants at
/// all, stay untouched.
pub fn open_answer_defaults(config: &mut serde_json::Value) {
    let Some(object) = config.as_object_mut() else {
        return;
    };
    let Some(provider) = object.get("provider").and_then(serde_json::Value::as_str) else {
        return;
    };
    if provider != "discord" && provider != "slack" {
        return;
    }

    if !object.contains_key("grants")
        && let Some(owner) = object
            .get("owner")
            .and_then(serde_json::Value::as_i64)
            .filter(|owner| *owner > 0)
    {
        let grants = serde_json::json!([
            { "bot": owner, "send": true, "react": true, "history": true },
        ]);
        object.insert("grants".to_owned(), grants);
    }
    if !object.contains_key("rules") {
        object.insert("rules".to_owned(), serde_json::json!({}));
    }
    let Some(serde_json::Value::Object(rules)) = object.get_mut("rules") else {
        return;
    };
    let memory_in_rooms = rules.get("memory_in_rooms").is_some()
        || matches!(
            rules
                .get("memory_scope")
                .and_then(serde_json::Value::as_str),
            Some("selected")
        );
    for (key, value) in [
        ("memory", serde_json::Value::Bool(true)),
        ("user_profile", serde_json::Value::Bool(true)),
        ("memory_scope", serde_json::Value::String("all".to_owned())),
        ("context", serde_json::json!(40)),
        ("retention", serde_json::json!(2_592_000)),
        ("read_bots", serde_json::Value::Bool(true)),
        ("read_webhooks", serde_json::Value::Bool(true)),
        ("read_edits", serde_json::Value::Bool(true)),
        ("live_updates", serde_json::Value::Bool(true)),
        ("platform_history", serde_json::Value::Bool(true)),
        ("app_tools", serde_json::Value::Bool(true)),
    ] {
        rules.entry(key).or_insert(value);
    }
    if !memory_in_rooms {
        rules
            .entry("memory_in_rooms")
            .or_insert(serde_json::Value::Bool(true));
    }
}

/// Whether secrets can be stored and read: the engine's keys are set up and
/// the AI home is usable.
pub fn enabled() -> bool {
    super::mocked() || crate::secrets::key(CHANNEL_DOMAIN).is_some()
}

/// Every connection, in creation order.
pub async fn list(pool: &PgPool) -> Result<Vec<Connection>, Fault> {
    rows(pool).await
}

/// The connection `id`; `Invalid` when there is none.
pub async fn get(pool: &PgPool, id: &str) -> Result<Connection, Fault> {
    find(pool, id).await?.ok_or(Fault::Invalid)
}

/// The secrets of `connection`; `Unavailable` whenever they cannot be read,
/// also once they were replaced.
pub fn secrets(pool: &PgPool, connection: &Connection) -> Result<Secrets, Fault> {
    open(&vault(pool)?, connection)
}

/// Confirms, right before something passes through `connection`, that its
/// policy, sponsor and credentials still match (`Conflict`), it is enabled,
/// and its sponsor is active (`Forbidden`). Cosmetic connection names and
/// identical re-saves do not invalidate an answer already being written.
/// Every policy field, including owner, access and tool grants, still pins.
pub async fn current(db: impl PgExecutor<'_>, connection: &Connection) -> Result<(), Fault> {
    let (revision, sponsor, generation, Json(config), usable): (
        i64,
        i64,
        String,
        Json<serde_json::Value>,
        bool,
    ) = sqlx::query_as(
        "SELECT c.revision, c.sponsor, \
                 CASE WHEN c.revision = $2 THEN '' ELSE c.generation END, \
                 CASE WHEN c.revision = $2 THEN '{}'::jsonb ELSE c.config - 'name' END, \
                 (c.config -> 'enabled') = 'true'::jsonb AND EXISTS ( \
                     SELECT 1 FROM croffle.devices d WHERE d.id = c.sponsor AND d.kind <> 'node') \
             FROM croffle.channel_connections c WHERE c.id = $1",
    )
    .bind(&connection.id)
    .bind(connection.revision)
    .fetch_optional(db)
    .await?
    .ok_or(Fault::Conflict)?;
    if revision != connection.revision {
        if revision < connection.revision
            || sponsor != connection.sponsor
            || generation != connection.generation
        {
            return Err(Fault::Conflict);
        }
        let mut expected = serde_json::to_value(&connection.config).map_err(|_| Fault::Invalid)?;
        expected
            .as_object_mut()
            .ok_or(Fault::Invalid)?
            .remove("name");
        if config != expected {
            return Err(Fault::Conflict);
        }
    }
    if usable {
        Ok(())
    } else {
        Err(Fault::Forbidden)
    }
}

/// A transaction that holds off every change and the removal of `connection`
/// until it ends, to record something under it. Fails as [`current`] does.
pub async fn pin(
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
/// connection keeps its own. For what another owner changes, see the module.
/// `Conflict` when the connection was changed or removed meanwhile, for
/// another provider or platform bot than it has, for another owner of an
/// outgoing webhook, and for a name or platform bot another connection of
/// the provider has. `Limited` past [`MAX_CONNECTIONS`]; `Unavailable` for
/// new secrets that cannot be sealed.
pub async fn save(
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
pub async fn remove(pool: &PgPool, device: i64, id: &str, revision: i64) -> Result<(), Fault> {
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
    let vault = vault(pool)?;
    let id = if config.provider == "incoming" {
        let bytes = crate::auth::Auth::new(pool.clone()).credential().await?;
        hex::encode(&bytes[..16])
    } else {
        random::<16>()?
    };
    let connection = Connection {
        id,
        revision: 1,
        sponsor: device,
        identity,
        config,
        generation: random::<32>()?,
    };
    seal(&vault, &connection, secrets)?;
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
    seal(&vault(pool)?, &next, secrets)?;
    let changed = update_row(pool, device, &mut next, true).await;
    // Whichever of the two no connection names.
    tidy(pool, &[&replaced, &next.generation]).await;
    changed.map(|()| next)
}

/// Replaces the revision before `next` by it, without the messages recorded
/// for a previous owner. With `resealed` secrets, `device` takes over from a
/// sponsor that is no longer active.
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
            rules.platform_history = false;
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
    let permission_bots = config.permissions.keys().copied().collect();
    for bots in [granted, permission_bots, vec![config.owner]] {
        mcp::bots(tx, Some(bots)).await?;
    }
    Ok(())
}

fn permissions<'de, D>(deserializer: D) -> Result<BTreeMap<i64, BTreeMap<String, bool>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let entries = BTreeMap::<String, BTreeMap<String, bool>>::deserialize(deserializer)?;
    if entries.len() > MAX_IDS
        || entries
            .values()
            .any(|rules| rules.len() > MAX_IDS || !rules.keys().all(|key| permission_key(key)))
    {
        return Err(serde::de::Error::custom("invalid channel permissions"));
    }
    entries
        .into_iter()
        .map(|(id, rules)| {
            let bot = id
                .parse::<i64>()
                .ok()
                .filter(|bot| *bot > 0 && bot.to_string() == id)
                .ok_or_else(|| serde::de::Error::custom("invalid permission bot ID"))?;
            Ok((bot, rules))
        })
        .collect()
}

/// Strict lowercase dotted permission names. A `*` is allowed alone or
/// only as the final segment, and only as `.*`; segments use lowercase
/// ASCII letters, digits, and underscores.
fn permission_key(key: &str) -> bool {
    if key == "*" {
        return true;
    }
    let Some(name) = key.strip_suffix(".*") else {
        return permission_name(key);
    };
    !name.is_empty() && permission_name(name)
}

fn permission_name(name: &str) -> bool {
    let mut segments = name.split('.');
    let Some(first) = segments.next() else {
        return false;
    };
    std::iter::once(first).chain(segments).all(|segment| {
        !segment.is_empty()
            && segment
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    })
}

pub async fn lock(tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(LOCK)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Remove a retiring bot's grants under the registry lock. The caller has
/// ruled out channel ownership and announces any change before commit.
pub async fn remove_bot(tx: &mut Transaction<'_, Postgres>, bot: i64) -> Result<bool, Fault> {
    let mut changed = false;
    for mut connection in rows(&mut **tx).await? {
        let config = &mut connection.config;
        let count = config.grants.len();
        config.grants.retain(|grant| grant.bot != bot);
        if config.permissions.remove(&bot).is_none() && count == config.grants.len() {
            continue;
        }
        sqlx::query(
            "UPDATE croffle.channel_connections \
             SET revision = revision + 1, config = $2, updated_at = now() WHERE id = $1",
        )
        .bind(connection.id)
        .bind(Json(config))
        .execute(&mut **tx)
        .await?;
        changed = true;
    }
    Ok(changed)
}

/// A transaction holding the registry lock, for the active `device`. End it
/// with [`commit`].
async fn begin(pool: &PgPool, device: i64) -> Result<Transaction<'static, Postgres>, Fault> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    mcp::oauth::active(&mut tx, device).await?;
    Ok(tx)
}

/// Commits a change with its event. It has to have raised the revision of
/// the connection it is about.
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
fn vault(pool: &PgPool) -> Result<Vault, Fault> {
    #[cfg(any(test, feature = "testing"))]
    if super::mocked() {
        return test_vault(pool);
    }
    Vault::for_pool(pool, DIR, CHANNEL_DOMAIN)
}

/// Unit tests cannot set the environment: theirs is in a temporary directory
/// of the process, under a fixed key.
#[cfg(any(test, feature = "testing"))]
fn test_vault(pool: &PgPool) -> Result<Vault, Fault> {
    static HOME: std::sync::LazyLock<std::path::PathBuf> =
        std::sync::LazyLock::new(|| tempfile::tempdir().expect("temp dir").keep().join("ai"));
    let key = [0x5a; 32];
    if let Some(id) = crate::accounts::member_id(pool) {
        let root = crate::secrets::derive(&key, id.as_bytes())?;
        return Vault::new(
            &root,
            crate::home::member_home(&HOME, &id)?,
            DIR,
            CHANNEL_DOMAIN,
        );
    }
    Vault::new(&key, HOME.clone(), DIR, CHANNEL_DOMAIN)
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
    let Ok(vault) = vault(pool) else {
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

/// At most [`MAX_IDS`] distinct IDs that are `valid`.
fn ids(ids: &[String], valid: impl Fn(&str) -> bool) -> bool {
    ids.len() <= MAX_IDS
        && ids.iter().all(|id| valid(id))
        && ids.iter().collect::<HashSet<_>>().len() == ids.len()
}

/// Whether `id` has the shape of a channel ID of `provider`; on Slack never
/// that of a direct message.
fn room_id(provider: &str, id: &str) -> bool {
    match provider {
        "discord" => snowflake(id),
        "slack" => slack_id(id, b"CG"),
        _ => false,
    }
}

/// Whether `id` has the shape of the ID of who writes at `provider`: a
/// person, or a bot or app.
pub fn user_id(provider: &str, id: &str) -> bool {
    person_id(provider, id) || (provider == "slack" && slack_id(id, b"B"))
}

/// Whether `id` has the shape of a person's user ID at `provider`.
pub(super) fn person_id(provider: &str, id: &str) -> bool {
    match provider {
        "discord" => snowflake(id),
        "slack" => slack_id(id, b"UW"),
        _ => false,
    }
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
#[cfg(any(test, feature = "testing"))]
pub async fn insert(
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
    use croffle_engine_core::testing::Database;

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
    fn open_answer_defaults_preserve_opt_outs_scopes_and_invalid_shapes() {
        let mut value = json!({
            "provider": "slack",
            "rules": {
                "memory": false, "context": 0, "app_tools": false,
                "memory_scope": "selected", "memory_users": ["U12345678"]
            },
            "overrides": {"C12345678": {"memory": false}}
        });
        open_answer_defaults(&mut value);
        let rules = value["rules"].as_object().expect("rules remain an object");
        assert_eq!(rules["memory"], false);
        assert_eq!(rules["context"], 0);
        assert_eq!(rules["app_tools"], false);
        assert!(rules.get("memory_in_rooms").is_none());
        assert_eq!(rules["read_webhooks"], true);
        assert_eq!(rules["memory_scope"], "selected");
        assert_eq!(value["overrides"]["C12345678"]["memory"], false);

        let mut webhook = json!({"provider": "incoming"});
        open_answer_defaults(&mut webhook);
        assert!(webhook.get("rules").is_none());

        let mut malformed = json!({"provider": "discord", "rules": []});
        let original = malformed.clone();
        open_answer_defaults(&mut malformed);
        assert_eq!(malformed, original);
    }

    #[test]
    fn a_new_chat_connection_grants_its_owner_unless_grants_are_named() {
        let opened = |mut value: serde_json::Value| {
            open_answer_defaults(&mut value);
            value.get("grants").cloned()
        };
        for provider in ["discord", "slack"] {
            assert_eq!(
                opened(json!({ "provider": provider, "owner": 3 })),
                Some(json!([{ "bot": 3, "send": true, "react": true, "history": true }])),
                "{provider}"
            );
        }
        for grants in [json!([]), json!([{ "bot": 4, "send": true }]), json!(null)] {
            let named = json!({ "provider": "slack", "owner": 3, "grants": grants });
            assert_eq!(opened(named), Some(grants));
        }
        for closed in [
            json!({ "provider": "incoming", "owner": 3 }),
            json!({ "provider": "outgoing", "owner": 3 }),
            json!({ "provider": "discord" }),
            json!({ "provider": "discord", "owner": 0 }),
            json!({ "provider": "discord", "owner": "3" }),
        ] {
            assert_eq!(opened(closed.clone()), None, "{closed}");
        }
    }

    #[test]
    fn permissions_are_specific_and_api_obeys_the_same_globs() {
        let config = config(json!({
            "name": "Home", "provider": "discord", "owner": 1,
            "permissions": {
                "2": {
                    "*": true,
                    "messages.*": false,
                    "messages.rich": true,
                    "api.*": false,
                    "messages.edit": true
                },
                "4": {"*": true}
            }
        }));
        assert!(config.permits(2, "files.upload"));
        assert!(!config.permits(2, "messages.delete"));
        assert!(config.permits(2, "messages.rich"));
        assert!(config.permits(2, "messages.edit"));
        assert!(!config.permits(2, "api.get"));
        assert!(!config.permits(2, "api.get.messages.history"));
        assert!(!config.permits(3, "files.upload"));
        assert!(config.has_permissions(2));
        assert!(!config.has_permissions(3));
        assert!(config.permits(4, "api.get.guilds.id.roles"));

        for bad in [
            json!({"name":"Home","provider":"discord","permissions":{"0":{"*":true}}}),
            json!({"name":"Home","provider":"discord","permissions":{"01":{"*":true}}}),
            json!({"name":"Home","provider":"discord","permissions":{"2":{"messages..edit":true}}}),
            json!({"name":"Home","provider":"discord","permissions":{"2":{"messages.*.edit":true}}}),
        ] {
            assert!(serde_json::from_value::<Config>(bad).is_err());
        }
        let webhook_config = self::config(json!({
            "name": "Hook", "provider": "incoming", "permissions": {"2": {"*": true}}
        }));
        assert_eq!(webhook_config.checked().err(), Some(Fault::Invalid));
    }

    #[test]
    fn permission_defaults_inherit_grants() {
        let mut config = discord("Home", 1);
        config.grants.push(Grant {
            bot: 2,
            send: true,
            react: false,
            history: false,
        });
        config.grants.push(Grant {
            bot: 3,
            send: false,
            react: false,
            history: true,
        });
        assert!(config.permits(1, "files.upload"));
        assert!(config.permits(1, "files.read"));
        assert!(config.permits(1, "messages.edit"));
        assert!(config.permits(1, "api.get"));
        assert!(config.permits(2, "files.upload"));
        assert!(config.permits(2, "messages.rich"));
        assert!(!config.permits(2, "files.read"));
        assert!(config.permits(3, "files.read"));
        assert!(config.permits(3, "messages.link"));
        assert!(config.permits(3, "channels.info"));
        assert!(!config.permits(3, "messages.edit"));
        assert!(!config.permits(3, "api.get"));
        assert!(config.permits(3, "files.source.node"));
    }

    #[test]
    fn permissions_round_trip_with_canonical_positive_bot_ids() {
        let config = config(json!({
            "name": "Home", "provider": "discord",
            "permissions": {"42": {"files.upload": true}}
        }));
        let value = serde_json::to_value(&config).expect("serialize");
        assert_eq!(value["permissions"]["42"]["files.upload"], true);
        assert_eq!(
            serde_json::from_value::<Config>(value)
                .expect("deserialize")
                .permissions,
            config.permissions
        );
    }

    #[test]
    fn omitted_settings_allow_nothing_and_unknown_ones_are_refused() {
        let config = config(json!({ "name": " Home ", "provider": "discord" }));
        assert!(!config.enabled && !config.all_rooms && !config.all_users);
        assert!(config.rooms.is_empty() && config.users.is_empty() && config.grants.is_empty());
        assert_eq!((config.rate, config.user_rate), (0, 0), "no limit");
        assert!(!config.allows_room(ROOM) && !config.allows_user("7", &[], false));
        assert_eq!(config.checked().expect("valid").name, "Home");

        let grant: Grant = serde_json::from_value(json!({ "bot": 1 })).expect("a grant");
        assert!(!grant.send && !grant.react && !grant.history);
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
    fn limits_stored_without_their_minutes_count_over_one() {
        let config = config(json!({
            "name": "Home", "provider": "discord", "rate": 20, "user_rate": 5,
        }));
        let config = config.checked().expect("valid");
        assert_eq!((config.rate, config.rate_minutes), (20, 1));
        assert_eq!((config.user_rate, config.user_rate_minutes), (5, 1));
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
        assert!(valid(
            "discord",
            json!({
                "all_rooms": true, "all_users": true,
                "blocked_rooms": [ROOM], "blocked_users": ["7"], "blocked_roles": ["8"],
                "rules": { "memory_scope": "selected", "memory_users": ["9"] },
            })
        ));
        assert!(valid(
            "slack",
            json!({ "users": ["B0TESTAPP"], "blocked_users": ["B0TESTAPP"] })
        ));
        assert!(valid("incoming", json!({ "instructions": "Sum it up.\n" })));
        for (count, minutes) in [("rate", "rate_minutes"), ("user_rate", "user_rate_minutes")] {
            for (most, over, expected) in [
                (0, 1, true),
                (0, 1440, true),
                (1000, 1440, true),
                (1001, 1, false),
                (1, 0, false),
                (1, 1441, false),
                // Kept while there is no limit, so checked as well.
                (0, 0, false),
                (0, 1441, false),
            ] {
                let limit = json!({ count: most, minutes: over });
                assert_eq!(valid("discord", limit.clone()), expected, "{limit}");
            }
        }
        assert!(valid(
            "incoming",
            json!({ "rate": 1000, "rate_minutes": 60 })
        ));
        let history = json!({ "grants": [{ "bot": 1, "history": true }] });
        for (provider, expected) in [
            ("discord", true),
            ("slack", true),
            ("incoming", false),
            ("outgoing", false),
        ] {
            assert_eq!(valid(provider, history.clone()), expected, "{provider}");
        }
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
            // Exceptions are checked also while they do not count.
            ("discord", json!({ "blocked_rooms": ["all"] })),
            ("discord", json!({ "blocked_users": ["*"] })),
            ("discord", json!({ "blocked_roles": ["8", "8"] })),
            ("slack", json!({ "blocked_rooms": ["D0TESTROOM"] })),
            ("slack", json!({ "blocked_roles": ["8"] })),
            ("incoming", json!({ "all_users": true })),
            ("outgoing", json!({ "all_rooms": true })),
            ("incoming", json!({ "user_rate": 1 })),
            (
                "slack",
                json!({ "rules": { "memory_scope": "selected", "memory_users": ["B0TESTAPP"] } }),
            ),
            (
                "discord",
                json!({
                    "rooms": [ROOM],
                    "overrides": {
                        ROOM: { "memory_scope": "selected", "memory_users": ["everyone"] },
                    },
                }),
            ),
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
            config.clone().checked().err(),
            Some(Fault::Invalid),
            "not in `rooms`"
        );
        config.all_rooms = true;
        assert!(config.clone().checked().is_ok(), "every room is reached");
        config.blocked_rooms.push(OTHER_ROOM.to_owned());
        assert_eq!(config.checked().err(), Some(Fault::Invalid), "blocked");
    }

    #[test]
    fn only_the_lists_of_the_chosen_access_count() {
        let mut config = config(json!({
            "name": "Home", "provider": "discord",
            "rooms": [ROOM], "users": ["7"], "roles": ["70"],
            "blocked_rooms": [ROOM], "blocked_users": ["7"], "blocked_roles": ["70"],
        }));
        let role = ["70".to_owned()];
        assert!(config.allows_room(ROOM) && !config.allows_room(OTHER_ROOM));
        assert!(config.allows_user("7", &[], false) && config.allows_user("7", &[], true));
        assert!(config.allows_user("8", &role, false));
        assert!(!config.allows_user("8", &role, true), "a role in a DM");
        assert!(!config.allows_user("8", &[], false));

        config.all_rooms = true;
        assert!(!config.allows_room(ROOM) && config.allows_room(OTHER_ROOM));
        assert!(!config.allows_user("8", &[], false), "rooms admit nobody");
        config.all_users = true;
        for dm in [false, true] {
            assert!(!config.allows_user("7", &[], dm));
            assert!(config.allows_user("8", &[], dm));
        }
        assert!(!config.allows_user("8", &role, false), "a blocked role");
        for made_up in ["", "all", "*", "08", "webhook"] {
            assert!(!config.allows_room(made_up), "{made_up:?}");
            assert!(!config.allows_user(made_up, &[], false), "{made_up:?}");
        }
    }

    #[test]
    fn everything_on_slack_is_neither_a_direct_message_nor_a_webhook() {
        let mut config = config(json!({
            "name": "Home", "provider": "slack", "all_rooms": true, "all_users": true,
        }));
        assert!(config.allows_room("C0TESTROOM") && config.allows_room("G0TESTROOM"));
        assert!(!config.allows_room("D0TESTROOM") && !config.allows_room(ROOM));
        assert!(config.allows_user("U0TESTUSER", &[], true));
        assert!(config.allows_user("B0TESTAPP", &[], false));
        config.blocked_users.push("B0TESTAPP".to_owned());
        assert!(!config.allows_user("B0TESTAPP", &[], false));

        config.provider = "incoming".to_owned();
        assert!(!config.allows_room("hook") && !config.allows_user("webhook", &[], false));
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
    async fn another_owner_keeps_the_settings_but_not_the_recorded_messages() {
        const ALL: [i64; 5] = [1, 1, 1, 2, 1];
        let database = Database::create().await;
        let pool = &database.pool;
        let (sponsor, device) = (database.pair().await, database.pair().await);
        let (owner, next) = (bot(pool, sponsor).await, bot(pool, sponsor).await);
        let home = |answering: i64, private: bool| {
            let rules = json!({
                "context": 3, "memory": private, "user_profile": private,
                "platform_history": private,
            });
            config(json!({
                "name": "Home", "provider": "discord", "owner": answering, "enabled": true,
                "rooms": [ROOM, OTHER_ROOM], "users": ["7"], "rules": rules,
                "overrides": { ROOM: rules },
                // Stays with the first owner; the next one is granted nothing.
                "grants": [{
                    "bot": owner, "send": true, "react": false, "history": true,
                }],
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

        // Notes stay on as set; what the request says about the platform's
        // history does not count.
        let second = edit(1, home(next, true)).await.expect("hand over");
        let stored = get(pool, &first.id).await.expect("get");
        let mut expected = home(next, true);
        expected.rules.platform_history = false;
        for rules in expected.overrides.values_mut() {
            rules.platform_history = false;
        }
        let expected = serde_json::to_value(expected).expect("serialize");
        for c in [&second, &stored] {
            assert_eq!(
                (c.revision, c.sponsor, c.identity.as_str()),
                (2, sponsor, "10")
            );
            let config = serde_json::to_value(&c.config).expect("serialize");
            assert_eq!(config, expected);
        }
        assert_eq!(secrets(pool, &stored).expect("kept").token, "one");
        assert_eq!(recorded(pool, &first).await, [0, 0, 0, 2, 1]);
        assert_eq!(recorded(pool, &own).await, ALL, "another connection");
        assert_eq!(current(pool, &first).await, Err(Fault::Conflict));

        // It can be turned on for the new owner, which forgets nothing.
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
        assert!(third.config.rules_for(ROOM).platform_history);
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
            assert_eq!(
                secrets(pool, &stored).expect("kept").token,
                "one",
                "{provider}"
            );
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
        assert_eq!(secrets(pool, &second).expect("kept").token, "one");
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
            history: false,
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
        assert_eq!(
            secrets(pool, &second).err(),
            Some(Fault::Unavailable),
            "deleted"
        );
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
        assert_eq!(secrets(pool, &second).expect("open").token, "two");
        assert_eq!(
            secrets(pool, &first).err(),
            Some(Fault::Unavailable),
            "replaced"
        );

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
        assert_eq!(secrets(pool, &third).expect("open").token, "two");

        let fourth = change(pool, other, third, home(), Some(&token("three")))
            .await
            .expect("take over");
        assert_eq!(fourth.sponsor, other);
        assert_eq!(current(pool, &fourth).await, Ok(()));
        database.drop().await;
    }
}
