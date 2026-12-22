//! The engine's single settings table, `croffle.settings`: one JSON value per
//! key, written only through a fixed registry.
//!
//! | key            | value                                                         | writer                 |
//! |----------------|---------------------------------------------------------------|------------------------|
//! | `telemetry`    | `bool`; absent means the question was never answered         | any active device      |
//! | `ai.default`   | provider name (`"codex"`, `"claude"`), or `null` for none     | any active device¹     |
//! | `bot.<id>.ai`  | [`BotAi`] steps, never none; absent means the bot follows `ai.default` | any active device |
//! | `bot.<id>.approvals` | [`Approvals`]: all seven modes; absent means the bot follows `CROFFLE_APPROVAL_MODE` | any active device |
//! | `ai.helper`    | [`Helper`]: the account and model of helper runs; absent means Automatic | any active device |
//! | `ai.first_sign_in` | `true` once an AI account was first signed in; else absent | the engine only²   |
//! | `channels`     | [`Rooms`]: the sponsoring device and the linked room IDs      | the sponsor itself     |
//! | `mcp`          | [`McpServers`]: the registered MCP servers and their bots     | any active device³     |
//!
//! ¹ No route writes it directly: it is seeded (see [`seed_ai`]) and the
//! engine's first sign-in may switch an untouched seeded `null` on behalf
//! of the device that signed in (see
//! [`login_succeeded`](crate::ai::data::login_succeeded)). It is the only
//! key whose value may be JSON `null`, meaning no provider.
//!
//! ² Inserted once by [`mark_first_sign_in`], like a seed: no device and no
//! event, and never changed or removed afterwards. [`put`] refuses it.
//!
//! ³ Written only by `crate::mcp`, which checks the new endpoint and the
//! bots it names; absent means no server is registered. Its writers
//! serialize on [`lock_mcp`], also when no row exists yet.
//!
//! Unknown keys, values of the wrong shape, oversized values, and values that
//! [`guard::check`] flags as credential-shaped are refused before anything is
//! stored. The table holds plain configuration only: operator secrets
//! (channel tokens, database passwords) and trust-boundary deployment
//! settings (allowed origins, network policy, paths, collector or hosted
//! URLs) stay in the environment and never reach it.
//!
//! Every write through [`put`] runs in the caller's transaction, checks the
//! writing device is active, and appends a `settings_changed` event whose
//! text is the key, so every device sees the change. Callers run
//! [`Events::notify`](crate::events::Events::notify) after commit when
//! [`put`] returned `true`. There is no generic HTTP write path; each
//! setting is written by the module that owns it, which adds its own
//! cross-row checks (for example that AI accounts exist).
//!
//! A bot's approvals are independent of its AI choice: their writes take
//! no lock beyond their own row, and [`approvals`] reads them fresh for
//! every gated action, so a change applies from the next action on, also
//! within a running turn. A stored value that no longer parses fails
//! closed (`Unavailable`), never falling back to a laxer mode.
//!
//! Writers of the AI choices (`ai.default` and `bot.<id>.ai`) serialize on
//! a transaction-scoped lock, taken by [`put`] before it stores one. A
//! decision that depends on several of them takes it first with
//! [`lock_ai`] and then reads them with [`current`]: no value it read
//! changes before its transaction ends.
//!
//! [`seed_ai`] stores the initial `ai.default` of a fresh database without a
//! device and without an event: bootstrapping a value is not a change, so
//! that row's `updated_by` stays `NULL`.

use std::collections::HashSet;

use croffle_proto::{is_effort, is_model, v1};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};

use crate::Fault;
use crate::ai::data::Provider;
use crate::config::ApprovalMode;
use crate::events;
use crate::guard;

/// Event kind appended for every stored change.
pub const EVENT_KIND: &str = "settings_changed";

const MAX_SMALL_BYTES: usize = 64;
/// Most steps in one bot's AI order. An order saved before steps existed
/// (one account per entry, bounded only by the 1 KiB request body) holds at
/// most 269 accounts, so every migrated order stays savable.
pub const MAX_STEPS: usize = 512;
/// Largest stored `bot.<id>.ai`, in bytes: [`MAX_STEPS`] steps of the
/// longest provider, account ID, model, and effort, in Fast mode, fit, also
/// as `jsonb` text, which the table checks against the same bound
/// (migration `0019`).
const MAX_BOT_AI_BYTES: usize = 128 * 1024;
const MAX_ROOMS_BYTES: usize = 2 * 1024;
/// Largest stored `ai.helper`, in bytes: the longest account ID and model
/// fit.
const MAX_HELPER_BYTES: usize = 256;
/// Largest stored `bot.<id>.approvals`, in bytes: seven fields of the
/// longest mode fit with room to spare.
const MAX_APPROVALS_BYTES: usize = 256;
const MAX_ROOM_BYTES: usize = 256;
/// Digits of the largest `i64`.
const MAX_ID_DIGITS: usize = 19;
/// Most registered MCP servers.
pub const MAX_MCP_SERVERS: usize = 32;
/// Most bots one MCP server is assigned to by ID.
pub const MAX_MCP_BOTS: usize = 128;
/// Longest MCP server name, in bytes.
pub const MAX_MCP_NAME_BYTES: usize = 64;
/// Longest MCP server URL, in bytes.
pub const MAX_MCP_URL_BYTES: usize = 1024;
/// Hex digits of an MCP server ID.
pub const MCP_ID_DIGITS: usize = 32;
/// Largest stored `mcp`, in bytes: [`MAX_MCP_SERVERS`] servers with the
/// longest names and URLs, even fully escaped, each assigned to
/// [`MAX_MCP_BOTS`] bots of the longest IDs, fit, also as `jsonb` text,
/// which the table checks against the same bound (migration `0030`).
const MAX_MCP_BYTES: usize = 192 * 1024;
/// Advisory lock key of the AI choice write lock.
const AI_LOCK: i64 = i64::from_be_bytes(*b"crofaich");
/// Advisory lock key of the MCP server write lock.
const MCP_LOCK: i64 = i64::from_be_bytes(*b"crofmcps");
/// Key recording that an AI account was signed in once.
const FIRST_SIGN_IN: &str = "ai.first_sign_in";
/// Key of the engine-wide [`Helper`].
pub const HELPER: &str = "ai.helper";

