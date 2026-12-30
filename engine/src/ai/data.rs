//! AI accounts, and per bot the AI choice, the accounts that make its
//! pictures, the approvals, and what it learns on its own: metadata only.
//!
//! An account is a login profile of a vendor CLI: a private directory the
//! CLI keeps its own credentials in. `croffle.ai_accounts` stores only its
//! provider, label, random directory name, and last known login status, and
//! `croffle.ai_sessions` the provider session each chat session resumes per
//! account. The per-bot choice (`bot.<id>.ai`) and the engine default
//! (`ai.default`) live in [`crate::settings`]. A bot's choice is an ordered
//! list of steps, each an account with a model, tried first to last (see
//! [`choices`]), never empty. A bot without an AI account holds the sole
//! unbound step `{"provider":null,"account_id":null,"model":""}`, which
//! runs nothing: its chat gets no AI reply until an account is chosen. A bot
//! without its own choice follows the default: one automatic step of the
//! default provider with the CLI's default model, or the unbound step while
//! the default is JSON `null`.
//!
//! Routes (an active paired device only; bodies as in [`crate::api`]):
//!
//! - `GET /api/ai` answers `{"accounts":[{"id":n,"provider":"codex"|"claude",
//!   "label":"…","status":"unknown"|"signed_in"|"signed_out",
//!   "last_check":<Unix seconds>|null,"account_label":"…"|null}],
//!   "bots":[{"bot_id":n,"steps":[{"provider":"codex"|"claude"|null,
//!   "account_id":n|null,"model":"…","effort":"…","fast":true}]}]}`,
//!   accounts by ID, every bot with its effective steps (at least one);
//!   `effort` is absent for the CLI's default and `fast` when off.
//! - `POST /api/ai/accounts` `{"provider":"codex"|"claude","label":"…"}` adds
//!   an account without a login and answers `201 {"id":n}`. A label is
//!   trimmed, then 1 to 48 letters, digits, spaces, `.`, `_`, and `-`.
//! - `POST /api/ai/rename` `{"account_id":n,"label":"…"}` gives an account
//!   a new label, checked as above, and answers `{"ok":true}`. It changes
//!   metadata only, so it is allowed while the account is in use.
//! - `POST /api/ai/settings` `{"bot_id":n,"steps":[{"provider":"codex"|
//!   "claude","account_id":n|null,"model":"…","effort":"…","fast":true}]}`
//!   (a body of at most
//!   [`MAX_AI_SETTINGS_BYTES`](crate::http::MAX_AI_SETTINGS_BYTES)) sets a
//!   bot's steps and answers `{"ok":true}`. An empty model is the CLI's
//!   default. `effort` is optional, never `null`: absent for the CLI's
//!   default, else a level in the CLI's syntax
//!   ([`is_effort`](croffle_proto::is_effort)). `fast` is optional, never
//!   `null`, and `true` only with an explicit model; a step that turns it
//!   on (one not already stored with Fast mode for the same provider,
//!   account, and model) needs the CLI of its account to report that model
//!   with Fast mode (as `POST /api/ai/models` lists it), for an
//!   automatic step the CLI of the provider's first signed-in account; an
//!   account not signed in, unreported, or undiscoverable is `invalid`. Each
//!   step names an existing account of its provider; the same account may
//!   appear again with another model, never twice with the same one,
//!   whatever the efforts. `"account_id":null` means every account of the
//!   provider in ID order with that model, and is allowed only as the sole
//!   step; so is the unbound step, exactly as above. At least one and at
//!   most [`MAX_STEPS`](crate::settings::MAX_STEPS) steps; anything else
//!   is `invalid`. A concurrent change that drops a stored Fast mode this
//!   order relies on is `conflict`.
//! - `POST /api/ai/settings` `{"bot_id":n,"expected_steps":[…],
//!   "default_model":{"account_id":n,"model":"…"}}`, exactly these fields
//!   in place of `steps`, gives a bot that no signed-in account answers a
//!   first step, an empty model for the CLI's default. `expected_steps` are
//!   the effective steps the user saw, as `GET /api/ai` lists them. The
//!   saved steps stay behind the new one as fallbacks: the unbound step is
//!   dropped, and an automatic step becomes one step per account of its
//!   provider in ID order, with its model and effort but without Fast mode,
//!   which cannot be checked while they are signed out. Answers
//!   `{"ok":true,"steps":[…]}`, the whole saved order. An unknown account or
//!   bot, a malformed field, or more than
//!   [`MAX_STEPS`](crate::settings::MAX_STEPS) resulting steps is `invalid`;
//!   an account whose last known status is not signed in, effective steps
//!   other than `expected_steps`, or a step a signed-in account answers
//!   already is `conflict`.
//! - `POST /api/ai/remove` `{"account_id":n}` erases the account's profile
//!   directory, then its row, its provider sessions, and every step that
//!   names it, and answers `{"ok":true}`. An account in use by a run, a
//!   login, or a status check is `conflict`; a directory that cannot be
//!   erased keeps the account (`unavailable`). A bot whose steps all named
//!   it is left with the unbound step (no AI), never with more accounts than
//!   it chose. The accounts chosen for a bot's pictures lose it too, and an
//!   emptied choice stays one, without any account.
//! - `GET /api/ai/helper` answers `{"account_id":n|null,"model":"…"}`, the
//!   engine-wide helper that writes chat titles and organizes chats (module
//!   `ai::assist`): `null` with an empty model is Automatic, an empty model
//!   with an account the CLI's default. A choice is kept as it is while its
//!   account is signed out and after it was removed (the ID then names no
//!   listed account, and helper runs fail until another choice is saved);
//!   it never turns into Automatic or another account by itself.
//! - `POST /api/ai/helper` with the same body, both fields required, stores
//!   it and answers it. An unknown account, a model without an account, or
//!   a malformed model is `invalid`; an account whose last known status is
//!   not signed in is `conflict`.
//! - `GET /api/ai/images` answers `{"bots":[{"bot_id":n,"images":i}]}`, every
//!   bot in ID order with the accounts that make its pictures (see
//!   [`painting`]), `i` being `{"mode":"auto"}`,
//!   `{"mode":"chosen","accounts":[n]}`, or `{"mode":"off"}`: its stored
//!   `bot.<id>.images` (see [`settings::Painters`]), else `auto`. A chosen
//!   list is empty once all its accounts were removed. A stored value that is
//!   not valid is `unavailable`.
//! - `POST /api/ai/images` `{"bot_id":n,"images":i}` stores an existing bot's
//!   choice and answers `{"ok":true}`. `accounts` names 1 to
//!   [`MAX_PAINTERS`](crate::settings::MAX_PAINTERS) existing Codex accounts,
//!   signed in or not, each once, tried first to last. Anything else is
//!   `invalid`.
//! - `GET /api/ai/approvals` answers `{"bots":[{"bot_id":n,"approvals":
//!   {"commands":m,"computer":m,"channels":m,"soul":m,"skills":m,
//!   "schedules":m,"bots":m,"mcp":m,"mcp_setup":m,"manage":m}}]}`, every bot in ID
//!   order with its effective approvals, each `m` `"auto"` or `"manual"`:
//!   its stored `bot.<id>.approvals` (see [`settings::Approvals`]), else
//!   all ten default to `"auto"`.
//!   One stored before `mcp` and `mcp_setup` existed shows its `commands` as
//!   `mcp`, and `mcp_setup` manual; one stored before `manage` did shows it
//!   automatic only if all it stores is. A stored value that does not parse is
//!   `unavailable`, never shown as a laxer mode.
//! - `POST /api/ai/approvals` `{"bot_id":n,"approvals":{…}}` stores an
//!   existing bot's approvals, all ten fields required, and answers
//!   `{"ok":true}`; a missing, extra, or other value, or an unknown bot, is
//!   `invalid`. It is independent of the bot's AI choice and applies from
//!   the bot's next gated action on; pending approvals stay pending.
//! - `GET /api/ai/learning` answers `{"bots":[{"bot_id":n,"learning":
//!   {"memory":true,"skills":true,"skill_steps":10,"auto_enable":true,
//!   "dream":true,"dream_hour":3,"dream_zone":"UTC"}}]}`,
//!   every bot in ID order with its stored `bot.<id>.learning` (see
//!   [`settings::Learning`]), else these defaults. A stored value that is not
//!   valid is `unavailable`.
//! - `POST /api/ai/learning` `{"bot_id":n,"learning":{…}}` stores an
//!   existing bot's choice, all seven fields required, `skill_steps` an integer
//!   from 3 to 100 and `dream_hour` an integer from 0 to 23 in the IANA time
//!   zone `dream_zone`. It answers
//!   `{"ok":true}`; anything else is `invalid`. Turning a review off also
//!   stops it from writing and excludes turns before it is on again. Dream
//!   needs both `memory` and `dream`.
//! - `GET /api/ai/dreams` answers `{"bots":[{"bot_id":n,"ideas":["…"],
//!   "expires_at_ms":n}]}` for bots with unexpired ideas, in ID order.
//!   Expiry is Unix time in milliseconds. Only paired devices can read
//!   ideas; `/manage` has no operation for them.
//! - `POST /api/ai/dreams` acts on one visible idea by its `bot_id`, exact
//!   `idea` and `expires_at_ms`. See [`ideas`] for the paired device actions.
//! - `GET /api/ai/permissions` answers `{"bots":[{"bot_id":n,"permissions":
//!   {"manage":true}}]}`, every bot in ID order with its stored
//!   `bot.<id>.permissions` (see [`settings::Permissions`]), else `manage`
//!   on. A stored value that is not valid is `unavailable`, never shown
//!   as a grant.
//! - `POST /api/ai/permissions` `{"bot_id":n,"permissions":{"manage":b}}`
//!   stores what an existing bot may ask for and answers `{"ok":true}`;
//!   anything else is `invalid`. Turning `manage` off also closes the bot's
//!   pending `/manage` requests, for good; one already approved runs to its
//!   end. No `/manage` operation leads here: a bot cannot grant itself or
//!   another bot anything.
//!
//! The first sign-in of the engine (see [`login_succeeded`]) may switch an
//! untouched seeded default without a provider to the signed-in provider,
//! once: every later sign-in, and a first one that did not switch, leaves
//! the settings alone.

