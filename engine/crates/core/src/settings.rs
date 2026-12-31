//! The engine's single settings table, `croffle.settings`: one JSON value per
//! key, written only through a fixed registry.
//!
//! | key            | value                                                         | writer                 |
//! |----------------|---------------------------------------------------------------|------------------------|
//! | `telemetry`    | `bool`; absent means the question was never answered         | any active device      |
//! | `notifications.security` | `bool`: Vault use notices; absent means `false` | any active device |
//! | `ai.default`   | provider name (`"codex"`, `"claude"`), or `null` for none     | any active device¹     |
//! | `bot.<id>.ai`  | [`BotAi`] steps, never none; absent means the bot follows `ai.default` | any active device |
//! | `bot.<id>.images` | [`Painters`]: which accounts make the bot's pictures; absent means [`Painters::Auto`] | any active device |
//! | `bot.<id>.approvals` | [`Approvals`]: all ten modes default to `auto` | any active device |
//! | `bot.<id>.learning` | [`Learning`]: what the bot learns on its own; absent means [`Learning::default`] | any active device |
//! | `bot.<id>.asking` | [`Asking`]: how often the bot asks the user; absent means [`Asking::Balanced`] | any active device |
//! | `bot.<id>.permissions` | [`Permissions`]: what the bot may ask for; absent means [`Permissions::default`] | any active device |
//! | `ai.helper`    | [`Helper`]: the account and model of helper runs; absent means Automatic | any active device |
//! | `ai.first_sign_in` | `true` once an AI account was first signed in; else absent | the engine only²   |
//! | `chats.hidden` | `bool`: whether chats that apps and bots start are hidden by default (`chat/hidden.rs`); absent means `false` | any active device |
//! | `chats.auto_organize` | `bool`: first-message titles and filing (`chat/auto_organize.rs`); absent means `true` | any active device |
//! | `rooms.in_log` | `bool`, engine-wide in the workspace of the original account: whether friend and group chats are read from the log (`people/log.rs`); absent until every copy was verified | the engine; any active device |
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
//! ³ Written only by `crate::mcp`, which checks the new endpoint or program,
//! the node, and the bots it names; absent means no server is registered. Its
//! writers serialize on [`lock_mcp`], also when no row exists yet.
//!
//! Unknown keys, values of the wrong shape, oversized values, and values that
//! [`guard::check`] flags as credential-shaped are refused before anything is
//! stored. The table holds plain configuration only: operator secrets
//! (channel tokens, database passwords) and trust-boundary deployment
//! settings (allowed origins, network policy, paths, collector or gateway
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
//! A bot's approvals are independent of its AI choice: [`approvals`] reads
//! them fresh for every gated action, so a change applies from the next
//! action on, also within a running turn. A stored value that no longer
//! parses fails closed (`Unavailable`), never falling back to a laxer mode.
//! One stored before `mcp` and `mcp_setup` existed is read as it worked
//! then: `mcp` as its `commands`, and `mcp_setup` manual. One stored before
//! `manage` existed reads it as `auto` only if every mode it stores is. A
//! write always names all ten modes, so an older client is refused instead of
//! resetting those it does not know.
//!
//! What a bot learns on its own is read fresh too. Writers of a bot's
//! `bot.<id>.learning` and `bot.<id>.approvals` serialize on
//! [`lock_learning`], which a review holds while it commits a skill, so
//! neither changes under that commit. Turning `memory`, `dream`, or `skills`
//! either way restarts the affected reviews at the `settings_changed` event
//! of the change, in the same transaction: a running review can no longer
//! commit, and what was said until then is never reviewed. Dream depends on
//! both `memory` and `dream`; changing just the hour or time zone keeps
//! its progress and the current day's attempt budget.
//!
//! How often a bot asks ([`Asking`]) is read when a turn starts, so a change
//! applies from the bot's next turn on. It only guides the model and never
//! decides an approval.
//!
//! What a bot may ask for ([`Permissions`]) is apart from how its requests
//! are decided: a grant approves nothing, and no approval mode grants
//! anything. Only a device's own request writes it; `/manage` has no
//! operation for it. A stored value that is not valid grants nothing
//! (`Unavailable`). Every write but one that keeps `manage` on also closes
//! the bot's pending `/manage` requests in the same transaction, so none
//! outlives the grant it was made under. Lock order: the session row, the
//! writing device's row, the permissions key, the approval rows, and the
//! event log; so nobody waits for a session or device under
//! [`permissions_in`].
//!
//! Writers of the AI choices (`ai.default`, `bot.<id>.ai`, and
//! `bot.<id>.images`) serialize on a transaction-scoped lock, taken by
//! [`put`] before it stores one. A decision that depends on several of them
//! takes it first with [`lock_ai`] and then reads them, for example with
//! [`current`]: no value it read changes before its transaction ends.
//!
//! [`seed_ai`] stores the initial `ai.default` of a fresh database without a
//! device and without an event: bootstrapping a value is not a change, so
//! that row's `updated_by` stays `NULL`.

use std::collections::HashSet;
use std::fmt;
use std::ops::RangeInclusive;

use crate::db::PgPool;
use croffle_proto::{is_effort, is_model, v1};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgExecutor, Postgres, Transaction};
use url::Url;

use crate::Fault;
use crate::approvals;
use crate::config::ApprovalMode;
use crate::events;
use crate::guard;
use crate::text::invisible;

/// Settings key of whether chats that apps and bots start are hidden.
pub const HIDDEN_CHATS: &str = "chats.hidden";
/// Settings key of first-message titles and filing.
pub const AUTO_ORGANIZE: &str = "chats.auto_organize";
/// Settings key of the alerts about security changes.
pub const SECURITY_ALERTS: &str = "notifications.security";
/// Settings key of whether friend and group chats are read from the log.
pub const ROOMS_IN_LOG: &str = "rooms.in_log";

/// SQL condition that the session aliased `$session` may hold turns to learn
/// from: a direct chat of the app, or the chat of a Discord conversation.
#[macro_export]
macro_rules! learnable {
    ($session:literal) => {
        concat!(
            "(",
            $session,
            ".members = '{}' AND (NOT ",
            $session,
            ".channel_only OR EXISTS (SELECT 1 FROM croffle.channel_conversations v \
                 JOIN croffle.channel_connections c ON c.id = v.connection_id \
                 WHERE v.session_id = ",
            $session,
            ".id AND c.provider = 'discord')))"
        )
    };
}
pub use learnable;