/// The AI choice of one bot, stored under [`bot_key`]: the steps a turn
/// tries in order, at least one. A bot without an AI account holds the
/// sole unbound step ([`Step::is_unbound`]): its chat gets no AI reply
/// until an account is chosen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotAi {
    pub steps: Vec<Step>,
}

/// One step of a bot's AI order: an account with a model, an effort, and
/// whether to run in Fast mode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// `None` (JSON `null`, never absent) only for the unbound step, which
    /// names no provider, account, model, effort, or Fast mode.
    #[serde(deserialize_with = "required")]
    pub provider: Option<Provider>,
    /// The account, of `provider`; `None` (JSON `null`, never absent) for
    /// every account of `provider` in ID order, or for no account in the
    /// unbound step, allowed only as the sole step.
    #[serde(deserialize_with = "required")]
    pub account_id: Option<i64>,
    /// Empty for the CLI's default model; for every account of an
    /// automatic step.
    pub model: String,
    /// A reasoning effort in the CLI's syntax (see [`is_effort`]); `None`
    /// (absent, never JSON `null`) for the CLI's default. Which levels a
    /// model takes is the CLI's to report and check. Orders saved before
    /// efforts existed have none.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub effort: Option<String>,
    /// Fast mode, only with an explicit model, which the CLI must report
    /// with Fast mode when the step is saved and when it runs; absent when
    /// off, never JSON `null`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub fast: bool,
}

impl Step {
    /// The step of a bot without an AI account: no provider, no account,
    /// the CLI's default model and effort, no Fast mode. It runs nothing.
    pub fn unbound() -> Self {
        Self {
            provider: None,
            account_id: None,
            model: String::new(),
            effort: None,
            fast: false,
        }
    }

    /// Whether this is the unbound step (no provider).
    pub fn is_unbound(&self) -> bool {
        self.provider.is_none()
    }
}

impl BotAi {
    /// Every account of `provider` in ID order with the CLI's default
    /// model, or the unbound step without a provider: the choice of a bot
    /// that follows `ai.default`.
    pub fn automatic(provider: Option<Provider>) -> Self {
        let step = match provider {
            Some(provider) => Step {
                provider: Some(provider),
                ..Step::unbound()
            },
            None => Step::unbound(),
        };
        Self { steps: vec![step] }
    }

    /// Checks the shape: 1 to [`MAX_STEPS`] steps, each with a positive
    /// account ID, a model as [`is_model`] allows, no effort or one as
    /// [`is_effort`] allows, neither looking like a credential, and Fast
    /// mode only with an explicit model; no account with the same model
    /// twice, whatever the efforts and Fast modes; an automatic step only
    /// alone; and the unbound step only alone and exactly as
    /// [`Step::unbound`]. Whether the accounts exist with these providers,
    /// and whether their CLIs have the models and Fast modes, is the
    /// caller's to check. `Invalid` otherwise.
    pub fn validate(&self) -> Result<(), Fault> {
        let automatic = self.steps.iter().any(|step| step.account_id.is_none());
        let mut seen = HashSet::with_capacity(self.steps.len());
        let steps_ok = self.steps.iter().all(|step| {
            let shape_ok = if step.is_unbound() {
                *step == Step::unbound()
            } else {
                step.account_id.is_none_or(|id| id > 0)
                    && is_model(&step.model)
                    && step.effort.as_deref().is_none_or(is_effort)
                    && (!step.fast || !step.model.is_empty())
            };
            shape_ok && seen.insert((step.account_id, step.model.as_str()))
        });
        if self.steps.is_empty()
            || self.steps.len() > MAX_STEPS
            || !steps_ok
            || (automatic && self.steps.len() > 1)
        {
            return Err(Fault::Invalid);
        }
        self.steps.iter().try_for_each(|step| {
            guard::check(&step.model)?;
            step.effort.as_deref().map_or(Ok(()), guard::check)
        })
    }
}

/// The engine-wide helper, stored under [`HELPER`]: the account and model
/// that write chat titles and organize chats (module `ai::assist`). The
/// default is Automatic: no account and no model. A removed account stays
/// named, so its removal never turns a choice into Automatic.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Helper {
    /// `None` (JSON `null`, never absent) for Automatic.
    #[serde(deserialize_with = "required")]
    pub account_id: Option<i64>,
    /// Empty for the CLI's default model, and always for Automatic.
    pub model: String,
}

impl Helper {
    /// Checks the shape: a positive account ID with a model as [`is_model`]
    /// allows that does not look like a credential, or neither. Whether the
    /// account exists is the caller's to check. `Invalid` otherwise.
    pub fn validate(&self) -> Result<(), Fault> {
        let fits = match self.account_id {
            Some(id) => id > 0 && is_model(&self.model),
            None => self.model.is_empty(),
        };
        if !fits {
            return Err(Fault::Invalid);
        }
        guard::check(&self.model)
    }
}