pub(crate) mod ideas;

use std::collections::HashSet;

use crate::db::PgPool;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};

use crate::api::{device, optional_object, read_json, read_json_within, respond};
use crate::documents::Unique;
use crate::http::{self, AppState};
use crate::settings::{self, Approvals, BotAi, Helper, Learning, Painters, Permissions, Step};
use crate::{Fault, guard};

/// Settings key of the engine-wide default provider.
const DEFAULT: &str = "ai.default";
/// Longest account label, in characters.
const MAX_LABEL: usize = 48;
/// Longest account name or email reported by a CLI, in characters.
const MAX_ACCOUNT_LABEL: usize = 254;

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
    fn stored(text: &str) -> Result<Self, Fault> {
        match text {
            "codex" => Ok(Self::Codex),
            "claude" => Ok(Self::Claude),
            _ => Err(Fault::Unavailable),
        }
    }
}

/// An account's login profile: the CLI and its directory name (32 random
/// lowercase hex characters, never derived from input).
#[derive(Debug, Clone)]
pub struct Profile {
    pub id: i64,
    pub provider: Provider,
    pub dir: String,
}

impl Profile {
    fn from_row((id, provider, dir): (i64, String, String)) -> Result<Self, Fault> {
        Ok(Self {
            id,
            provider: Provider::stored(&provider)?,
            dir,
        })
    }
}

/// Stores `initial` (`codex` or `claude`, or empty for none) as the default
/// provider unless a default exists already, so only a fresh database takes
/// it. `Invalid` for any other name.
pub async fn seed(pool: &PgPool, initial: &str) -> Result<(), Fault> {
    settings::seed_ai(pool, initial).await
}

/// One account a turn of a bot may try, with the model, effort, and speed
/// to ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    pub account_id: i64,
    pub provider: Provider,
    /// Empty for the CLI's default model.
    pub model: String,
    /// `None` for the CLI's default effort.
    pub effort: Option<String>,
    /// Fast mode as stored; a run asks for it only while the account's CLI
    /// reports it for the model.
    pub fast: bool,
    /// Zero-based index of the bot's step this attempt comes from; every
    /// account of an automatic step shares it.
    pub step: usize,
}

/// The AI a bot is created with: one account and one model, stored as the
/// sole step of its `bot.<id>.ai`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotModel {
    pub account_id: i64,
    /// Empty for the CLI's default model.
    pub model: String,
}

/// The attempts of `bot` in order, whatever the accounts' login status: one
/// per explicit step, and every current account of the provider in ID
/// order for an automatic step. Empty when the bot has no AI (the unbound
/// step runs no account). An account removed meanwhile may still appear;
/// [`profile`] then fails for it.
pub async fn choices(pool: &PgPool, bot: i64) -> Result<Vec<Attempt>, Fault> {
    let choice = choice(pool, bot).await?;
    let mut attempts = Vec::with_capacity(choice.steps.len());
    for (
        step,
        Step {
            provider,
            account_id,
            model,
            effort,
            fast,
        },
    ) in choice.steps.into_iter().enumerate()
    {
        let Some(provider) = provider else {
            continue;
        };
        match account_id {
            Some(account_id) => attempts.push(Attempt {
                account_id,
                provider,
                model,
                effort,
                fast,
                step,
            }),
            None => {
                let ids: Vec<i64> = sqlx::query_scalar(
                    "SELECT id FROM croffle.ai_accounts WHERE provider = $1 ORDER BY id",
                )
                .bind(provider.as_str())
                .fetch_all(pool)
                .await?;
                attempts.extend(ids.into_iter().map(|account_id| Attempt {
                    account_id,
                    provider,
                    model: model.clone(),
                    effort: effort.clone(),
                    fast,
                    step,
                }));
            }
        }
    }
    Ok(attempts)
}

/// The accounts that may make a picture for a bot, in the order they are tried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Painting {
    /// Switched off for the bot.
    Off,
    /// The Codex accounts its model order names, in that order, then every
    /// other one by ID; empty without any.
    Auto(Vec<i64>),
    /// Those the user chose and no other; empty once all of them are gone.
    Chosen(Vec<i64>),
}