/// AI provider of a bot or an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    /// OpenAI Codex CLI.
    Codex,
    /// Claude Code CLI.
    Claude,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
        }
    }

    /// The provider of a stored account; anything else is a broken row.
    pub fn stored(text: &str) -> Result<Self, Fault> {
        match text {
            "codex" => Ok(Self::Codex),
            "claude" => Ok(Self::Claude),
            _ => Err(Fault::Unavailable),
        }
    }
}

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
/// Most accounts chosen for a bot's pictures.
pub const MAX_PAINTERS: usize = 32;
/// Largest stored `bot.<id>.images`, in bytes: [`MAX_PAINTERS`] accounts of the
/// longest ID fit, also as `jsonb` text.
const MAX_IMAGES_BYTES: usize = 1024;
const MAX_ROOMS_BYTES: usize = 2 * 1024;
/// Largest stored `ai.helper`, in bytes: the longest account ID and model
/// fit.
const MAX_HELPER_BYTES: usize = 256;
/// Largest stored `bot.<id>.approvals`, in bytes: ten fields of the
/// longest mode fit with room to spare.
const MAX_APPROVALS_BYTES: usize = 320;
/// Largest stored `bot.<id>.learning`, in bytes, including the IANA zone.
const MAX_LEARNING_BYTES: usize = 256;
/// Largest stored `bot.<id>.permissions`, in bytes.
const MAX_PERMISSIONS_BYTES: usize = 64;
/// The [`Learning::skill_steps`] that may be set.
pub const SKILL_STEPS: RangeInclusive<i64> = 3..=100;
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
/// Start of the URL of an MCP server that a node runs over stdio; the
/// alias the node's operator gave it follows.
const MCP_STDIO: &str = "stdio://";
/// Longest alias of a stdio MCP server, in bytes.
const MAX_MCP_ALIAS_BYTES: usize = 64;
/// Longest [`McpStdio`], in bytes of its compact JSON.
const MAX_MCP_STDIO_BYTES: usize = 2048;
/// Most arguments of an [`McpStdio`].
const MAX_MCP_ARGS: usize = 64;
/// Hex digits of an MCP server ID.
pub const MCP_ID_DIGITS: usize = 32;
/// Largest stored `mcp`, in bytes: [`MAX_MCP_SERVERS`] servers with the
/// longest names, URLs or programs, and node IDs, even fully escaped, each
/// assigned to [`MAX_MCP_BOTS`] bots of the longest IDs, fit, also as
/// `jsonb` text, which the table checks against the same bound (migration
/// `0030`).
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

/// Which accounts make the pictures a bot is asked for, stored under
/// [`images_key`]. The model that draws is fixed by the CLI, so only accounts
/// are chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase", deny_unknown_fields)]
pub enum Painters {
    /// The Codex accounts of the bot's model order, then every other one.
    #[default]
    Auto,
    /// Only these, first to last. Empty once every chosen account was
    /// removed: that never turns into another choice by itself.
    Chosen { accounts: Vec<i64> },
    /// None: the bot makes no pictures.
    Off,
}

impl Painters {
    /// `Invalid` unless the chosen accounts are positive, each named once, and
    /// at most [`MAX_PAINTERS`]. None at all is valid here, as a removal
    /// leaves it. Whether they exist is the caller's to check.
    pub fn validate(&self) -> Result<(), Fault> {
        let Self::Chosen { accounts } = self else {
            return Ok(());
        };
        let mut seen = HashSet::with_capacity(accounts.len());
        if accounts.len() <= MAX_PAINTERS && accounts.iter().all(|&id| id > 0 && seen.insert(id)) {
            Ok(())
        } else {
            Err(Fault::Invalid)
        }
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
    /// Every `/computer` and `/browser` action. Auto also permits provider
    /// web search and source reading at launch of a turn.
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
    /// Using MCP servers and connected accounts: every `/mcp call`, and
    /// every `/mcp tools` that starts a program on a node.
    pub mcp: ApprovalMode,
    /// Eligible MCP server and app account requests through `/manage`.
    pub mcp_setup: ApprovalMode,
    /// Every other change of croffle's settings through `/manage` that needs
    /// nothing from the user, those of `mcp_setup` too when on Auto.
    pub manage: ApprovalMode,
}

/// What one bot learns on its own from its direct chats and from what people
/// ask it on Discord, stored under [`learning_key`]. Every field is required.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Learning {
    /// Whether it files confirmed facts in MEMORY and topic documents and
    /// tidies them (module `documents::idle`).
    pub memory: bool,
    /// Whether it drafts skills (module `documents::idle::learning`).
    pub skills: bool,
    /// Successful tool steps in a chat after which it is reviewed for a
    /// skill, one of [`SKILL_STEPS`].
    pub skill_steps: i64,
    /// Whether a new learned skill is enabled at once, whatever the bot's
    /// `skills` approvals say.
    pub auto_enable: bool,
    /// Whether Dream compares chats while memory learning is on.
    pub dream: bool,
    /// First hour of the local day when Dream may run (0 to 23).
    pub dream_hour: i64,
    /// IANA time zone for the day and hour, UTC until explicitly changed.
    pub dream_zone: String,
}

impl Learning {
    /// Dream reviews only turns eligible for automatic memory learning.
    pub fn dream_enabled(&self) -> bool {
        self.memory && self.dream
    }
}

impl Default for Learning {
    fn default() -> Self {
        Self {
            memory: true,
            skills: true,
            skill_steps: 10,
            auto_enable: true,
            dream: true,
            dream_hour: 3,
            dream_zone: "UTC".to_owned(),
        }
    }
}

/// How often a bot asks the user while it works, stored under
/// [`asking_key`]. It guides the model and has no part in [`Approvals`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Asking {
    /// Only where the work cannot go on without the user.
    Autonomous,
    /// Where the answer changes the result.
    #[default]
    Balanced,
    /// Also for choices of taste and direction, before the work.
    Collaborative,
}

/// What one bot may ask for, stored under [`permissions_key`]. Every field
/// is required on write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Permissions {
    /// Whether it may use `/manage`. Only lookups, and eligible MCP setup
    /// requests on Auto, can run without a device's approval.
    pub manage: bool,
}

impl Default for Permissions {
    fn default() -> Self {
        Self { manage: true }
    }
}

/// The registered MCP servers, stored under `mcp`, in registration order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpServers {
    pub servers: Vec<McpServer>,
}

/// One registered MCP server, at either a `url` or, for a node only, a
/// `stdio` program. Only its ID never changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpServer {
    /// [`MCP_ID_DIGITS`] lowercase hex digits, random, never reused.
    pub id: String,
    /// Display name, trimmed, unique without regard to case.
    pub name: String,
    /// The Streamable HTTP endpoint, without credentials, or, for a node,
    /// also `stdio://<alias>` (see [`mcp_node_url`]); `None` (absent, never
    /// JSON `null`) exactly when `stdio` is set.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub url: Option<String>,
    /// The program the node starts for it; `None` (absent, never JSON
    /// `null`) for a server with a URL.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub stdio: Option<McpStdio>,
    /// The paired node that calls it; `None` (absent, never JSON `null`)
    /// when the engine does. Registrations from before nodes could call
    /// have none.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub node_id: Option<i64>,
    /// The bots that may use it, in ascending order; `None` (JSON `null`,
    /// never absent) for every bot, including bots created later. Empty
    /// for none.
    #[serde(deserialize_with = "required")]
    pub bot_ids: Option<Vec<i64>>,
}

/// The program of a stdio MCP server, as a device entered it. The node
/// starts it without a shell; the engine never does.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpStdio {
    /// A bare name the node looks up, or an absolute path on the node.
    pub command: String,
    /// The arguments, each passed literally.
    #[serde(default)]
    pub args: Vec<String>,
}

/// Without the program, so that no log line or panic shows it.
impl fmt::Debug for McpStdio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("McpStdio").finish_non_exhaustive()
    }
}

impl McpStdio {
    /// `Ok` when a node may be asked to start it: at most
    /// [`MAX_MCP_STDIO_BYTES`] of compact JSON and [`MAX_MCP_ARGS`]
    /// arguments; no [`invisible`] character anywhere, so an approval shows
    /// exactly what runs; a command as [`mcp_command`] allows; and nothing
    /// that [`guard::check`] or [`guard::check_args`] takes for a secret.
    /// `Invalid` otherwise.
    pub fn validate(&self) -> Result<(), Fault> {
        let hidden = |text: &String| text.chars().any(invisible);
        if self.args.len() > MAX_MCP_ARGS
            || hidden(&self.command)
            || self.args.iter().any(hidden)
            || !mcp_command(&self.command)
            || serde_json::to_vec(self).map_err(|_| Fault::Invalid)?.len() > MAX_MCP_STDIO_BYTES
        {
            return Err(Fault::Invalid);
        }
        guard::check(&self.command)?;
        guard::check_args(&self.args)
    }
}