/// The linked chat rooms and the device that sponsors them, stored under
/// `channels`. Every field is required; a room is `null` when unlinked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rooms {
    pub sponsor: i64,
    #[serde(deserialize_with = "required")]
    pub slack: Option<String>,
    #[serde(deserialize_with = "required")]
    pub discord: Option<String>,
    #[serde(deserialize_with = "required")]
    pub telegram: Option<String>,
}

/// How the gated actions of one bot are decided, stored under
/// [`approvals_key`]. Every field is required, each `"auto"` or
/// `"manual"`; nothing else is accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approvals {
    /// Risky `/run`, `/read`, and `/write` node commands.
    pub commands: ApprovalMode,
    /// Every `/computer` and `/browser` action.
    pub computer: ApprovalMode,
    /// Risky `/say` and `/react` channel text.
    pub channels: ApprovalMode,
    /// Agent edits and relinks of the bot's SOUL.
    pub soul: ApprovalMode,
    /// Skill activation.
    pub skills: ApprovalMode,
    /// Creating and upgrading schedules.
    pub schedules: ApprovalMode,
    /// Sending to and delegating to other bots.
    pub bots: ApprovalMode,
}

/// The registered MCP servers, stored under `mcp`, in registration order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpServers {
    pub servers: Vec<McpServer>,
}

/// One registered remote MCP server. Its ID, name, and URL never change;
/// only its bots do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpServer {
    /// [`MCP_ID_DIGITS`] lowercase hex digits, random, never reused.
    pub id: String,
    /// Display name, trimmed, unique without regard to case.
    pub name: String,
    /// The Streamable HTTP endpoint, without credentials.
    pub url: String,
    /// The bots that may use it, in ascending order; `None` (JSON `null`,
    /// never absent) for every bot, including bots created later. Empty
    /// for none.
    #[serde(deserialize_with = "required")]
    pub bot_ids: Option<Vec<i64>>,
}

impl McpServers {
    /// Checks the shape: at most [`MAX_MCP_SERVERS`] servers, each as
    /// [`McpServer::validate`] requires, with distinct IDs and names
    /// distinct as [`same_mcp_name`] compares them. Whether the URLs are
    /// allowed endpoints and the bots exist is the writer's to check.
    /// `Invalid` otherwise.
    pub fn validate(&self) -> Result<(), Fault> {
        if self.servers.len() > MAX_MCP_SERVERS {
            return Err(Fault::Invalid);
        }
        for (index, server) in self.servers.iter().enumerate() {
            server.validate()?;
            let clash = self.servers[..index].iter().any(|earlier| {
                earlier.id == server.id || same_mcp_name(&earlier.name, &server.name)
            });
            if clash {
                return Err(Fault::Invalid);
            }
        }
        Ok(())
    }

    /// The servers `bot` may use, in registration order.
    pub fn assigned(self, bot: i64) -> impl Iterator<Item = McpServer> {
        self.servers.into_iter().filter(move |server| {
            server
                .bot_ids
                .as_ref()
                .is_none_or(|bots| bots.binary_search(&bot).is_ok())
        })
    }
}

impl McpServer {
    /// Checks the shape: an ID of [`MCP_ID_DIGITS`] lowercase hex digits; a
    /// name as [`mcp_name`] leaves it; a URL of 1 to [`MAX_MCP_URL_BYTES`]
    /// bytes without whitespace or control characters; and no bot list, or
    /// at most [`MAX_MCP_BOTS`] positive IDs in strictly ascending order.
    /// `Invalid` otherwise.
    pub fn validate(&self) -> Result<(), Fault> {
        let id_ok = self.id.len() == MCP_ID_DIGITS
            && self
                .id
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        let url_ok = !self.url.is_empty()
            && self.url.len() <= MAX_MCP_URL_BYTES
            && !self
                .url
                .chars()
                .any(|c| c.is_control() || c.is_whitespace());
        let bots_ok = self.bot_ids.as_deref().is_none_or(|bots| {
            bots.len() <= MAX_MCP_BOTS
                && bots.first().is_none_or(|first| *first > 0)
                && bots.windows(2).all(|pair| pair[0] < pair[1])
        });
        if !id_ok || !url_ok || !bots_ok || mcp_name(&self.name)? != self.name {
            return Err(Fault::Invalid);
        }
        Ok(())
    }
}

/// `name` trimmed, when it is 1 to [`MAX_MCP_NAME_BYTES`] bytes without
/// control characters and not credential-shaped; `Invalid` otherwise.
pub fn mcp_name(name: &str) -> Result<&str, Fault> {
    let name = name.trim();
    if name.is_empty() || name.len() > MAX_MCP_NAME_BYTES || name.chars().any(char::is_control) {
        return Err(Fault::Invalid);
    }
    guard::check(name)?;
    Ok(name)
}

/// Whether two MCP server names count as the same: equal without regard
/// to case.
pub fn same_mcp_name(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

impl Approvals {
    /// Every kind of action decided by `mode`: the effective approvals of
    /// a bot without stored ones, under the engine's fallback mode.
    pub fn uniform(mode: ApprovalMode) -> Self {
        Self {
            commands: mode,
            computer: mode,
            channels: mode,
            soul: mode,
            skills: mode,
            schedules: mode,
            bots: mode,
        }
    }
}

/// Makes an `Option` field mandatory: `null` is accepted, absence is not.
fn required<'de, D, T>(de: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(de)
}

/// Makes an `Option` field reject `null`; absence (with `default`) is the
/// only way to leave it out.
fn present<'de, D, T>(de: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(de).map(Some)
}