impl Painting {
    pub(crate) fn accounts(&self) -> &[i64] {
        match self {
            Self::Off => &[],
            Self::Auto(accounts) | Self::Chosen(accounts) => accounts,
        }
    }

    /// Whether `account` draws with the CLI's own tool while it answers: only
    /// the first in order. It follows from the settings and the accounts there
    /// are, never from their limits or sign-ins, so that the tools of a chat
    /// change only with them.
    pub(crate) fn native(&self, account: i64) -> bool {
        self.accounts().first() == Some(&account)
    }
}

/// Which accounts make pictures for `bot`, whatever their login status.
pub(crate) async fn painting(pool: &PgPool, bot: i64) -> Result<Painting, Fault> {
    Ok(match settings::painters(pool, bot).await? {
        Painters::Off => Painting::Off,
        Painters::Chosen { accounts } => Painting::Chosen(accounts),
        Painters::Auto => {
            let every: Vec<i64> = sqlx::query_scalar(
                "SELECT id FROM croffle.ai_accounts WHERE provider = 'codex' ORDER BY id",
            )
            .fetch_all(pool)
            .await?;
            let mut accounts = Vec::with_capacity(every.len());
            let ordered = choices(pool, bot).await?.into_iter().map(|a| a.account_id);
            for id in ordered.chain(every.iter().copied()) {
                if every.contains(&id) && !accounts.contains(&id) {
                    accounts.push(id);
                }
            }
            Painting::Auto(accounts)
        }
    })
}

/// Whether `bot` has an AI: its effective choice names a provider, so it
/// is not left with the unbound step alone. Accounts are not looked at.
pub async fn connected(pool: &PgPool, bot: i64) -> Result<bool, Fault> {
    Ok(choice(pool, bot)
        .await?
        .steps
        .iter()
        .any(|step| step.provider.is_some()))
}

/// The effective choice of `bot`: its own, else the default's.
async fn choice(pool: &PgPool, bot: i64) -> Result<BotAi, Fault> {
    Ok(match stored(pool, bot).await? {
        Some(choice) => choice,
        None => BotAi::automatic(default(pool).await?),
    })
}

/// The profile of account `id`; [`Fault::Invalid`] when there is none.
pub async fn profile(pool: &PgPool, id: i64) -> Result<Profile, Fault> {
    let row: Option<(i64, String, String)> =
        sqlx::query_as("SELECT id, provider, dir FROM croffle.ai_accounts WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    Profile::from_row(row.ok_or(Fault::Invalid)?)
}

/// The accounts last known to be signed in, in ID order.
pub(super) async fn signed_in(pool: &PgPool) -> Result<Vec<Profile>, Fault> {
    let rows: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT id, provider, dir FROM croffle.ai_accounts \
         WHERE status = 'signed_in' ORDER BY id",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(Profile::from_row).collect()
}

/// The engine-wide helper as chosen, Automatic until one is. Its account
/// may be signed out or removed meanwhile. [`Fault::Unavailable`] for a
/// stored value that does not parse.
pub async fn helper(pool: &PgPool) -> Result<Helper, Fault> {
    match settings::get(pool, settings::HELPER).await? {
        Some(value) => serde_json::from_value(value).map_err(|_| Fault::Unavailable),
        None => Ok(Helper::default()),
    }
}

/// Records the login status of account `id` as checked now, with the
/// account name or email the CLI reported. A label is stored only while
/// signed in and only when it is plain text of at most 254 characters
/// without credential-shaped content. A signed-in check that reports no
/// label (for example `codex login status`) keeps the stored one; a
/// reported label that is not usable clears it, as does signing out.
/// [`Fault::Invalid`] when the account does not exist.
///
/// The first signed-in result of an account also records when it was
/// first signed in and uses up the engine's first sign-in (see
/// [`settings::mark_first_sign_in`]) without changing any choice; a
/// finished login records itself through [`login_succeeded`] instead.
pub async fn checked(
    pool: &PgPool,
    id: i64,
    signed_in: bool,
    label: Option<&str>,
) -> Result<(), Fault> {
    let keep = signed_in && label.is_none();
    let label = label.filter(|label| signed_in && account_label(label));
    let mut tx = pool.begin().await?;
    // Whether this check is the account's first signed-in one; the row
    // lock of the update keeps a concurrent check from also seeing it.
    let first: Option<bool> = sqlx::query_scalar(
        "UPDATE croffle.ai_accounts a SET status = $2, \
         account_label = CASE WHEN $4 THEN a.account_label ELSE $3 END, \
         signed_in_at = CASE WHEN $5 THEN coalesce(a.signed_in_at, now()) \
                        ELSE a.signed_in_at END, \
         last_check = now() \
         FROM (SELECT id, signed_in_at IS NULL AS unseen FROM croffle.ai_accounts \
               WHERE id = $1 FOR UPDATE) o \
         WHERE a.id = o.id RETURNING $5 AND o.unseen",
    )
    .bind(id)
    .bind(if signed_in { "signed_in" } else { "signed_out" })
    .bind(label)
    .bind(keep)
    .bind(signed_in)
    .fetch_optional(&mut *tx)
    .await?;
    match first {
        None => return Err(Fault::Invalid),
        // Every account with `signed_in_at` was counted already.
        Some(true) => {
            settings::mark_first_sign_in(&mut tx).await?;
        }
        Some(false) => {}
    }
    tx.commit().await?;
    crate::rpc::changes::publish(pool, croffle_proto::v1::RpcMethod::AiGet);
    Ok(())
}

/// Records that a login of `profile`, started by `device` from the chat of
/// `bot` if any, ended signed in, with the account name or email the CLI
/// reported (stored as [`checked`] does). Returns whether `ai.default`
/// changed, so the caller runs
/// [`Events::notify`](crate::events::Events::notify).
///
/// In the same transaction, the first sign-in of the engine (none recorded
/// before, by a login, a check, or a run, for any account) switches
/// `ai.default` to the profile's provider when all of these hold: `bot` is
/// an existing bot without its own choice, `ai.default` is still the
/// seeded `null` (no provider) that no device wrote (or absent), and
/// `device` is still an active paired device. The switch is a
/// [`settings::put`] by `device`, so it appends one `settings_changed`
/// event. Whatever it decides, the first sign-in is used up: a later
/// sign-in never switches, so an explicit choice around the first login is
/// never overridden.
///
/// Concurrent first sign-ins serialize on the stored first sign-in, and
/// the decision reads the settings under [`settings::lock_ai`], so a
/// choice saved at the same time either is seen or is saved after the
/// switch. [`Fault::Invalid`] when the account no longer exists.
pub async fn login_succeeded(
    pool: &PgPool,
    device: i64,
    bot: Option<i64>,
    profile: &Profile,
    label: Option<&str>,
) -> Result<bool, Fault> {
    let keep = label.is_none();
    let label = label.filter(|label| account_label(label));
    let mut tx = pool.begin().await?;
    let updated = sqlx::query(
        "UPDATE croffle.ai_accounts SET status = 'signed_in', \
         account_label = CASE WHEN $3 THEN account_label ELSE $2 END, \
         signed_in_at = coalesce(signed_in_at, now()), last_check = now() \
         WHERE id = $1 AND dir = $4",
    )
    .bind(profile.id)
    .bind(label)
    .bind(keep)
    .bind(&profile.dir)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(Fault::Invalid);
    }
    let first = settings::mark_first_sign_in(&mut tx).await?;
    let switched = match bot {
        Some(bot) if first => switch(&mut tx, device, bot, profile.provider).await?,
        _ => false,
    };
    tx.commit().await?;
    crate::rpc::changes::publish(pool, croffle_proto::v1::RpcMethod::AiGet);
    Ok(switched)
}