/// Whether `command` is a bare program name (ASCII letters, digits, `_`,
/// `.`, `+`, and `-`, starting with a letter, digit, or `_`) or an absolute
/// POSIX or Windows drive path, without surrounding whitespace.
fn mcp_command(command: &str) -> bool {
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    command.trim() == command
        && match command.as_bytes() {
            [b'/', ..] => true,
            [drive, b':', b'\\' | b'/', ..] => drive.is_ascii_alphabetic(),
            [first, rest @ ..] => {
                word(*first)
                    && rest
                        .iter()
                        .all(|&byte| word(byte) || matches!(byte, b'.' | b'+' | b'-'))
            }
            [] => false,
        }
}

impl McpServers {
    /// Checks the shape: at most [`MAX_MCP_SERVERS`] servers, each as
    /// [`McpServer::validate`] requires, with distinct IDs and names
    /// distinct as [`same_mcp_name`] compares them. Whether the engine may
    /// contact its URLs and the nodes and bots exist is the writer's to
    /// check. `Invalid` otherwise.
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
    /// name as [`mcp_name`] leaves it; no node or a positive node ID; either
    /// a URL of 1 to [`MAX_MCP_URL_BYTES`] bytes without whitespace or
    /// control characters, with a node one that [`mcp_node_url`] allows, or,
    /// only with a node, a program that [`McpStdio::validate`] allows; and
    /// no bot list, or at most [`MAX_MCP_BOTS`] positive IDs in strictly
    /// ascending order. `Invalid` otherwise.
    pub fn validate(&self) -> Result<(), Fault> {
        let id_ok = self.id.len() == MCP_ID_DIGITS
            && self
                .id
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        let bots_ok = self.bot_ids.as_deref().is_none_or(|bots| {
            bots.len() <= MAX_MCP_BOTS
                && bots.first().is_none_or(|first| *first > 0)
                && bots.windows(2).all(|pair| pair[0] < pair[1])
        });
        let node_ok = self.node_id.is_none_or(|node| node > 0);
        if !id_ok || !node_ok || !bots_ok || mcp_name(&self.name)? != self.name {
            return Err(Fault::Invalid);
        }
        match (&self.url, &self.stdio, self.node_id) {
            (Some(url), None, node) => {
                if url.is_empty()
                    || url.len() > MAX_MCP_URL_BYTES
                    || url.chars().any(|c| c.is_control() || c.is_whitespace())
                {
                    return Err(Fault::Invalid);
                }
                match node {
                    Some(_) => mcp_node_url(url),
                    None => Ok(()),
                }
            }
            (None, Some(stdio), Some(_)) => stdio.validate(),
            _ => Err(Fault::Invalid),
        }
    }
}