/// Leaves a `false` flag out when serializing.
#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_false(flag: &bool) -> bool {
    !flag
}

/// Key of bot `bot`'s AI choice.
pub fn bot_key(bot: i64) -> String {
    format!("bot.{bot}.ai")
}

/// Key of bot `bot`'s approvals.
pub fn approvals_key(bot: i64) -> String {
    format!("bot.{bot}.approvals")
}

/// A registered key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Telemetry,
    AiDefault,
    AiHelper,
    FirstSignIn,
    BotAi(i64),
    BotApprovals(i64),
    Channels,
    Mcp,
}

impl Key {
    /// The registered key named `name`, in canonical spelling only.
    fn parse(name: &str) -> Result<Self, Fault> {
        match name {
            "telemetry" => Ok(Self::Telemetry),
            "ai.default" => Ok(Self::AiDefault),
            HELPER => Ok(Self::AiHelper),
            FIRST_SIGN_IN => Ok(Self::FirstSignIn),
            "channels" => Ok(Self::Channels),
            "mcp" => Ok(Self::Mcp),
            _ => {
                let rest = name.strip_prefix("bot.").ok_or(Fault::Invalid)?;
                let key = if let Some(id) = rest.strip_suffix(".ai") {
                    positive_id(id).map(Self::BotAi)
                } else if let Some(id) = rest.strip_suffix(".approvals") {
                    positive_id(id).map(Self::BotApprovals)
                } else {
                    None
                };
                key.ok_or(Fault::Invalid)
            }
        }
    }

    /// Bot the key belongs to, 0 for engine-wide keys.
    fn bot(self) -> i64 {
        match self {
            Self::BotAi(bot) | Self::BotApprovals(bot) => bot,
            _ => 0,
        }
    }

    fn max_bytes(self) -> usize {
        match self {
            Self::Telemetry | Self::AiDefault | Self::FirstSignIn => MAX_SMALL_BYTES,
            Self::AiHelper => MAX_HELPER_BYTES,
            Self::BotAi(_) => MAX_BOT_AI_BYTES,
            Self::BotApprovals(_) => MAX_APPROVALS_BYTES,
            Self::Channels => MAX_ROOMS_BYTES,
            Self::Mcp => MAX_MCP_BYTES,
        }
    }

    /// `value` in canonical form when it fits this key, else `Invalid`.
    fn validate(self, value: &Value) -> Result<Value, Fault> {
        let text = serde_json::to_string(value).map_err(|_| Fault::Invalid)?;
        if text.len() > self.max_bytes() {
            return Err(Fault::Invalid);
        }
        guard::check(&text)?;
        let canonical = match self {
            Self::Telemetry => Value::Bool(value.as_bool().ok_or(Fault::Invalid)?),
            Self::AiDefault => canonical(&typed::<Option<Provider>>(value)?)?,
            Self::AiHelper => {
                let helper: Helper = typed(value)?;
                helper.validate()?;
                canonical(&helper)?
            }
            Self::FirstSignIn if *value == Value::Bool(true) => Value::Bool(true),
            Self::FirstSignIn => return Err(Fault::Invalid),
            Self::BotAi(_) => {
                let ai: BotAi = typed(value)?;
                ai.validate()?;
                canonical(&ai)?
            }
            Self::BotApprovals(_) => canonical(&typed::<Approvals>(value)?)?,
            Self::Channels => {
                let rooms: Rooms = typed(value)?;
                let rooms_ok = [&rooms.slack, &rooms.discord, &rooms.telegram]
                    .into_iter()
                    .flatten()
                    .all(|room| valid_room(room));
                if rooms.sponsor <= 0 || !rooms_ok {
                    return Err(Fault::Invalid);
                }
                canonical(&rooms)?
            }
            Self::Mcp => {
                let servers: McpServers = typed(value)?;
                servers.validate()?;
                canonical(&servers)?
            }
        };
        Ok(canonical)
    }
}

fn typed<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T, Fault> {
    T::deserialize(value).map_err(|_| Fault::Invalid)
}

fn canonical(value: &impl Serialize) -> Result<Value, Fault> {
    serde_json::to_value(value).map_err(|_| Fault::Invalid)
}

/// A positive ID in canonical decimal: no sign, no leading zero.
fn positive_id(text: &str) -> Option<i64> {
    let canonical = !text.is_empty()
        && text.len() <= MAX_ID_DIGITS
        && !text.starts_with('0')
        && text.bytes().all(|byte| byte.is_ascii_digit());
    if !canonical {
        return None;
    }
    text.parse().ok()
}

/// 1 to 256 bytes without control characters. Platform syntax is checked
/// by the channel that uses the room.
fn valid_room(room: &str) -> bool {
    !room.is_empty() && room.len() <= MAX_ROOM_BYTES && !room.chars().any(char::is_control)
}