/// Whether the profile directory of account `id` may hold login data that
/// only a removal may erase: the account was signed in at some point, or
/// it predates the record of that (migration `0012`). A cancelled login
/// may clean up only a directory of which this is `false`.
/// [`Fault::Invalid`] when the account does not exist.
pub async fn keeps_profile(pool: &PgPool, id: i64) -> Result<bool, Fault> {
    sqlx::query_scalar(
        "SELECT signed_in_at IS NOT NULL OR legacy FROM croffle.ai_accounts WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or(Fault::Invalid)
}

#[derive(Serialize)]
struct Account {
    id: i64,
    provider: &'static str,
    label: String,
    status: String,
    last_check: Option<i64>,
    account_label: Option<String>,
}

#[derive(Serialize)]
struct BotChoice {
    bot_id: i64,
    #[serde(flatten)]
    choice: BotAi,
}

#[derive(Serialize)]
struct Listing {
    accounts: Vec<Account>,
    bots: Vec<BotChoice>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    provider: Provider,
    label: String,
}

#[derive(Serialize)]
struct Created {
    id: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choose {
    bot_id: i64,
    #[serde(default, deserialize_with = "settings::present")]
    steps: Option<Vec<Step>>,
    #[serde(default, deserialize_with = "settings::present")]
    expected_steps: Option<Vec<Step>>,
    #[serde(default, deserialize_with = "optional_object")]
    default_model: Option<BotModel>,
}

#[derive(Serialize)]
struct Chosen {
    ok: bool,
    #[serde(flatten)]
    choice: BotAi,
}

#[derive(Serialize)]
struct BotImages {
    bot_id: i64,
    images: Painters,
}

#[derive(Serialize)]
struct ImageListing {
    bots: Vec<BotImages>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetImages {
    bot_id: i64,
    /// Checked as [`Painters`] by [`store_painters`].
    images: Unique,
}

#[derive(Serialize)]
struct BotApprovals {
    bot_id: i64,
    approvals: Approvals,
}

#[derive(Serialize)]
struct ApprovalListing {
    bots: Vec<BotApprovals>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetApprovals {
    bot_id: i64,
    approvals: Approvals,
}

#[derive(Serialize)]
struct BotLearning {
    bot_id: i64,
    learning: Learning,
}

#[derive(Serialize)]
struct LearningListing {
    bots: Vec<BotLearning>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetLearning {
    bot_id: i64,
    /// Checked as an object by [`settings::put`], not a positional array.
    learning: Unique,
}

#[derive(Serialize, sqlx::FromRow)]
struct BotDreams {
    bot_id: i64,
    ideas: Vec<String>,
    expires_at_ms: i64,
}

#[derive(Serialize)]
struct DreamListing {
    bots: Vec<BotDreams>,
}

#[derive(Serialize)]
struct BotPermissions {
    bot_id: i64,
    permissions: Permissions,
}

#[derive(Serialize)]
struct PermissionListing {
    bots: Vec<BotPermissions>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetPermissions {
    bot_id: i64,
    /// Checked as a [`Permissions`] by [`settings::put`].
    permissions: Unique,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Remove {
    account_id: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rename {
    account_id: i64,
    label: String,
}

#[derive(Serialize)]
struct Done {
    ok: bool,
}

const DONE: Done = Done { ok: true };

/// `GET /api/ai`.
pub(crate) async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let listed = async {
        device(&state, &headers).await?;
        listing(&state.pool).await
    };
    match listed.await {
        Ok(listing) => respond(StatusCode::OK, &listing),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/ai/accounts`.
pub(crate) async fn create(State(state): State<AppState>, request: Request) -> Response {
    if let Err(fault) = device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let body: Create = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match add(&state.pool, body.provider, &body.label).await {
        Ok(id) => respond(StatusCode::CREATED, &Created { id }),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/ai/settings`.
pub(crate) async fn settings(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let body: Choose = match read_json_within(request, http::MAX_AI_SETTINGS_BYTES).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let Choose {
        bot_id,
        steps,
        expected_steps,
        default_model,
    } = body;
    let saved = match (steps, expected_steps, default_model) {
        (Some(steps), None, None) => choose(&state, device, bot_id, BotAi { steps })
            .await
            .map(|()| respond(StatusCode::OK, &DONE)),
        (None, Some(steps), Some(ai)) => {
            choose_default(&state.pool, device, bot_id, BotAi { steps }, ai)
                .await
                .map(|choice| respond(StatusCode::OK, &Chosen { ok: true, choice }))
        }
        _ => Err(Fault::Invalid),
    };
    match saved {
        Ok(response) => {
            state.events.notify();
            response
        }
        Err(fault) => http::fault(fault),
    }
}

/// `GET /api/ai/helper`.
pub(crate) async fn get_helper(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let found = async {
        device(&state, &headers).await?;
        helper(&state.pool).await
    };
    match found.await {
        Ok(helper) => respond(StatusCode::OK, &helper),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/ai/helper`.
pub(crate) async fn set_helper(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let body: Helper = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match store_helper(&state.pool, device, &body).await {
        Ok(()) => {
            state.events.notify();
            respond(StatusCode::OK, &body)
        }
        Err(fault) => http::fault(fault),
    }
}

/// `GET /api/ai/images`.
pub(crate) async fn images(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let listed = async {
        device(&state, &headers).await?;
        every_images(&state.pool).await
    };
    match listed.await {
        Ok(listing) => respond(StatusCode::OK, &listing),
        Err(fault) => http::fault(fault),
    }
}

/// What [`images`] answers.
pub(crate) async fn every_images(pool: &PgPool) -> Result<impl Serialize, Fault> {
    let rows = settings::every_painters(pool).await?;
    let bots = rows
        .into_iter()
        .map(|(bot_id, images)| BotImages { bot_id, images })
        .collect();
    Ok(ImageListing { bots })
}

/// `POST /api/ai/images`.
pub(crate) async fn set_images(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let SetImages {
        bot_id,
        images: Unique(images),
    } = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match store_painters(&state.pool, device, bot_id, &images).await {
        Ok(()) => {
            state.events.notify();
            respond(StatusCode::OK, &DONE)
        }
        Err(fault) => http::fault(fault),
    }
}

/// `GET /api/ai/approvals`.
pub(crate) async fn approvals(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let listed = async {
        device(&state, &headers).await?;
        every_approvals(&state).await
    };
    match listed.await {
        Ok(listing) => respond(StatusCode::OK, &listing),
        Err(fault) => http::fault(fault),
    }
}

/// What [`approvals`] answers.
pub(crate) async fn every_approvals(state: &AppState) -> Result<impl Serialize, Fault> {
    let rows = settings::every_approvals(&state.pool, state.chat.approval_default()).await?;
    let bots = rows
        .into_iter()
        .map(|(bot_id, approvals)| BotApprovals { bot_id, approvals })
        .collect();
    Ok(ApprovalListing { bots })
}

/// `POST /api/ai/approvals`.
pub(crate) async fn set_approvals(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let body: SetApprovals = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let key = settings::approvals_key(body.bot_id);
    match store(&state.pool, device, &key, &body.approvals).await {
        Ok(()) => {
            state.events.notify();
            respond(StatusCode::OK, &DONE)
        }
        Err(fault) => http::fault(fault),
    }
}

/// `GET /api/ai/learning`.
pub(crate) async fn learning(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let listed = async {
        device(&state, &headers).await?;
        every_learning(&state.pool).await
    };
    match listed.await {
        Ok(listing) => respond(StatusCode::OK, &listing),
        Err(fault) => http::fault(fault),
    }
}

/// What [`learning`] answers.
pub(crate) async fn every_learning(pool: &PgPool) -> Result<impl Serialize, Fault> {
    let rows = settings::every_learning(pool).await?;
    let bots = rows
        .into_iter()
        .map(|(bot_id, learning)| BotLearning { bot_id, learning })
        .collect();
    Ok(LearningListing { bots })
}

/// `POST /api/ai/learning`.
pub(crate) async fn set_learning(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let SetLearning {
        bot_id,
        learning: Unique(learning),
    } = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let key = settings::learning_key(bot_id);
    match store(&state.pool, device, &key, &learning).await {
        Ok(()) => {
            state.events.notify();
            respond(StatusCode::OK, &DONE)
        }
        Err(fault) => http::fault(fault),
    }
}

/// `GET /api/ai/dreams`.
pub(crate) async fn dreams(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let listed = async {
        device(&state, &headers).await?;
        let bots = sqlx::query_as(
            "SELECT bot_id, ideas, expires_at_ms FROM croffle.current_dream_ideas ORDER BY bot_id",
        )
        .fetch_all(&state.pool)
        .await?;
        Ok(DreamListing { bots })
    };
    match listed.await {
        Ok(listing) => respond(StatusCode::OK, &listing),
        Err(fault) => http::fault(fault),
    }
}

/// `GET /api/ai/permissions`.
pub(crate) async fn permissions(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let listed = async {
        device(&state, &headers).await?;
        settings::every_permissions(&state.pool).await
    };
    match listed.await {
        Ok(rows) => {
            let bots = rows
                .into_iter()
                .map(|(bot_id, permissions)| BotPermissions {
                    bot_id,
                    permissions,
                })
                .collect();
            respond(StatusCode::OK, &PermissionListing { bots })
        }
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/ai/permissions`.
pub(crate) async fn set_permissions(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let SetPermissions {
        bot_id,
        permissions: Unique(permissions),
    } = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let key = settings::permissions_key(bot_id);
    match store(&state.pool, device, &key, &permissions).await {
        Ok(()) => {
            state.events.notify();
            respond(StatusCode::OK, &DONE)
        }
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/ai/rename`.
pub(crate) async fn rename(State(state): State<AppState>, request: Request) -> Response {
    if let Err(fault) = device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let body: Rename = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match relabel(&state.pool, body.account_id, &body.label).await {
        Ok(()) => respond(StatusCode::OK, &DONE),
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/ai/remove`.
pub(crate) async fn remove(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let body: Remove = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match erase(&state, device, body.account_id).await {
        Ok(changed) => {
            if changed {
                state.events.notify();
            }
            respond(StatusCode::OK, &DONE)
        }
        Err(fault) => http::fault(fault),
    }
}

/// What [`list`] answers.
pub(crate) async fn listing(pool: &PgPool) -> Result<impl Serialize, Fault> {
    type Row = (i64, String, String, String, Option<i64>, Option<String>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, provider, label, status, \
                floor(extract(epoch FROM last_check))::bigint, account_label \
         FROM croffle.ai_accounts ORDER BY id",
    )
    .fetch_all(pool)
    .await?;
    let accounts = rows
        .into_iter()
        .map(|(id, provider, label, status, last_check, account_label)| {
            Ok(Account {
                id,
                provider: Provider::stored(&provider)?.as_str(),
                label,
                status,
                last_check,
                account_label,
            })
        })
        .collect::<Result<_, Fault>>()?;
    let default = default(pool).await?;
    let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM croffle.bots ORDER BY id")
        .fetch_all(pool)
        .await?;
    let mut bots = Vec::with_capacity(ids.len());
    for bot_id in ids {
        let choice = stored(pool, bot_id)
            .await?
            .unwrap_or_else(|| BotAi::automatic(default));
        bots.push(BotChoice { bot_id, choice });
    }
    Ok(Listing { accounts, bots })
}

/// Stores `value` under `key`; `Invalid` when the key names no possible bot.
async fn store(pool: &PgPool, device: i64, key: &str, value: &impl Serialize) -> Result<(), Fault> {
    let value = serde_json::to_value(value).map_err(|_| Fault::Unavailable)?;
    let mut tx = pool.begin().await?;
    settings::put(&mut tx, device, key, &value, false).await?;
    tx.commit().await?;
    Ok(())
}

/// Stores `images`, the JSON of a [`Painters`], as the choice of `bot`;
/// `Invalid` unless every chosen account, at least one, is a Codex account.
async fn store_painters(
    pool: &PgPool,
    device: i64,
    bot: i64,
    images: &serde_json::Value,
) -> Result<(), Fault> {
    let painters = Painters::deserialize(images).map_err(|_| Fault::Invalid)?;
    painters.validate()?;
    let mut tx = pool.begin().await?;
    if let Painters::Chosen { accounts } = &painters {
        // Shared row locks keep the accounts from being removed until this
        // choice commits; a removal then rewrites it.
        let found: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM croffle.ai_accounts WHERE id = ANY($1) AND provider = 'codex' \
             ORDER BY id FOR SHARE",
        )
        .bind(accounts)
        .fetch_all(&mut *tx)
        .await?;
        // Each is named once.
        if found.is_empty() || found.len() != accounts.len() {
            return Err(Fault::Invalid);
        }
    }
    settings::put(&mut tx, device, &settings::images_key(bot), images, false).await?;
    tx.commit().await?;
    Ok(())
}

async fn store_helper(pool: &PgPool, device: i64, helper: &Helper) -> Result<(), Fault> {
    helper.validate()?;
    let value = serde_json::to_value(helper).map_err(|_| Fault::Unavailable)?;
    let mut tx = pool.begin().await?;
    if let Some(id) = helper.account_id {
        // The shared row lock keeps the account from being removed or
        // signed out until this choice commits.
        let signed_in: Option<bool> = sqlx::query_scalar(
            "SELECT status = 'signed_in' FROM croffle.ai_accounts WHERE id = $1 FOR SHARE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        if !signed_in.ok_or(Fault::Invalid)? {
            return Err(Fault::Conflict);
        }
    }
    settings::put(&mut tx, device, settings::HELPER, &value, false).await?;
    tx.commit().await?;
    Ok(())
}

/// The `bot.<id>.ai` value of a bot `device` is creating with `ai`, its
/// provider taken from the account. Holds until `tx` ends every lock the
/// [`settings::put`] of it needs before the event log, so the bot's own
/// events may be appended first.
///
/// `Invalid` for an unknown account or a malformed model; `Conflict` for an
/// account whose last known status is not signed in.
pub(crate) async fn lock_new_choice(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    ai: BotModel,
) -> Result<serde_json::Value, Fault> {
    // The shared row lock keeps the account from being removed or signed
    // out until the bot commits; a removal then sees the bot's choice.
    let account: Option<(String, bool)> = sqlx::query_as(
        "SELECT provider, status = 'signed_in' FROM croffle.ai_accounts WHERE id = $1 FOR SHARE",
    )
    .bind(ai.account_id)
    .fetch_optional(&mut **tx)
    .await?;
    let (provider, signed_in) = account.ok_or(Fault::Invalid)?;
    let choice = sole(&provider, ai)?;
    if !signed_in {
        return Err(Fault::Conflict);
    }
    settings::lock_ai(tx).await?;
    settings::lock_writer(tx, device).await?;
    serde_json::to_value(&choice).map_err(|_| Fault::Unavailable)
}

/// The order of `ai` alone, whose account is stored with `provider`;
/// `Invalid` for a malformed model.
fn sole(provider: &str, ai: BotModel) -> Result<BotAi, Fault> {
    let choice = BotAi {
        steps: vec![Step {
            provider: Some(Provider::stored(provider)?),
            account_id: Some(ai.account_id),
            model: ai.model,
            ..Step::unbound()
        }],
    };
    choice.validate()?;
    Ok(choice)
}

async fn add(pool: &PgPool, provider: Provider, label: &str) -> Result<i64, Fault> {
    let label = label_of(label)?;
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| Fault::Unavailable)?;
    Ok(sqlx::query_scalar(
        "INSERT INTO croffle.ai_accounts (provider, label, dir) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(provider.as_str())
    .bind(label)
    .bind(hex::encode(random))
    .fetch_one(pool)
    .await?)
}

async fn relabel(pool: &PgPool, id: i64, label: &str) -> Result<(), Fault> {
    if id <= 0 {
        return Err(Fault::Invalid);
    }
    let label = label_of(label)?;
    let updated = sqlx::query("UPDATE croffle.ai_accounts SET label = $2 WHERE id = $1")
        .bind(id)
        .bind(label)
        .execute(pool)
        .await?;
    if updated.rows_affected() == 0 {
        return Err(Fault::Invalid);
    }
    Ok(())
}

/// `label` trimmed, when it is 1 to [`MAX_LABEL`] letters, digits, spaces,
/// `.`, `_`, and `-` and not credential-shaped.
fn label_of(label: &str) -> Result<&str, Fault> {
    let label = label.trim();
    if label.is_empty()
        || label.len() > MAX_LABEL
        || !label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b" ._-".contains(&byte))
    {
        return Err(Fault::Invalid);
    }
    guard::check(label)?;
    Ok(label)
}

/// Switches `ai.default` to `provider` for the first sign-in, if `bot`
/// follows an untouched seeded default without a provider and `device` may
/// still write. Returns whether it did.
async fn switch(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    bot: i64,
    provider: Provider,
) -> Result<bool, Fault> {
    // In `settings::put`'s lock order: the AI choice lock, then the device.
    settings::lock_ai(tx).await?;
    // A revoked device or a node changes nothing, and stays so until
    // commit.
    let app: Option<bool> =
        sqlx::query_scalar("SELECT kind <> 'node' FROM croffle.devices WHERE id = $1 FOR SHARE")
            .bind(device)
            .fetch_optional(&mut **tx)
            .await?;
    if app != Some(true) {
        return Ok(false);
    }
    let bot_exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.bots WHERE id = $1)")
            .bind(bot)
            .fetch_one(&mut **tx)
            .await?;
    if !bot_exists
        || settings::current(tx, &settings::bot_key(bot))
            .await?
            .is_some()
    {
        return Ok(false);
    }
    let untouched = match settings::current(tx, DEFAULT).await? {
        None => true,
        Some((value, writer)) => writer.is_none() && parse_default(value)?.is_none(),
    };
    if !untouched {
        return Ok(false);
    }
    let value = serde_json::to_value(provider).map_err(|_| Fault::Unavailable)?;
    settings::put(tx, device, DEFAULT, &value, false).await
}

/// Where a step's Fast mode applies: its provider, account, and model.
type FastKey = (Option<Provider>, Option<i64>, String);

/// The steps of `choice` with Fast mode on.
fn fast_keys(choice: Option<&BotAi>) -> HashSet<FastKey> {
    choice
        .into_iter()
        .flat_map(|choice| &choice.steps)
        .filter(|step| step.fast)
        .map(|step| (step.provider, step.account_id, step.model.clone()))
        .collect()
}

/// Whether the CLI behind `step` reports its model with Fast mode: the
/// step's account, or for an automatic step the provider's first signed-in
/// account, as the model chooser lists them. `false` for a missing account,
/// one of another provider, one not signed in (or signing in), or a CLI
/// that cannot tell. The account is held from loading its profile until its
/// CLI has answered, so a removal waits for the check.
async fn reports_fast(state: &AppState, step: &Step) -> Result<bool, Fault> {
    let Some(provider) = step.provider else {
        return Ok(false);
    };
    let id = match step.account_id {
        Some(id) => id,
        None => {
            let first: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM croffle.ai_accounts \
                 WHERE provider = $1 AND status = 'signed_in' ORDER BY id LIMIT 1",
            )
            .bind(provider.as_str())
            .fetch_optional(&state.pool)
            .await?;
            match first {
                Some(id) => id,
                None => return Ok(false),
            }
        }
    };
    let _hold = state.ai.hold(id).await;
    if state.ai.signing_in(id) {
        return Ok(false);
    }
    // Loaded under the hold: a removal or sign-out may have finished
    // meanwhile.
    let row: Option<(i64, String, String)> = sqlx::query_as(
        "SELECT id, provider, dir FROM croffle.ai_accounts \
         WHERE id = $1 AND status = 'signed_in'",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(row) = row else {
        return Ok(false);
    };
    let profile = Profile::from_row(row)?;
    if profile.provider != provider {
        return Ok(false);
    }
    Ok(state.ai.supports_fast(&profile, &step.model).await)
}

async fn choose(state: &AppState, device: i64, bot_id: i64, choice: BotAi) -> Result<(), Fault> {
    if bot_id <= 0 {
        return Err(Fault::Invalid);
    }
    choice.validate()?;
    let pool = &state.pool;
    // A Fast mode the stored choice has already is kept unchecked, so an
    // unrelated edit never depends on the CLIs; one this order turns on is
    // checked against the CLI first, outside the transaction (the catalog
    // caches what it learns).
    let stored_fast = fast_keys(stored(pool, bot_id).await?.as_ref());
    let mut verified = HashSet::new();
    for step in choice.steps.iter().filter(|step| step.fast) {
        let key = (step.provider, step.account_id, step.model.clone());
        if stored_fast.contains(&key) || verified.contains(&key) {
            continue;
        }
        if !reports_fast(state, step).await? {
            return Err(Fault::Invalid);
        }
        verified.insert(key);
    }
    let mut ids: Vec<i64> = choice
        .steps
        .iter()
        .filter_map(|step| step.account_id)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let mut tx = pool.begin().await?;
    if !ids.is_empty() {
        // Shared row locks keep the accounts from being removed until this
        // choice commits; a removal then rewrites it.
        let rows: Vec<(i64, String)> = sqlx::query_as(
            "SELECT id, provider FROM croffle.ai_accounts WHERE id = ANY($1) \
             ORDER BY id FOR SHARE",
        )
        .bind(&ids)
        .fetch_all(&mut *tx)
        .await?;
        let matches = rows.len() == ids.len()
            && choice.steps.iter().all(|step| match step.account_id {
                Some(id) => rows
                    .binary_search_by_key(&id, |(row, _)| *row)
                    .is_ok_and(|at| {
                        step.provider
                            .is_some_and(|provider| rows[at].1 == provider.as_str())
                    }),
                None => true,
            });
        if !matches {
            return Err(Fault::Invalid);
        }
    }
    let key = settings::bot_key(bot_id);
    if verified.len() < fast_keys(Some(&choice)).len() {
        // Some Fast mode was taken from the stored choice unchecked: it
        // must still be stored under the AI choice lock (taken after the
        // account rows, in `settings::put`'s order), else a concurrent
        // change dropped it and it was never checked.
        settings::lock_ai(&mut tx).await?;
        let current = match settings::current(&mut tx, &key).await? {
            Some((value, _)) => Some(parse(value)?),
            None => None,
        };
        let current = fast_keys(current.as_ref());
        let kept = choice.steps.iter().filter(|step| step.fast).all(|step| {
            let key = (step.provider, step.account_id, step.model.clone());
            verified.contains(&key) || current.contains(&key)
        });
        if !kept {
            return Err(Fault::Conflict);
        }
    }
    let value = serde_json::to_value(&choice).map_err(|_| Fault::Unavailable)?;
    settings::put(&mut tx, device, &key, &value, false).await?;
    tx.commit().await?;
    Ok(())
}

/// Puts `ai` before the steps of `bot_id`, which must still be `expected`
/// with none that a signed-in account answers, and returns the saved order
/// (see the module docs).
async fn choose_default(
    pool: &PgPool,
    device: i64,
    bot_id: i64,
    expected: BotAi,
    ai: BotModel,
) -> Result<BotAi, Fault> {
    if bot_id <= 0 {
        return Err(Fault::Invalid);
    }
    expected.validate()?;
    let mut ids: Vec<i64> = expected
        .steps
        .iter()
        .filter_map(|step| step.account_id)
        .collect();
    ids.push(ai.account_id);
    // Only a sole step names no account.
    let every = expected
        .steps
        .iter()
        .find(|step| step.account_id.is_none())
        .and_then(|step| step.provider);
    let mut tx = pool.begin().await?;
    // Shared row locks keep every account the order may name from being
    // removed, signed in, or signed out until it commits.
    let accounts: Vec<(i64, String, bool)> = sqlx::query_as(
        "SELECT id, provider, status = 'signed_in' FROM croffle.ai_accounts \
         WHERE id = ANY($1) OR provider = $2 ORDER BY id FOR SHARE",
    )
    .bind(&ids)
    .bind(every.map(Provider::as_str))
    .fetch_all(&mut *tx)
    .await?;
    let (_, provider, signed_in) = accounts
        .iter()
        .find(|(id, ..)| *id == ai.account_id)
        .ok_or(Fault::Invalid)?;
    let mut choice = sole(provider, ai)?;
    if !signed_in {
        return Err(Fault::Conflict);
    }
    settings::lock_ai(&mut tx).await?;
    let key = settings::bot_key(bot_id);
    let current = match settings::current(&mut tx, &key).await? {
        Some((value, _)) => parse(value)?,
        None => BotAi::automatic(match settings::current(&mut tx, DEFAULT).await? {
            Some((value, _)) => parse_default(value)?,
            None => None,
        }),
    };
    let answered = accounts.iter().any(|(id, provider, signed_in)| {
        *signed_in
            && current.steps.iter().any(|step| {
                step.provider.is_some_and(|of| of.as_str() == provider)
                    && step.account_id.is_none_or(|account| account == *id)
            })
    });
    if current != expected || answered {
        return Err(Fault::Conflict);
    }
    for step in current.steps {
        match (step.provider, step.account_id) {
            (None, _) => {}
            (Some(_), Some(_)) => choice.steps.push(step),
            (Some(every), None) => choice.steps.extend(
                accounts
                    .iter()
                    .filter(|(_, provider, _)| provider == every.as_str())
                    .map(|(id, ..)| Step {
                        account_id: Some(*id),
                        fast: false,
                        ..step.clone()
                    }),
            ),
        }
    }
    // `put` refuses more steps than an order may have.
    let value = serde_json::to_value(&choice).map_err(|_| Fault::Unavailable)?;
    settings::put(&mut tx, device, &key, &value, false).await?;
    tx.commit().await?;
    Ok(choice)
}

/// Removes account `id` while no run, login, or status check uses it.
/// Returns whether a bot's choice changed.
async fn erase(state: &AppState, device: i64, id: i64) -> Result<bool, Fault> {
    if id <= 0 {
        return Err(Fault::Invalid);
    }
    let exclusive = state.ai.exclusive(id)?;
    // Read under the lock: a concurrent removal may have finished first.
    let profile = profile(&state.pool, id).await?;
    // The credentials go first: a failure keeps the row, so the account can
    // be removed again and its directory is never left unreferenced.
    state.ai.erase(&exclusive, &profile).await?;
    let mut tx = state.pool.begin().await?;
    let changed = forget(&mut tx, device, &profile).await?;
    tx.commit().await?;
    Ok(changed)
}

/// Deletes the row of `profile` with its provider sessions and drops every
/// step naming it from every bot's choice, and it from the accounts chosen
/// for every bot's pictures. Returns whether a bot's choice changed.
async fn forget(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    profile: &Profile,
) -> Result<bool, Fault> {
    // Taken first: a choice naming this account waits for, or blocks, the
    // removal, so no choice is saved with it after this commits.
    let locked: Option<String> =
        sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1 FOR UPDATE")
            .bind(profile.id)
            .fetch_optional(&mut **tx)
            .await?;
    if locked.as_deref() != Some(profile.dir.as_str()) {
        return Err(Fault::Invalid);
    }
    let bots: Vec<i64> = sqlx::query_scalar("SELECT id FROM croffle.bots ORDER BY id")
        .fetch_all(&mut **tx)
        .await?;
    // Under the AI choice lock, taken after the account row as every saved
    // choice takes it, no choice changes until this commits.
    settings::lock_ai(tx).await?;
    let mut changed = false;
    for bot in bots {
        changed |= drop_steps(tx, device, bot, profile.id).await?;
        changed |= drop_painter(tx, device, bot, profile.id).await?;
    }
    sqlx::query("DELETE FROM croffle.ai_accounts WHERE id = $1")
        .bind(profile.id)
        .execute(&mut **tx)
        .await?;
    Ok(changed)
}

/// Drops every step of `account` from the stored choice of `bot`, under
/// [`settings::lock_ai`]. Returns whether it had one.
async fn drop_steps(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    bot: i64,
    account: i64,
) -> Result<bool, Fault> {
    let key = settings::bot_key(bot);
    let Some((value, _)) = settings::current(tx, &key).await? else {
        return Ok(false);
    };
    let mut choice = parse(value)?;
    let before = choice.steps.len();
    choice.steps.retain(|step| step.account_id != Some(account));
    if choice.steps.len() == before {
        return Ok(false);
    }
    // An emptied order keeps no AI with the unbound step: it never
    // widens to an automatic step or another account.
    if choice.steps.is_empty() {
        choice.steps.push(Step::unbound());
    }
    let value = serde_json::to_value(&choice).map_err(|_| Fault::Unavailable)?;
    settings::put(tx, device, &key, &value, false).await
}

/// Drops `account` from those chosen for the pictures of `bot`, under
/// [`settings::lock_ai`]. Returns whether it was one. An emptied choice stays
/// one: it never widens to other accounts.
async fn drop_painter(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    bot: i64,
    account: i64,
) -> Result<bool, Fault> {
    let Painters::Chosen { mut accounts } = settings::painters(&mut **tx, bot).await? else {
        return Ok(false);
    };
    let before = accounts.len();
    accounts.retain(|&id| id != account);
    if accounts.len() == before {
        return Ok(false);
    }
    let value =
        serde_json::to_value(Painters::Chosen { accounts }).map_err(|_| Fault::Unavailable)?;
    settings::put(tx, device, &settings::images_key(bot), &value, false).await
}

/// The stored choice of `bot`, if any.
async fn stored(pool: &PgPool, bot: i64) -> Result<Option<BotAi>, Fault> {
    settings::get(pool, &settings::bot_key(bot))
        .await?
        .map(parse)
        .transpose()
}

/// The default provider; none while it is JSON `null` or not seeded.
async fn default(pool: &PgPool) -> Result<Option<Provider>, Fault> {
    match settings::get(pool, DEFAULT).await? {
        Some(value) => parse_default(value),
        None => Ok(None),
    }
}

/// A stored `ai.default`: a provider name or JSON `null`.
fn parse_default(value: serde_json::Value) -> Result<Option<Provider>, Fault> {
    serde_json::from_value(value).map_err(|_| Fault::Unavailable)
}

fn parse(value: serde_json::Value) -> Result<BotAi, Fault> {
    serde_json::from_value(value).map_err(|_| Fault::Unavailable)
}

fn account_label(label: &str) -> bool {
    let chars = label.chars().count();
    (1..=MAX_ACCOUNT_LABEL).contains(&chars)
        && label == label.trim()
        && !label.chars().any(char::is_control)
        && guard::check(label).is_ok()
}

/// Whether `text` is a UUID in lowercase hyphenated form, of any version.
pub(super) fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, byte)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
            }
        })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::channels::testing::Database;

    /// The order decides which account pays for a picture, and a choice never
    /// reaches past the accounts it names.
    #[tokio::test]
    async fn pictures_come_from_the_model_order_first_or_exactly_the_chosen_accounts() {
        let db = Database::create().await;
        let pool = &db.pool;
        let device = db.pair().await;
        let bot: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ('Bot', $1) RETURNING id",
        )
        .bind(device)
        .fetch_one(pool)
        .await
        .expect("a bot");
        let order = async |steps: Value| {
            let key = settings::bot_key(bot);
            store(pool, device, &key, &json!({"steps": steps}))
                .await
                .expect("a model order");
        };
        let step = |provider: Provider, account: Option<i64>, model: &str| json!({"provider": provider, "account_id": account, "model": model});
        let choose = async |images: Value| {
            store_painters(pool, device, bot, &images)
                .await
                .expect("a choice");
        };
        let of = async || painting(pool, bot).await.expect("accounts");

        assert_eq!(of().await, Painting::Auto(Vec::new()));
        let first = add(pool, Provider::Codex, "1").await.expect("an account");
        let claude = add(pool, Provider::Claude, "2").await.expect("an account");
        let second = add(pool, Provider::Codex, "3").await.expect("an account");
        let third = add(pool, Provider::Codex, "4").await.expect("an account");
        // A bot without a model still draws.
        assert_eq!(of().await, Painting::Auto(vec![first, second, third]));

        order(json!([
            step(Provider::Claude, Some(claude), ""),
            step(Provider::Codex, Some(third), "a"),
            step(Provider::Codex, Some(third), "b"),
            step(Provider::Codex, Some(first), ""),
        ]))
        .await;
        assert_eq!(of().await, Painting::Auto(vec![third, first, second]));
        order(json!([step(Provider::Claude, None, "")])).await;
        assert_eq!(of().await, Painting::Auto(vec![first, second, third]));

        choose(json!({"mode": "chosen", "accounts": [second, first]})).await;
        let chosen = of().await;
        assert_eq!(chosen, Painting::Chosen(vec![second, first]));
        assert!(chosen.native(second) && !chosen.native(first));

        for account in [second, first] {
            let profile = profile(pool, account).await.expect("a profile");
            let mut tx = pool.begin().await.expect("begin");
            assert_eq!(forget(&mut tx, device, &profile).await, Ok(true));
            tx.commit().await.expect("commit");
        }
        assert_eq!(of().await, Painting::Chosen(Vec::new()));

        choose(json!({"mode": "off"})).await;
        assert_eq!(of().await, Painting::Off);
        choose(json!({"mode": "auto"})).await;
        assert_eq!(of().await, Painting::Auto(vec![third]));
        db.drop().await;
    }

    #[test]
    fn remote_sessions_are_lowercase_hyphenated_uuids() {
        assert!(is_uuid("01a28f30-ce1f-78d3-acd1-04c36eeec3c9"));
        assert!(is_uuid("6f1c2a4e-9b3d-4c5e-8f7a-0b1c2d3e4f5a"));
        for bad in [
            "",
            "6F1C2A4E-9B3D-4C5E-8F7A-0B1C2D3E4F5A",
            "6f1c2a4e9b3d4c5e8f7a0b1c2d3e4f5a",
            "{6f1c2a4e-9b3d-4c5e-8f7a-0b1c2d3e4f5a}",
            "6f1c2a4e-9b3d-4c5e-8f7a-0b1c2d3e4f5g",
            "../../etc/passwd-0000-0000-0000000000",
        ] {
            assert!(!is_uuid(bad), "{bad:?}");
        }
    }

    #[test]
    fn labels_are_trimmed_plain_bounded_names() {
        assert_eq!(label_of("  Claude 1 "), Ok("Claude 1"));
        assert_eq!(label_of("ChatGPT 1"), Ok("ChatGPT 1"));
        assert_eq!(label_of("a._-Z9"), Ok("a._-Z9"));
        let longest = "a".repeat(MAX_LABEL);
        assert_eq!(label_of(&longest), Ok(longest.as_str()));
        for bad in [
            "",
            "   ",
            "tab\there",
            "line\nbreak",
            "slash/name",
            "émoji",
            &"a".repeat(MAX_LABEL + 1),
        ] {
            assert_eq!(label_of(bad), Err(Fault::Invalid), "{bad:?}");
        }
    }

    #[test]
    fn account_labels_are_plain_bounded_text() {
        assert!(account_label("someone@example.com"));
        assert!(account_label("Some One"));
        assert!(!account_label(""));
        assert!(!account_label(" padded"));
        assert!(!account_label("line\nbreak"));
        assert!(!account_label(&"a".repeat(MAX_ACCOUNT_LABEL + 1)));
    }
}