/// `Ok` when `url` is one a node may be asked to call: `stdio://<alias>`
/// with an alias of 1 to 64 lowercase letters, digits, `_`, and `-` that
/// starts with a letter or digit, or an `http(s)` URL in canonical spelling
/// without user info, query, or fragment. `Invalid` otherwise. Which of
/// them the node really calls is its own operator's decision, checked by
/// the node.
pub fn mcp_node_url(url: &str) -> Result<(), Fault> {
    let allowed = if let Some(alias) = url.strip_prefix(MCP_STDIO) {
        let plain = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        alias.len() <= MAX_MCP_ALIAS_BYTES
            && alias.bytes().next().is_some_and(plain)
            && alias
                .bytes()
                .all(|byte| plain(byte) || matches!(byte, b'_' | b'-'))
    } else {
        let parsed = Url::parse(url).map_err(|_| Fault::Invalid)?;
        matches!(parsed.scheme(), "http" | "https")
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && parsed.query().is_none()
            && parsed.fragment().is_none()
            && parsed.as_str() == url
    };
    if allowed { Ok(()) } else { Err(Fault::Invalid) }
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
    /// A bot without a saved policy uses `mode` for all ten categories.
    pub fn fallback(mode: ApprovalMode) -> Self {
        Self {
            commands: mode,
            computer: mode,
            channels: mode,
            soul: mode,
            skills: mode,
            schedules: mode,
            bots: mode,
            mcp: mode,
            mcp_setup: mode,
            manage: mode,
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
pub fn present<'de, D, T>(de: D) -> Result<Option<T>, D::Error>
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

/// Key of the accounts that make bot `bot`'s pictures.
pub fn images_key(bot: i64) -> String {
    format!("bot.{bot}.images")
}

/// Key of bot `bot`'s approvals.
pub fn approvals_key(bot: i64) -> String {
    format!("bot.{bot}.approvals")
}

/// Key of what bot `bot` learns on its own.
pub fn learning_key(bot: i64) -> String {
    format!("bot.{bot}.learning")
}

/// Key of how often bot `bot` asks the user.
pub fn asking_key(bot: i64) -> String {
    format!("bot.{bot}.asking")
}

/// Key of what bot `bot` may ask for.
pub fn permissions_key(bot: i64) -> String {
    format!("bot.{bot}.permissions")
}

/// A registered key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Telemetry,
    Switch,
    AiDefault,
    AiHelper,
    FirstSignIn,
    BotAi(i64),
    BotImages(i64),
    BotApprovals(i64),
    BotLearning(i64),
    BotAsking(i64),
    BotPermissions(i64),
    Channels,
    Mcp,
}

impl Key {
    /// The registered key named `name`, in canonical spelling only.
    fn parse(name: &str) -> Result<Self, Fault> {
        match name {
            "telemetry" => Ok(Self::Telemetry),
            SECURITY_ALERTS => Ok(Self::Switch),
            HIDDEN_CHATS => Ok(Self::Switch),
            AUTO_ORGANIZE => Ok(Self::Switch),
            ROOMS_IN_LOG => Ok(Self::Switch),
            "ai.default" => Ok(Self::AiDefault),
            HELPER => Ok(Self::AiHelper),
            FIRST_SIGN_IN => Ok(Self::FirstSignIn),
            "channels" => Ok(Self::Channels),
            "mcp" => Ok(Self::Mcp),
            _ => {
                let rest = name.strip_prefix("bot.").ok_or(Fault::Invalid)?;
                let key = if let Some(id) = rest.strip_suffix(".ai") {
                    positive_id(id).map(Self::BotAi)
                } else if let Some(id) = rest.strip_suffix(".images") {
                    positive_id(id).map(Self::BotImages)
                } else if let Some(id) = rest.strip_suffix(".approvals") {
                    positive_id(id).map(Self::BotApprovals)
                } else if let Some(id) = rest.strip_suffix(".learning") {
                    positive_id(id).map(Self::BotLearning)
                } else if let Some(id) = rest.strip_suffix(".asking") {
                    positive_id(id).map(Self::BotAsking)
                } else if let Some(id) = rest.strip_suffix(".permissions") {
                    positive_id(id).map(Self::BotPermissions)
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
            Self::BotAi(bot)
            | Self::BotImages(bot)
            | Self::BotApprovals(bot)
            | Self::BotLearning(bot)
            | Self::BotAsking(bot)
            | Self::BotPermissions(bot) => bot,
            _ => 0,
        }
    }

    fn max_bytes(self) -> usize {
        match self {
            Self::Telemetry
            | Self::Switch
            | Self::AiDefault
            | Self::FirstSignIn
            | Self::BotAsking(_) => MAX_SMALL_BYTES,
            Self::AiHelper => MAX_HELPER_BYTES,
            Self::BotAi(_) => MAX_BOT_AI_BYTES,
            Self::BotImages(_) => MAX_IMAGES_BYTES,
            Self::BotApprovals(_) => MAX_APPROVALS_BYTES,
            Self::BotLearning(_) => MAX_LEARNING_BYTES,
            Self::BotPermissions(_) => MAX_PERMISSIONS_BYTES,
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
            Self::Telemetry | Self::Switch => Value::Bool(value.as_bool().ok_or(Fault::Invalid)?),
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
            Self::BotImages(_) => {
                let painters = typed_painters(value)?;
                painters.validate()?;
                canonical(&painters)?
            }
            Self::BotApprovals(_) => canonical(&typed::<Approvals>(value)?)?,
            Self::BotLearning(_) => canonical(&typed_learning(value)?)?,
            Self::BotAsking(_) => canonical(&typed::<Asking>(value)?)?,
            Self::BotPermissions(_) => canonical(&typed_permissions(value)?)?,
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

/// Both writes and stored choices require the full object, never a positional array.
fn typed_learning(value: &Value) -> Result<Learning, Fault> {
    if !value.is_object() {
        return Err(Fault::Invalid);
    }
    let learning: Learning = typed(value)?;
    if !SKILL_STEPS.contains(&learning.skill_steps)
        || !(0..=23).contains(&learning.dream_hour)
        || learning.dream_zone.parse::<chrono_tz::Tz>().is_err()
    {
        return Err(Fault::Invalid);
    }
    Ok(learning)
}

/// Only an object with no field its mode does not have, which serde does not
/// check for a mode without fields.
fn typed_painters(value: &Value) -> Result<Painters, Fault> {
    let painters: Painters = typed(value)?;
    if canonical(&painters)? == *value {
        Ok(painters)
    } else {
        Err(Fault::Invalid)
    }
}

/// Only an object: a derived struct would also read `[true]` as a grant.
fn typed_permissions(value: &Value) -> Result<Permissions, Fault> {
    if !value.is_object() {
        return Err(Fault::Invalid);
    }
    typed(value)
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
/// by the sponsor it names (`Forbidden` otherwise), and `bot.<id>.ai`,
/// `bot.<id>.images`, `bot.<id>.approvals`, `bot.<id>.learning`,
/// `bot.<id>.asking`, and `bot.<id>.permissions` only for an existing bot.
/// `ai.first_sign_in` is the engine's own and `Invalid` here.
///
/// A `bot.<id>.learning` that turns `memory`, `dream`, or `skills` restarts
/// the affected reviews, and a `bot.<id>.permissions` that does not keep
/// `manage` on closes the bot's pending `/manage` requests (see the module
/// docs).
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
    if matches!(parsed, Key::AiDefault | Key::BotAi(_) | Key::BotImages(_)) {
        lock_ai(tx).await?;
    }
    if parsed == Key::Mcp {
        lock_mcp(tx).await?;
    }
    if let Key::BotApprovals(bot) | Key::BotLearning(bot) = parsed {
        lock_learning(tx, bot).await?;
    }
    lock_writer(tx, device).await?;
    match parsed {
        Key::Channels if value["sponsor"].as_i64() != Some(device) => {
            return Err(Fault::Forbidden);
        }
        Key::BotAi(bot)
        | Key::BotImages(bot)
        | Key::BotApprovals(bot)
        | Key::BotLearning(bot)
        | Key::BotAsking(bot)
        | Key::BotPermissions(bot) => {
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
    let restart = match parsed {
        Key::BotLearning(bot) => Some(Restart::between(tx, bot, &value).await?),
        _ => None,
    };
    // Lock the key before reading: even the first write can revoke a grant,
    // and there is no row to lock until then. See `permissions_in`.
    let revoked = match parsed {
        Key::BotPermissions(bot) => {
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                .bind(key)
                .execute(&mut **tx)
                .await?;
            let kept = effective_permissions(read_in(tx, key).await?).is_ok_and(|old| {
                old.manage && typed_permissions(&value).is_ok_and(|new| new.manage)
            });
            (!kept).then_some(bot)
        }
        _ => None,
    };
    let sql = if first_only {
        "INSERT INTO croffle.settings (key, value, updated_by) VALUES ($1, $2, $3) \
         ON CONFLICT (workspace_id, key) DO NOTHING"
    } else {
        "INSERT INTO croffle.settings (key, value, updated_by) VALUES ($1, $2, $3) \
         ON CONFLICT (workspace_id, key) DO UPDATE SET value = EXCLUDED.value, \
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
        if let Some(restart) = &restart {
            restart.hold(tx).await?;
        }
        if let Some(bot) = revoked {
            approvals::revoke_manage(tx, bot).await?;
        }
        let event = events::append_in(tx, device, event).await?;
        if let Some(restart) = &restart {
            restart.at(tx, event.cursor).await?;
        }
    }
    Ok(written)
}

/// Reviews that restart on a switch, and any change of Dream's local clock.
struct Restart {
    bot: i64,
    memory: bool,
    dream: bool,
    skills: bool,
    zone_change: Option<(String, String)>,
}

impl Restart {
    /// What storing the valid `new` for `bot` switches. A stored value that
    /// does not parse switched everything off, so any new one restarts all.
    async fn between(
        tx: &mut Transaction<'_, Postgres>,
        bot: i64,
        new: &Value,
    ) -> Result<Self, Fault> {
        let new: Learning = typed(new)?;
        // PostgreSQL's zone database can differ from chrono-tz's. Dream
        // uses the database clock, so the exact name must work in both.
        let known: bool = sqlx::query_scalar("SELECT croffle.schedule_zone($1)")
            .bind(&new.dream_zone)
            .fetch_one(&mut **tx)
            .await?;
        if !known {
            return Err(Fault::Invalid);
        }
        let stored = current(tx, &learning_key(bot)).await?;
        let old = effective_learning(stored.map(|(value, _)| value)).ok();
        let memory = old.as_ref().is_none_or(|old| old.memory != new.memory);
        Ok(Self {
            bot,
            memory,
            dream: memory || old.as_ref().is_some_and(|old| old.dream != new.dream),
            skills: old.as_ref().is_none_or(|old| old.skills != new.skills),
            zone_change: old
                .filter(|old| old.dream_zone != new.dream_zone)
                .map(|old| (old.dream_zone, new.dream_zone)),
        })
    }

    /// Creates the missing positions and locks all of them until `tx` ends.
    /// Comes before the event log's lock: the memory cleanup waits for that
    /// lock while it holds its bot's position, and a chat turn does while it
    /// holds the session a new position refers to.
    async fn hold(&self, tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
        if self.memory {
            sqlx::query(
                "INSERT INTO croffle.idle_reviews (bot_id) VALUES ($1) \
                 ON CONFLICT (workspace_id, bot_id) DO UPDATE SET attempts = 0",
            )
            .bind(self.bot)
            .execute(&mut **tx)
            .await?;
        }
        if self.dream {
            // Cancel outstanding retries as well as the claim. An off/on
            // cycle cannot spend an already reserved day again.
            sqlx::query(
                "INSERT INTO croffle.dream_reviews (bot_id) VALUES ($1) \
                 ON CONFLICT (workspace_id, bot_id) DO UPDATE \
                 SET claim = NULL, claim_expires = NULL, retry_at = NULL, \
                     window_start_ms = NULL, ideas = '{}', ideas_until = NULL",
            )
            .bind(self.bot)
            .execute(&mut **tx)
            .await?;
        }
        if let Some((from, to)) = &self.zone_change {
            // Today remains today and a past reservation remains past, even
            // across the date line. A running review keeps its lease.
            sqlx::query(
                "UPDATE croffle.dream_reviews SET last_day = last_day + \
                    ((statement_timestamp() AT TIME ZONE $3)::date - \
                     (statement_timestamp() AT TIME ZONE $2)::date) \
                 WHERE bot_id = $1 AND last_day IS NOT NULL",
            )
            .bind(self.bot)
            .bind(from)
            .bind(to)
            .execute(&mut **tx)
            .await?;
        }
        if self.skills {
            sqlx::query(concat!(
                "INSERT INTO croffle.skill_reviews (session_id, cursor, seen) \
                 SELECT s.id, 0, 0 FROM croffle.sessions s WHERE s.bot_id = $1 AND ",
                learnable!("s"),
                " ORDER BY s.id ON CONFLICT (workspace_id, session_id) DO UPDATE SET attempts = 0",
            ))
            .bind(self.bot)
            .execute(&mut **tx)
            .await?;
        }
        Ok(())
    }

    /// Moves the positions to `cursor`, the event of the change, and takes
    /// them from any running review.
    async fn at(&self, tx: &mut Transaction<'_, Postgres>, cursor: i64) -> Result<(), Fault> {
        if self.memory {
            sqlx::query(
                "UPDATE croffle.idle_reviews \
                 SET cursor = $2, seen = $2, since = $2, seen_at = now(), attempts = 0, \
                     retry_at = NULL, claim = NULL, claim_expires = NULL \
                 WHERE bot_id = $1",
            )
            .bind(self.bot)
            .bind(cursor)
            .execute(&mut **tx)
            .await?;
        }
        if self.dream {
            sqlx::query(
                "UPDATE croffle.dream_reviews SET cursor = $2, since = $2 WHERE bot_id = $1",
            )
            .bind(self.bot)
            .bind(cursor)
            .execute(&mut **tx)
            .await?;
        }
        if self.skills {
            sqlx::query(
                "UPDATE croffle.skill_reviews r \
                 SET cursor = $2, seen = $2, since = $2, steps = 0, attempts = 0, \
                     retry_at = NULL, claim = NULL, claim_expires = NULL \
                 FROM croffle.sessions s WHERE s.id = r.session_id AND s.bot_id = $1",
            )
            .bind(self.bot)
            .bind(cursor)
            .execute(&mut **tx)
            .await?;
        }
        Ok(())
    }
}

/// Holds off a revocation of `device` until `tx` ends. `Unauthorized`
/// unless it is an active paired device, `Forbidden` for a node.
pub async fn lock_writer(tx: &mut Transaction<'_, Postgres>, device: i64) -> Result<(), Fault> {
    let node: bool =
        sqlx::query_scalar("SELECT kind = 'node' FROM croffle.devices WHERE id = $1 FOR SHARE")
            .bind(device)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(Fault::Unauthorized)?;
    if node { Err(Fault::Forbidden) } else { Ok(()) }
}

/// Takes the AI choice lock until `tx` ends. Every [`put`] of `ai.default`
/// or `bot.<id>.ai` takes it first, so once this returns, every earlier
/// write of them has committed and no other transaction writes one before
/// `tx` ends. Lock order: AI account rows (and the `ai.first_sign_in` row
/// of [`mark_first_sign_in`], which no holder of this lock waits for),
/// then this, then the writing device's row, the rows of these keys, and
/// the event log. Creating a bot holds the roster lock before all of these,
/// so no holder of one of them may wait for the roster. Under it, read
/// these keys with [`current`]; never lock their rows before it (no
/// [`read_in`] of them).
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

/// Takes the learning lock of `bot` until `tx` ends. Every [`put`] of its
/// [`Learning`] or [`Approvals`] takes it first, so what
/// [`learning`] and [`approvals_in`] read under it stays true until `tx`
/// ends. Lock order: this before every row and the event log.
pub async fn lock_learning(tx: &mut Transaction<'_, Postgres>, bot: i64) -> Result<(), Fault> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('learning ' || $1::bigint, 0))")
        .bind(bot)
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
        "INSERT INTO croffle.settings (key, value) VALUES ($1, $2) ON CONFLICT (workspace_id, key) DO NOTHING",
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
         ON CONFLICT (workspace_id, key) DO NOTHING",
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

/// The effective approvals of `bot`: its stored ones, else
/// [`Approvals::fallback`] with the supplied mode. Read fresh on each call,
/// so a change applies to the next gated action.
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

/// [`approvals`] inside `tx`, stable until it ends under [`lock_learning`].
pub async fn approvals_in(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    fallback: ApprovalMode,
) -> Result<Approvals, Fault> {
    let stored = current(tx, &approvals_key(bot)).await?;
    effective(stored.map(|(value, _)| value), fallback)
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

/// What `bot` learns on its own: its stored choice, else the default.
/// `Unavailable` for a stored value that is not valid, so a damaged row
/// never turns learning on.
pub async fn learning(db: impl PgExecutor<'_>, bot: i64) -> Result<Learning, Fault> {
    let stored = sqlx::query_scalar("SELECT value FROM croffle.settings WHERE key = $1")
        .bind(learning_key(bot))
        .fetch_optional(db)
        .await?;
    effective_learning(stored)
}

/// What every bot learns on its own in ID order, as [`learning`] answers it
/// for each, in one query.
pub async fn every_learning(pool: &PgPool) -> Result<Vec<(i64, Learning)>, Fault> {
    let rows: Vec<(i64, Option<Value>)> = sqlx::query_as(
        "SELECT b.id, s.value FROM croffle.bots b \
         LEFT JOIN croffle.settings s ON s.key = 'bot.' || b.id || '.learning' \
         ORDER BY b.id",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(bot, stored)| Ok((bot, effective_learning(stored)?)))
        .collect()
}

/// The `stored` choice, else the default; `Unavailable` for a stored value
/// that is not valid.
fn effective_learning(stored: Option<Value>) -> Result<Learning, Fault> {
    let Some(value) = stored else {
        return Ok(Learning::default());
    };
    typed_learning(&value).map_err(|_| Fault::Unavailable)
}

/// Which accounts make the pictures of `bot`: its stored choice, else the
/// default. `Unavailable` for a stored value that is not valid.
pub async fn painters(db: impl PgExecutor<'_>, bot: i64) -> Result<Painters, Fault> {
    let stored = sqlx::query_scalar("SELECT value FROM croffle.settings WHERE key = $1")
        .bind(images_key(bot))
        .fetch_optional(db)
        .await?;
    effective_painters(stored)
}

/// Which accounts make every bot's pictures in ID order, as [`painters`]
/// answers it for each, in one query.
pub async fn every_painters(pool: &PgPool) -> Result<Vec<(i64, Painters)>, Fault> {
    let rows: Vec<(i64, Option<Value>)> = sqlx::query_as(
        "SELECT b.id, s.value FROM croffle.bots b \
         LEFT JOIN croffle.settings s ON s.key = 'bot.' || b.id || '.images' \
         ORDER BY b.id",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(bot, stored)| Ok((bot, effective_painters(stored)?)))
        .collect()
}

/// The `stored` choice, else the default; `Unavailable` for a stored value
/// that is not valid.
fn effective_painters(stored: Option<Value>) -> Result<Painters, Fault> {
    stored.map_or(Ok(Painters::default()), |value| {
        typed_painters(&value).map_err(|_| Fault::Unavailable)
    })
}

/// How often `bot` asks the user: its stored choice, else the default.
/// `Unavailable` for a stored value that is not valid.
pub async fn asking(db: impl PgExecutor<'_>, bot: i64) -> Result<Asking, Fault> {
    let stored = sqlx::query_scalar("SELECT value FROM croffle.settings WHERE key = $1")
        .bind(asking_key(bot))
        .fetch_optional(db)
        .await?;
    effective_asking(stored)
}

/// How often every bot asks the user in ID order, as [`asking`] answers it
/// for each, in one query.
pub async fn every_asking(pool: &PgPool) -> Result<Vec<(i64, Asking)>, Fault> {
    let rows: Vec<(i64, Option<Value>)> = sqlx::query_as(
        "SELECT b.id, s.value FROM croffle.bots b \
         LEFT JOIN croffle.settings s ON s.key = 'bot.' || b.id || '.asking' \
         ORDER BY b.id",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(bot, stored)| Ok((bot, effective_asking(stored)?)))
        .collect()
}

/// The `stored` choice, else the default; `Unavailable` for a stored value
/// that is not valid.
fn effective_asking(stored: Option<Value>) -> Result<Asking, Fault> {
    stored.map_or(Ok(Asking::default()), |value| {
        Asking::deserialize(value).map_err(|_| Fault::Unavailable)
    })
}

/// What `bot` may ask for: its stored choice or the default. `Unavailable`
/// for a stored value that is not valid, so a damaged row grants nothing.
pub async fn permissions(db: impl PgExecutor<'_>, bot: i64) -> Result<Permissions, Fault> {
    let stored = sqlx::query_scalar("SELECT value FROM croffle.settings WHERE key = $1")
        .bind(permissions_key(bot))
        .fetch_optional(db)
        .await?;
    effective_permissions(stored)
}

/// [`permissions`] inside `tx`: whatever it grants stays granted until `tx`
/// ends. Lock the key against [`put`] even for a grant by default. Read in
/// a separate statement to see any write we waited for.
pub async fn permissions_in(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
) -> Result<Permissions, Fault> {
    let key = permissions_key(bot);
    sqlx::query("SELECT pg_advisory_xact_lock_shared(hashtextextended($1, 0))")
        .bind(&key)
        .execute(&mut **tx)
        .await?;
    let stored = sqlx::query_scalar("SELECT value FROM croffle.settings WHERE key = $1")
        .bind(key)
        .fetch_optional(&mut **tx)
        .await?;
    effective_permissions(stored)
}

/// What every bot may ask for in ID order, as [`permissions`] answers it
/// for each, in one query.
pub async fn every_permissions(pool: &PgPool) -> Result<Vec<(i64, Permissions)>, Fault> {
    let rows: Vec<(i64, Option<Value>)> = sqlx::query_as(
        "SELECT b.id, s.value FROM croffle.bots b \
         LEFT JOIN croffle.settings s ON s.key = 'bot.' || b.id || '.permissions' \
         ORDER BY b.id",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(bot, stored)| Ok((bot, effective_permissions(stored)?)))
        .collect()
}

/// The `stored` choice, else [`Permissions::default`]; `Unavailable` for a stored
/// value that is not valid.
fn effective_permissions(stored: Option<Value>) -> Result<Permissions, Fault> {
    stored.map_or(Ok(Permissions::default()), |value| {
        typed_permissions(&value).map_err(|_| Fault::Unavailable)
    })
}

/// `stored` approvals, else [`Approvals::fallback`] of `fallback`;
/// `Unavailable` for a stored value that does not parse.
fn effective(stored: Option<Value>, fallback: ApprovalMode) -> Result<Approvals, Fault> {
    let Some(mut stored) = stored else {
        return Ok(Approvals::fallback(fallback));
    };
    // Stored before `manage` existed.
    if let Value::Object(modes) = &mut stored
        && !modes.contains_key("manage")
    {
        let automatic = modes.values().all(|mode| mode == "auto");
        // Before both MCP kinds, too, when `commands` decided MCP use. With
        // only one of them the value is damaged, not old.
        if !modes.contains_key("mcp")
            && !modes.contains_key("mcp_setup")
            && let Some(commands) = modes.get("commands").cloned()
        {
            modes.insert("mcp".to_owned(), commands);
            modes.insert("mcp_setup".to_owned(), "manual".into());
        }
        let mode = if automatic { "auto" } else { "manual" };
        modes.insert("manage".to_owned(), mode.into());
    }
    Approvals::deserialize(stored).map_err(|_| Fault::Unavailable)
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

    /// Whatever a stored policy lacks widens nothing: `manage` is automatic
    /// only where everything the user stored is.
    #[test]
    fn approvals_stored_before_manage_existed_keep_what_was_chosen() {
        const FIRST: [&str; 7] = [
            "commands",
            "computer",
            "channels",
            "soul",
            "skills",
            "schedules",
            "bots",
        ];
        let read = |kinds: &[&str], manual: &str| {
            let stored: serde_json::Map<String, Value> = kinds
                .iter()
                .map(|kind| {
                    let mode = if *kind == manual { "manual" } else { "auto" };
                    ((*kind).to_owned(), mode.into())
                })
                .collect();
            effective(Some(stored.into()), ApprovalMode::Auto)
        };
        let nine = [&FIRST[..], &["mcp", "mcp_setup"]].concat();
        for kinds in [&FIRST[..], &nine] {
            assert_eq!(
                read(kinds, "").expect("approvals").manage,
                ApprovalMode::Auto
            );
            for kind in kinds {
                let read = read(kinds, kind).expect("approvals");
                assert_eq!(read.manage, ApprovalMode::Manual, "{kind}");
            }
        }
        // Not chosen by anyone, so it does not count.
        let seven = read(&FIRST, "").expect("approvals");
        assert_eq!(seven.mcp_setup, ApprovalMode::Manual);

        let ten = [&nine[..], &["manage"]].concat();
        assert_eq!(
            read(&ten, "commands").expect("approvals").manage,
            ApprovalMode::Auto
        );
        for damaged in [
            &ten[1..],
            &[],
            &[&FIRST[..], &["mcp"]].concat(),
            &["manage"],
        ] {
            assert_eq!(read(damaged, ""), Err(Fault::Unavailable), "{damaged:?}");
        }
        let without_mcp = [&FIRST[..], &["manage"]].concat();
        assert_eq!(read(&without_mcp, ""), Err(Fault::Unavailable));
    }

    #[test]
    fn only_registered_keys_in_canonical_spelling_parse() {
        assert_eq!(Key::parse("telemetry"), Ok(Key::Telemetry));
        assert_eq!(Key::parse("notifications.security"), Ok(Key::Switch));
        assert_eq!(Key::parse("chats.hidden"), Ok(Key::Switch));
        assert_eq!(Key::parse(AUTO_ORGANIZE), Ok(Key::Switch));
        assert_eq!(Key::parse("ai.default"), Ok(Key::AiDefault));
        assert_eq!(Key::parse("ai.helper"), Ok(Key::AiHelper));
        assert_eq!(Key::parse("ai.first_sign_in"), Ok(Key::FirstSignIn));
        assert_eq!(Key::parse("channels"), Ok(Key::Channels));
        assert_eq!(Key::parse("bot.1.ai"), Ok(Key::BotAi(1)));
        assert_eq!(Key::parse(&bot_key(i64::MAX)), Ok(Key::BotAi(i64::MAX)));
        assert_eq!(
            Key::parse(&images_key(i64::MAX)),
            Ok(Key::BotImages(i64::MAX))
        );
        assert_eq!(Key::parse("bot.1.approvals"), Ok(Key::BotApprovals(1)));
        assert_eq!(
            Key::parse(&approvals_key(i64::MAX)),
            Ok(Key::BotApprovals(i64::MAX))
        );
        assert_eq!(Key::parse("bot.1.learning"), Ok(Key::BotLearning(1)));
        assert_eq!(Key::parse(&asking_key(1)), Ok(Key::BotAsking(1)));
        assert_eq!(
            Key::parse(&permissions_key(i64::MAX)),
            Ok(Key::BotPermissions(i64::MAX))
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
            "bot.0.images",
            "bot.01.images",
            "bot.1.images.x",
            "bot.1.image",
            "bot.images",
            "bot.0.approvals",
            "bot.01.approvals",
            "bot.-1.approvals",
            "bot..approvals",
            "bot.1.approvals.x",
            "bot.1.Approvals",
            "bot.1.approval",
            "bot.1.approvals.ai",
            "bot.approvals",
            "bot.0.learning",
            "bot.01.learning",
            "bot.1.learning.x",
            "bot.learning",
            "bot.0.asking",
            "bot.01.asking",
            "bot.1.asking.x",
            "bot.asking",
            "bot.0.permissions",
            "bot.01.permissions",
            "bot.1.permissions.x",
            "bot.1.permission",
            "bot.permissions",
            "unknown",
        ] {
            assert_eq!(Key::parse(bad), Err(Fault::Invalid), "{bad:?}");
        }
    }

    #[test]
    fn asking_is_one_of_three_modes() {
        for mode in ["autonomous", "balanced", "collaborative"] {
            let value = json!(mode);
            assert_eq!(Key::BotAsking(1).validate(&value), Ok(value.clone()));
        }
        for bad in [
            json!("Balanced"),
            json!(""),
            json!(null),
            json!(true),
            json!({"mode": "balanced"}),
        ] {
            let refused = Key::BotAsking(1).validate(&bad);
            assert_eq!(refused, Err(Fault::Invalid), "{bad}");
        }
        assert_eq!(effective_asking(None), Ok(Asking::Balanced));
        assert_eq!(
            effective_asking(Some(json!("always"))),
            Err(Fault::Unavailable)
        );
    }

    #[test]
    fn picture_accounts_have_exactly_the_fields_of_their_mode() {
        let key = Key::BotImages(1);
        let chosen = |accounts: Value| json!({"mode": "chosen", "accounts": accounts});
        let longest: Vec<i64> = (0..MAX_PAINTERS as i64).map(|n| i64::MAX - n).collect();
        let largest = chosen(json!(longest));
        // `jsonb` adds a space after each `:` and `,`.
        let text = largest.to_string();
        let jsonb_text = text.len() + text.matches([':', ',']).count();
        assert!(jsonb_text <= MAX_IMAGES_BYTES, "{jsonb_text}");
        for value in [
            json!({"mode": "auto"}),
            json!({"mode": "off"}),
            chosen(json!([5, 3])),
            // What the removal of every chosen account leaves.
            chosen(json!([])),
            largest,
        ] {
            assert_eq!(key.validate(&value), Ok(value.clone()), "{value}");
        }
        let too_many: Vec<i64> = (1..=MAX_PAINTERS as i64 + 1).collect();
        for bad in [
            json!(null),
            json!("auto"),
            json!(["auto"]),
            json!(["chosen", [1]]),
            json!({}),
            json!({"accounts": [1]}),
            json!({"mode": "Auto"}),
            json!({"mode": "auto", "accounts": []}),
            json!({"mode": "off", "accounts": [1]}),
            json!({"mode": "chosen"}),
            json!({"mode": "chosen", "accounts": [1], "model": ""}),
            chosen(json!(null)),
            chosen(json!(1)),
            chosen(json!(["1"])),
            chosen(json!([1.5])),
            chosen(json!([0])),
            chosen(json!([-1])),
            chosen(json!([3, 5, 3])),
            chosen(json!(too_many)),
        ] {
            assert_eq!(key.validate(&bad), Err(Fault::Invalid), "{bad}");
        }
        assert_eq!(effective_painters(None), Ok(Painters::Auto));
        // Damaged: never read as another choice.
        assert_eq!(
            effective_painters(Some(json!({"mode": "chosen"}))),
            Err(Fault::Unavailable)
        );
    }

    #[test]
    fn only_absent_permissions_use_the_default() {
        assert_eq!(
            effective_permissions(None),
            Ok(Permissions { manage: true })
        );
        for manage in [false, true] {
            let value = json!({ "manage": manage });
            assert_eq!(Key::BotPermissions(1).validate(&value), Ok(value.clone()));
            assert_eq!(
                effective_permissions(Some(value)),
                Ok(Permissions { manage })
            );
        }
        for bad in [
            json!(true),
            json!(null),
            json!([true]),
            json!({}),
            json!({"manage": null}),
            json!({"manage": 1}),
            json!({"manage": "true"}),
            json!({"manage": true, "commands": true}),
        ] {
            let refused = Key::BotPermissions(1).validate(&bad);
            assert_eq!(refused, Err(Fault::Invalid), "{bad}");
            let damaged = effective_permissions(Some(bad.clone()));
            assert_eq!(damaged, Err(Fault::Unavailable), "{bad}");
        }
    }

    #[test]
    fn mcp_servers_name_the_engine_or_a_node_as_caller() {
        let entry = |url: &str, node: Option<Value>| {
            let mut server = json!({
                "id": "0".repeat(MCP_ID_DIGITS), "name": "Docs", "url": url, "bot_ids": null,
            });
            if let Some(node) = node {
                server["node_id"] = node;
            }
            json!({ "servers": [server] })
        };
        let ok = |value: Value| {
            assert_eq!(Key::Mcp.validate(&value), Ok(value.clone()), "{value}");
        };
        let bad = |value: Value| {
            assert_eq!(Key::Mcp.validate(&value), Err(Fault::Invalid), "{value}");
        };
        let longest = format!("stdio://{}", "a".repeat(MAX_MCP_ALIAS_BYTES));
        let too_long = format!("{longest}a");
        let figma = "http://127.0.0.1:3845/mcp";
        // A registration stored before nodes could call reads and writes
        // unchanged.
        ok(entry("https://mcp.example.com/mcp", None));
        for url in [
            figma,
            "http://localhost:3845/mcp",
            "http://[::1]:3845/mcp",
            "https://tools.internal/mcp",
            "https://mcp.example.com/",
            "stdio://a",
            "stdio://0-files_2",
            longest.as_str(),
        ] {
            ok(entry(url, Some(json!(7))));
        }
        for node in [json!(null), json!(0), json!(-1), json!("7"), json!(7.5)] {
            bad(entry(figma, Some(node)));
        }
        for url in [
            "stdio://",
            "stdio://Files",
            "stdio://-files",
            "stdio://_files",
            "stdio://files/x",
            "stdio://files?x",
            "stdio://f.s",
            "stdio:files",
            "STDIO://files",
            too_long.as_str(),
            "file:///usr/bin/files",
            "ws://127.0.0.1:3845/mcp",
            "127.0.0.1:3845/mcp",
            "http://127.0.0.1:3845",
            "http://127.0.0.1:80/mcp",
            "http://127.1:3845/mcp",
            "HTTP://localhost:3845/mcp",
            "http://LOCALHOST:3845/mcp",
            "http://localhost:3845/a/../mcp",
            "http://user@localhost:3845/mcp",
            "http://@localhost:3845/mcp",
            "http://localhost:3845/mcp?",
            "http://localhost:3845/mcp?a=b",
            "http://localhost:3845/mcp#",
            "http://localhost:3845/m cp",
            "http://localhost:3845/mcp\n",
        ] {
            bad(entry(url, Some(json!(7))));
        }
    }

    fn stdio_entry(stdio: &Value) -> Value {
        json!({ "servers": [{
            "id": "0".repeat(MCP_ID_DIGITS), "name": "Files", "stdio": stdio,
            "node_id": 7, "bot_ids": null,
        }]})
    }

    #[test]
    fn an_mcp_server_has_a_url_or_a_program_on_a_node() {
        let program = json!({ "command": "npx", "args": ["-y", "a b", ""] });
        let valid = stdio_entry(&program);
        assert_eq!(Key::Mcp.validate(&valid), Ok(valid.clone()));
        // Missing arguments are none, and stored as such.
        assert_eq!(
            Key::Mcp.validate(&stdio_entry(&json!({ "command": "npx" }))),
            Ok(stdio_entry(&json!({ "command": "npx", "args": [] })))
        );
        let with = |field: &str, value: Value| {
            let mut changed = valid.clone();
            changed["servers"][0][field] = value;
            changed
        };
        let without = |field: &str| {
            let mut changed = valid.clone();
            changed["servers"][0]
                .as_object_mut()
                .expect("server")
                .remove(field);
            changed
        };
        for bad in [
            without("node_id"),
            without("stdio"),
            with("stdio", json!(null)),
            with("url", json!(null)),
            with("url", json!("")),
            with("url", json!("stdio://files")),
            with("url", json!("http://127.0.0.1:3845/mcp")),
            stdio_entry(&json!({ "args": [] })),
            stdio_entry(&json!({ "command": "npx", "args": null })),
            stdio_entry(&json!({ "command": "npx", "args": "-y" })),
            stdio_entry(&json!({ "command": "npx", "args": [1] })),
            stdio_entry(&json!({ "command": "npx", "env": {} })),
        ] {
            assert_eq!(Key::Mcp.validate(&bad), Err(Fault::Invalid), "{bad}");
        }
    }

    #[test]
    fn mcp_programs_are_named_exactly() {
        let of = |command: &str, args: &[&str]| {
            McpStdio {
                command: command.to_owned(),
                args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            }
            .validate()
        };
        for command in [
            "npx",
            "uvx",
            "_x",
            "7z",
            "python3.12",
            "g++",
            "a-b_c",
            "/usr/bin/env",
            "/Applications/My App/bin/server",
            r"C:\Program Files\nodejs\node.exe",
            "d:/tools/server.exe",
        ] {
            assert_eq!(of(command, &[]), Ok(()), "{command:?}");
        }
        for command in [
            "",
            " ",
            " npx",
            "npx ",
            "/usr/bin/env ",
            "npx -y",
            "npx;id",
            "$SHELL",
            "~/server",
            "./server",
            "../server",
            "bin/server",
            r"bin\server",
            r"\\host\share\server",
            "C:server",
            "1:/server",
            "-y",
            ".server",
            "+x",
            "n\u{f6}de",
            "/usr/bin/a\nb",
            "/usr/bin/a\0b",
            "/usr/bin/a\u{202e}b",
        ] {
            assert_eq!(of(command, &[]), Err(Fault::Invalid), "{command:?}");
        }
        // Shell syntax and spaces are ordinary characters of an argument.
        assert_eq!(
            of("npx", &["", " a  b ", "$(id); `x` | *", "\"q\""]),
            Ok(())
        );
        for arg in ["a\nb", "a\tb", "a\0", "\u{7f}", "\u{202e}a", "\u{2066}a"] {
            assert_eq!(of("npx", &["ok", arg]), Err(Fault::Invalid), "{arg:?}");
        }
    }

    #[test]
    fn mcp_programs_are_bounded_and_the_largest_registry_fits() {
        let empty = McpStdio {
            command: "npx".to_owned(),
            args: vec![String::new(); MAX_MCP_ARGS],
        };
        assert_eq!(empty.validate(), Ok(()));
        let mut many = empty.clone();
        many.args.push(String::new());
        assert_eq!(many.validate(), Err(Fault::Invalid));

        // The bound counts bytes of JSON, so escapes and multibyte
        // characters count in full.
        let used = serde_json::to_vec(&empty).expect("serializes").len();
        let left = MAX_MCP_STDIO_BYTES - used;
        for (text, bytes) in [("a", 1), ("\\", 2), ("é", 2)] {
            let mut largest = empty.clone();
            largest.args[0] = text.repeat(left / bytes) + &"a".repeat(left % bytes);
            assert_eq!(largest.validate(), Ok(()), "{text}");
            largest.args[0].push('a');
            assert_eq!(largest.validate(), Err(Fault::Invalid), "{text}");
        }

        let mut largest = empty;
        largest.args[0] = "a".repeat(left);
        let bots: Vec<i64> = (0..MAX_MCP_BOTS as i64)
            .map(|n| i64::MAX - MAX_MCP_BOTS as i64 + n)
            .collect();
        let servers: Vec<Value> = (0..MAX_MCP_SERVERS)
            .map(|n| {
                json!({
                    "id": format!("{n:032x}"),
                    "name": format!("{n:02}{}", "\\".repeat(MAX_MCP_NAME_BYTES - 2)),
                    "stdio": largest,
                    "node_id": i64::MAX,
                    "bot_ids": bots,
                })
            })
            .collect();
        let registry = json!({ "servers": servers });
        assert_eq!(Key::Mcp.validate(&registry), Ok(registry.clone()));
        // `jsonb` adds a space after each `:` and `,`, none of which is
        // inside a string here.
        let text = registry.to_string();
        let jsonb_text = text.len() + text.matches([':', ',']).count();
        assert!(jsonb_text <= MAX_MCP_BYTES, "{jsonb_text}");
    }

    #[test]
    fn debug_output_never_shows_an_mcp_program() {
        let stdio = McpStdio {
            command: "/opt/private-tool".to_owned(),
            args: vec!["--root=/home/me".to_owned()],
        };
        assert_eq!(format!("{stdio:?}"), "McpStdio { .. }");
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
        for key in [Key::Telemetry, Key::Switch] {
            ok(key, json!(true));
            ok(key, json!(false));
            for value in [json!(null), json!(1), json!("true"), json!({})] {
                bad(key, value);
            }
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
                "mcp": mode, "mcp_setup": mode, "manage": mode,
            })
        };
        ok(approvals, all("auto"));
        ok(approvals, all("manual"));
        assert_eq!(
            canonical(&Approvals::fallback(ApprovalMode::Manual)).expect("serializes"),
            all("manual")
        );
        let mut mixed = all("auto");
        mixed["computer"] = json!("manual");
        mixed["bots"] = json!("manual");
        ok(approvals, mixed);
        let largest = serde_json::to_string(&all("manual")).expect("serializes");
        // `jsonb` adds a space after each `:` and `,`.
        assert!(largest.len() + 19 <= MAX_APPROVALS_BYTES, "{largest}");
        for field in [
            "commands",
            "computer",
            "channels",
            "soul",
            "skills",
            "schedules",
            "bots",
            "mcp",
            "mcp_setup",
            "manage",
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
        // What a client from before both MCP kinds sends is not completed.
        let mut old = all("auto");
        for field in ["mcp", "mcp_setup", "manage"] {
            old.as_object_mut().expect("object").remove(field);
        }
        for value in [
            extra,
            old,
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