/// Stores `value` under `key` on behalf of `device` inside `tx` and appends
/// a `settings_changed` event. With `first_only`, an existing value is kept
/// and nothing is appended. Returns whether the value was written; call
/// [`Events::notify`](crate::events::Events::notify) after commit when it
/// was.
///
/// `Invalid` for an unknown key, a value that does not fit it (a
/// `bot.<id>.ai` without steps among them), or a
/// credential-shaped value; `Unauthorized` unless `device` is an active
/// paired device (`Forbidden` for a node). `channels` may be written only
/// by the sponsor it names (`Forbidden` otherwise), and `bot.<id>.ai` and
/// `bot.<id>.approvals` only for an existing bot. `ai.first_sign_in` is
/// the engine's own and `Invalid` here.
pub async fn put(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    key: &str,
    value: &Value,
    first_only: bool,
) -> Result<bool, Fault> {
    let parsed = Key::parse(key)?;
    if parsed == Key::FirstSignIn {
        return Err(Fault::Invalid);
    }
    let value = parsed.validate(value)?;
    if matches!(parsed, Key::AiDefault | Key::BotAi(_)) {
        lock_ai(tx).await?;
    }
    if parsed == Key::Mcp {
        lock_mcp(tx).await?;
    }
    // The share lock holds off a revocation until `tx` ends.
    let node: bool =
        sqlx::query_scalar("SELECT kind = 'node' FROM croffle.devices WHERE id = $1 FOR SHARE")
            .bind(device)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(Fault::Unauthorized)?;
    if node {
        return Err(Fault::Forbidden);
    }
    match parsed {
        Key::Channels if value["sponsor"].as_i64() != Some(device) => {
            return Err(Fault::Forbidden);
        }
        Key::BotAi(bot) | Key::BotApprovals(bot) => {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.bots WHERE id = $1)")
                    .bind(bot)
                    .fetch_one(&mut **tx)
                    .await?;
            if !exists {
                return Err(Fault::Invalid);
            }
        }
        _ => {}
    }
    let sql = if first_only {
        "INSERT INTO croffle.settings (key, value, updated_by) VALUES ($1, $2, $3) \
         ON CONFLICT (key) DO NOTHING"
    } else {
        "INSERT INTO croffle.settings (key, value, updated_by) VALUES ($1, $2, $3) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, \
         updated_by = EXCLUDED.updated_by, updated_at = now()"
    };
    let written = sqlx::query(sql)
        .bind(key)
        .bind(&value)
        .bind(device)
        .execute(&mut **tx)
        .await?
        .rows_affected()
        == 1;
    if written {
        let event = v1::Event {
            kind: EVENT_KIND.to_owned(),
            bot_id: parsed.bot(),
            text: key.to_owned(),
            ..v1::Event::default()
        };
        events::append_in(tx, device, event).await?;
    }
    Ok(written)
}

/// Takes the AI choice lock until `tx` ends. Every [`put`] of `ai.default`
/// or `bot.<id>.ai` takes it first, so once this returns, every earlier
/// write of them has committed and no other transaction writes one before
/// `tx` ends. Lock order: AI account rows (and the `ai.first_sign_in` row
/// of [`mark_first_sign_in`], which no holder of this lock waits for),
/// then this, then the writing device's row, the rows of these keys, and
/// the event log. Under it, read these keys with [`current`]; never lock
/// their rows before it (no [`read_in`] of them).
pub async fn lock_ai(tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(AI_LOCK)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Takes the MCP server write lock until `tx` ends. Every [`put`] of `mcp`
/// takes it first, so a writer that takes it before reading `mcp` with
/// [`current`] changes the value it read, also when no row existed yet:
/// no concurrent registration is lost. Lock order: this, then the writing
/// device's row, the `mcp` row, and the event log.
pub async fn lock_mcp(tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(MCP_LOCK)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Records inside `tx` that an AI account was signed in, unless it was
/// already: no device and no event, like a seed. Returns whether this call
/// stored it, that is whether this is the engine's first sign-in; a
/// concurrent first one holds the row until its transaction ends, and this
/// then stores nothing.
pub async fn mark_first_sign_in(tx: &mut Transaction<'_, Postgres>) -> Result<bool, Fault> {
    let value = Key::FirstSignIn.validate(&Value::Bool(true))?;
    Ok(sqlx::query(
        "INSERT INTO croffle.settings (key, value) VALUES ($1, $2) ON CONFLICT (key) DO NOTHING",
    )
    .bind(FIRST_SIGN_IN)
    .bind(&value)
    .execute(&mut **tx)
    .await?
    .rows_affected()
        == 1)
}

/// The value stored under `key` inside `tx` and the device that wrote it
/// (`None` for a seeded value), without locking the row. Stable until `tx`
/// ends only under [`lock_ai`] for the keys it covers. `Invalid` for an
/// unknown key.
pub async fn current(
    tx: &mut Transaction<'_, Postgres>,
    key: &str,
) -> Result<Option<(Value, Option<i64>)>, Fault> {
    Key::parse(key)?;
    Ok(
        sqlx::query_as("SELECT value, updated_by FROM croffle.settings WHERE key = $1")
            .bind(key)
            .fetch_optional(&mut **tx)
            .await?,
    )
}

/// Stores `initial` (`codex` or `claude`, or empty for no provider, stored
/// as JSON `null`) as the initial `ai.default` unless a value exists. No
/// device and no event: this bootstraps a fresh database. `Invalid` for
/// any other name.
pub async fn seed_ai(pool: &PgPool, initial: &str) -> Result<(), Fault> {
    let value = if initial.is_empty() {
        Value::Null
    } else {
        Value::String(initial.to_owned())
    };
    let value = Key::AiDefault.validate(&value)?;
    sqlx::query(
        "INSERT INTO croffle.settings (key, value) VALUES ('ai.default', $1) \
         ON CONFLICT (key) DO NOTHING",
    )
    .bind(&value)
    .execute(pool)
    .await?;
    Ok(())
}

/// The value stored under `key`, if any. `Invalid` for an unknown key.
pub async fn get(pool: &PgPool, key: &str) -> Result<Option<Value>, Fault> {
    Key::parse(key)?;
    Ok(
        sqlx::query_scalar("SELECT value FROM croffle.settings WHERE key = $1")
            .bind(key)
            .fetch_optional(pool)
            .await?,
    )
}

/// The effective approvals of `bot`: its stored ones, else every kind of
/// action under `fallback` (the engine's `CROFFLE_APPROVAL_MODE`). Read
/// fresh on each call, so a change applies to the next gated action.
/// `Unavailable` for a stored value that does not parse, so a damaged row
/// never decides an action.
pub async fn approvals(
    pool: &PgPool,
    bot: i64,
    fallback: ApprovalMode,
) -> Result<Approvals, Fault> {
    let stored = get(pool, &approvals_key(bot)).await?;
    effective(stored, fallback)
}

/// The effective approvals of every bot in ID order, as [`approvals`]
/// answers them for each, in one query.
pub async fn every_approvals(
    pool: &PgPool,
    fallback: ApprovalMode,
) -> Result<Vec<(i64, Approvals)>, Fault> {
    let rows: Vec<(i64, Option<Value>)> = sqlx::query_as(
        "SELECT b.id, s.value FROM croffle.bots b \
         LEFT JOIN croffle.settings s ON s.key = 'bot.' || b.id || '.approvals' \
         ORDER BY b.id",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(bot, stored)| Ok((bot, effective(stored, fallback)?)))
        .collect()
}

/// `stored` approvals, else `fallback` for every kind of action;
/// `Unavailable` for a stored value that does not parse.
fn effective(stored: Option<Value>, fallback: ApprovalMode) -> Result<Approvals, Fault> {
    match stored {
        Some(value) => Approvals::deserialize(value).map_err(|_| Fault::Unavailable),
        None => Ok(Approvals::uniform(fallback)),
    }
}

/// The value stored under `key` inside `tx`, locking the row until `tx`
/// ends so a read-modify-write cannot lose a concurrent change. `Invalid`
/// for an unknown key.
pub async fn read_in(
    tx: &mut Transaction<'_, Postgres>,
    key: &str,
) -> Result<Option<Value>, Fault> {
    Key::parse(key)?;
    Ok(
        sqlx::query_scalar("SELECT value FROM croffle.settings WHERE key = $1 FOR UPDATE")
            .bind(key)
            .fetch_optional(&mut **tx)
            .await?,
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_registered_keys_in_canonical_spelling_parse() {
        assert_eq!(Key::parse("telemetry"), Ok(Key::Telemetry));
        assert_eq!(Key::parse("ai.default"), Ok(Key::AiDefault));
        assert_eq!(Key::parse("ai.helper"), Ok(Key::AiHelper));
        assert_eq!(Key::parse("ai.first_sign_in"), Ok(Key::FirstSignIn));
        assert_eq!(Key::parse("channels"), Ok(Key::Channels));
        assert_eq!(Key::parse("bot.1.ai"), Ok(Key::BotAi(1)));
        assert_eq!(Key::parse(&bot_key(i64::MAX)), Ok(Key::BotAi(i64::MAX)));
        assert_eq!(Key::parse("bot.1.approvals"), Ok(Key::BotApprovals(1)));
        assert_eq!(
            Key::parse(&approvals_key(i64::MAX)),
            Ok(Key::BotApprovals(i64::MAX))
        );
        for bad in [
            "",
            "Telemetry",
            "telemetry ",
            "ai",
            "ai.default.x",
            "ai.helper.x",
            "bot.0.ai",
            "bot.01.ai",
            "bot.-1.ai",
            "bot.+1.ai",
            "bot..ai",
            "bot.1.ai.x",
            "bot.1",
            "bot.9223372036854775808.ai",
            "bot.x.ai",
            "bot.0.approvals",
            "bot.01.approvals",
            "bot.-1.approvals",
            "bot..approvals",
            "bot.1.approvals.x",
            "bot.1.Approvals",
            "bot.1.approval",
            "bot.1.approvals.ai",
            "bot.approvals",
            "unknown",
        ] {
            assert_eq!(Key::parse(bad), Err(Fault::Invalid), "{bad:?}");
        }
    }

    #[test]
    fn values_must_fit_their_key() {
        // Synthetic model IDs and effort levels: the engine knows none, so
        // any structurally valid name stands in for what a CLI reports.
        let ok = |key: Key, value: Value| {
            assert_eq!(key.validate(&value), Ok(value.clone()), "{value}");
        };
        let bad = |key: Key, value: Value| {
            assert_eq!(key.validate(&value), Err(Fault::Invalid), "{value}");
        };
        ok(Key::Telemetry, json!(true));
        ok(Key::Telemetry, json!(false));
        for value in [json!(null), json!(1), json!("true"), json!({})] {
            bad(Key::Telemetry, value);
        }
        for provider in [json!("codex"), json!("claude"), json!(null)] {
            ok(Key::AiDefault, provider);
        }
        for value in [
            json!("echo"),
            json!("Codex"),
            json!("openai"),
            json!(""),
            json!({}),
        ] {
            bad(Key::AiDefault, value);
        }
        ok(Key::FirstSignIn, json!(true));
        for value in [json!(false), json!(null), json!("true"), json!(1)] {
            bad(Key::FirstSignIn, value);
        }

        let helper = |account: Value, model: &str| json!({"account_id": account, "model": model});
        let longest = "m".repeat(croffle_proto::MAX_MODEL_BYTES);
        assert_eq!(
            canonical(&Helper::default()).expect("serializes"),
            helper(json!(null), "")
        );
        for value in [
            helper(json!(null), ""),
            helper(json!(1), ""),
            helper(json!(i64::MAX), &longest),
        ] {
            ok(Key::AiHelper, value);
        }
        for value in [
            helper(json!(null), "model-a"),
            helper(json!(0), ""),
            helper(json!(-1), "model-a"),
            helper(json!("1"), ""),
            helper(json!(1), "-x"),
            helper(json!(1), "a b"),
            helper(json!(1), &format!("{longest}m")),
            json!({"model": ""}),
            json!({"account_id": 1}),
            json!({"account_id": 1, "model": "", "effort": "low"}),
            json!(null),
        ] {
            bad(Key::AiHelper, value);
        }

        let bot = Key::BotAi(1);
        let step = |provider: &str, account: Option<i64>, model: &str| json!({"provider": provider, "account_id": account, "model": model});
        let unbound = json!({"provider": null, "account_id": null, "model": ""});
        let longest_effort = "e".repeat(croffle_proto::MAX_EFFORT_BYTES);
        ok(bot, json!({"steps": [unbound.clone()]}));
        assert_eq!(
            canonical(&BotAi::automatic(None)).expect("serializes"),
            json!({"steps": [unbound.clone()]})
        );
        assert_eq!(
            canonical(&BotAi::automatic(Some(Provider::Claude))).expect("serializes"),
            json!({"steps": [step("claude", None, "")]})
        );
        ok(bot, json!({"steps": [step("claude", None, "")]}));
        ok(bot, json!({"steps": [step("codex", None, "model-a:x_y")]}));
        ok(
            bot,
            json!({"steps": [
                step("codex", Some(3), "model-a"),
                step("claude", Some(1), ""),
                step("codex", Some(3), ""),
                step("codex", Some(3), "model-b"),
            ]}),
        );
        // Efforts are stored only when set, in the CLI's syntax whatever
        // the provider; old orders without one stay valid.
        let effort = |provider: &str, effort: Value| json!({"provider": provider, "account_id": 1, "model": "", "effort": effort});
        for provider in ["codex", "claude"] {
            for level in ["a", "level-x", "level_2", longest_effort.as_str()] {
                ok(bot, json!({"steps": [effort(provider, json!(level))]}));
            }
        }
        ok(
            bot,
            json!({"steps": [
                {"provider": "codex", "account_id": 3, "model": "model-a", "effort": "level-x"},
                {"provider": "claude", "account_id": 1, "model": "", "effort": "level-y"},
                step("codex", Some(3), ""),
            ]}),
        );
        ok(
            bot,
            json!({"steps": [{"provider": "claude", "account_id": null, "model": "", "effort": "level-x"}]}),
        );
        // Fast mode only with an explicit model (whether the CLI has it is
        // checked on save and at run time); stored only when on.
        let fast = |provider: &str, model: &str, fast: Value| json!({"provider": provider, "account_id": 1, "model": model, "fast": fast});
        ok(
            bot,
            json!({"steps": [fast("codex", "model-a", json!(true))]}),
        );
        ok(
            bot,
            json!({"steps": [fast("claude", &longest, json!(true))]}),
        );
        ok(
            bot,
            json!({"steps": [{"provider": "claude", "account_id": null, "model": "model-a", "effort": "level-x", "fast": true}]}),
        );
        let off: BotAi =
            typed(&json!({"steps": [fast("codex", "model-a", json!(false))]})).expect("fast off");
        assert_eq!(
            canonical(&off).expect("serializes"),
            json!({"steps": [step("codex", Some(1), "model-a")]})
        );
        let choice: BotAi =
            typed(&json!({"steps": [step("codex", Some(1), "")]})).expect("old order");
        assert_eq!(
            (choice.steps[0].effort.as_deref(), choice.steps[0].fast),
            (None, false)
        );
        assert_eq!(
            canonical(&choice).expect("serializes"),
            json!({"steps": [step("codex", Some(1), "")]})
        );
        // The largest order fits, also as `jsonb` text with its spaces:
        // the longest provider, account ID, model, and effort, in Fast
        // mode.
        let largest: Vec<Value> = (0..MAX_STEPS)
            .map(|n| {
                json!({
                    "provider": "claude",
                    "account_id": i64::MAX - n as i64,
                    "model": longest,
                    "effort": longest_effort,
                    "fast": true,
                })
            })
            .collect();
        let largest = json!({ "steps": largest });
        // `jsonb` adds a space after each `:` and `,`: nine per step, one
        // between steps, and one after `"steps":`.
        let jsonb_text = largest.to_string().len() + 10 * MAX_STEPS;
        assert!(jsonb_text <= MAX_BOT_AI_BYTES, "{jsonb_text}");
        ok(bot, largest);
        let too_many: Vec<Value> = (1..=MAX_STEPS as i64 + 1)
            .map(|n| step("codex", Some(n), ""))
            .collect();
        for value in [
            json!({"steps": []}),
            json!({"steps": [unbound.clone(), unbound.clone()]}),
            json!({"steps": [unbound.clone(), step("codex", Some(1), "")]}),
            json!({"steps": [step("codex", Some(1), ""), unbound.clone()]}),
            json!({"steps": [{"provider": null, "account_id": null, "model": "model-a"}]}),
            json!({"steps": [{"provider": null, "account_id": null, "model": "", "effort": "level-x"}]}),
            json!({"steps": [{"provider": null, "account_id": null, "model": "", "fast": true}]}),
            json!({"steps": [{"account_id": null, "model": ""}]}),
            json!({"steps": [step("echo", Some(1), "")]}),
            json!({"steps": [step("gemini", Some(1), "")]}),
            json!({"steps": [{"provider": null, "account_id": 1, "model": ""}]}),
            json!({"steps": [{"provider": "codex", "model": ""}]}),
            json!({"steps": [{"provider": "codex", "account_id": 1}]}),
            json!({"steps": [{"account_id": 1, "model": ""}]}),
            json!({"steps": [{"provider": "codex", "account_id": 1, "model": "", "token": "x"}]}),
            json!({"steps": [effort("codex", Value::Null)]}),
            json!({"steps": [effort("codex", json!(""))]}),
            json!({"steps": [fast("codex", "", json!(true))]}),
            json!({"steps": [{"provider": "claude", "account_id": null, "model": "", "fast": true}]}),
            json!({"steps": [fast("codex", "model-a", Value::Null)]}),
            json!({"steps": [fast("codex", "model-a", json!("true"))]}),
            json!({"steps": [fast("codex", "model-a", json!(1))]}),
            json!({"steps": [effort("claude", json!("Level"))]}),
            json!({"steps": [effort("claude", json!(" level"))]}),
            json!({"steps": [effort("claude", json!("level "))]}),
            json!({"steps": [effort("claude", json!("1level"))]}),
            json!({"steps": [effort("claude", json!("-level"))]}),
            json!({"steps": [effort("claude", json!("level.x"))]}),
            json!({"steps": [effort("claude", json!("level/x"))]}),
            json!({"steps": [effort("claude", json!(format!("{longest_effort}e")))]}),
            json!({"steps": [effort("claude", json!(3))]}),
            json!({"steps": [
                {"provider": "codex", "account_id": 1, "model": "m", "effort": "level-a"},
                {"provider": "codex", "account_id": 1, "model": "m", "effort": "level-b"},
            ]}),
            json!({"steps": [step("codex", Some(1), ""), step("codex", Some(1), "")]}),
            json!({"steps": [step("codex", Some(1), "m"), step("codex", Some(1), "m")]}),
            json!({"steps": [step("codex", None, ""), step("codex", Some(1), "")]}),
            json!({"steps": [step("codex", Some(1), ""), step("claude", None, "")]}),
            json!({"steps": [step("codex", None, ""), step("codex", None, "m")]}),
            json!({"steps": [step("codex", Some(0), "")]}),
            json!({"steps": [step("codex", Some(-4), "")]}),
            json!({"steps": [{"provider": "codex", "account_id": 1.5, "model": ""}]}),
            json!({"steps": [step("codex", Some(1), "-x")]}),
            json!({"steps": [step("codex", Some(1), "a b")]}),
            json!({"steps": [step("codex", Some(1), "a/b")]}),
            json!({"steps": [step("codex", Some(1), &"m".repeat(croffle_proto::MAX_MODEL_BYTES + 1))]}),
            json!({ "steps": too_many }),
            json!({"steps": [unbound.clone()], "token": "x"}),
            json!({"provider": "codex", "model": "", "accounts": []}),
            json!({"provider": null, "model": "", "accounts": []}),
            json!({}),
            json!([]),
            json!("codex"),
        ] {
            bad(bot, value);
        }

        let approvals = Key::BotApprovals(1);
        let all = |mode: &str| {
            json!({
                "commands": mode, "computer": mode, "channels": mode, "soul": mode,
                "skills": mode, "schedules": mode, "bots": mode,
            })
        };
        ok(approvals, all("auto"));
        ok(approvals, all("manual"));
        assert_eq!(
            canonical(&Approvals::uniform(ApprovalMode::Manual)).expect("serializes"),
            all("manual")
        );
        let mut mixed = all("auto");
        mixed["computer"] = json!("manual");
        mixed["bots"] = json!("manual");
        ok(approvals, mixed);
        let largest = serde_json::to_string(&all("manual")).expect("serializes");
        // `jsonb` adds a space after each `:` and `,`.
        assert!(largest.len() + 13 <= MAX_APPROVALS_BYTES, "{largest}");
        for field in [
            "commands",
            "computer",
            "channels",
            "soul",
            "skills",
            "schedules",
            "bots",
        ] {
            let mut missing = all("auto");
            missing.as_object_mut().expect("object").remove(field);
            bad(approvals, missing);
            for value in [
                json!(null),
                json!("Auto"),
                json!("MANUAL"),
                json!(""),
                json!("ask"),
                json!(true),
                json!(1),
                json!({}),
            ] {
                let mut wrong = all("auto");
                wrong[field] = value;
                bad(approvals, wrong);
            }
        }
        let mut extra = all("auto");
        extra["documents"] = json!("auto");
        for value in [
            extra,
            json!({}),
            json!(null),
            json!("auto"),
            json!([]),
            json!({"approvals": all("auto")}),
        ] {
            bad(approvals, value);
        }

        ok(
            Key::Channels,
            json!({"sponsor": 4, "slack": "C0123", "discord": null, "telegram": "-1001"}),
        );
        ok(
            Key::Channels,
            json!({"sponsor": 4, "slack": null, "discord": "x".repeat(MAX_ROOM_BYTES), "telegram": null}),
        );
        for value in [
            json!({"sponsor": 0, "slack": null, "discord": null, "telegram": null}),
            json!({"sponsor": "4", "slack": null, "discord": null, "telegram": null}),
            json!({"sponsor": 4, "discord": null, "telegram": null}),
            json!({"sponsor": 4, "slack": "", "discord": null, "telegram": null}),
            json!({"sponsor": 4, "slack": "a\nb", "discord": null, "telegram": null}),
            json!({"sponsor": 4, "slack": 5, "discord": null, "telegram": null}),
            json!({"sponsor": 4, "slack": "x".repeat(MAX_ROOM_BYTES + 1), "discord": null, "telegram": null}),
            json!({"sponsor": 4, "slack": null, "discord": null, "telegram": null, "token": "x"}),
        ] {
            bad(Key::Channels, value);
        }
    }
}
