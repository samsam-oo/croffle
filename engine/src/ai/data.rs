//! AI accounts and the per-bot AI choice: metadata only.
//!
//! An account is a login profile of a vendor CLI: a private directory the
//! CLI keeps its own credentials in. `croffle.ai_accounts` stores only its
//! provider, label, random directory name, and last known login status, and
//! `croffle.ai_sessions` the provider session each chat session resumes per
//! account. The per-bot choice (`bot.<id>.ai`) and the engine default
//! (`ai.default`) live in [`crate::settings`]; a bot without a choice uses
//! the default provider with its default model and every account of it.
//!
//! Routes (an active paired device only; bodies as in [`crate::api`]):
//!
//! - `GET /api/ai` answers `{"accounts":[{"id":n,"provider":"codex"|"claude",
//!   "label":"…","status":"unknown"|"signed_in"|"signed_out",
//!   "last_check":<Unix seconds>|null,"account_label":"…"|null}],
//!   "bots":[{"bot_id":n,"provider":"echo"|"codex"|"claude","model":"…",
//!   "accounts":[n,…]}]}`, accounts by ID, every bot with its effective
//!   choice.
//! - `POST /api/ai/accounts` `{"provider":"codex"|"claude","label":"…"}` adds
//!   an account without a login and answers `201 {"id":n}`. A label is
//!   trimmed, then 1 to 48 letters, digits, spaces, `.`, `_`, and `-`.
//! - `POST /api/ai/rename` `{"account_id":n,"label":"…"}` gives an account
//!   a new label, checked as above, and answers `{"ok":true}`. It changes
//!   metadata only, so it is allowed while the account is in use.
//! - `POST /api/ai/settings` `{"bot_id":n,"provider":"…","model":"…",
//!   "accounts":[n,…]}` sets a bot's choice and answers `{"ok":true}`. An
//!   empty model is the CLI's default; the model applies to the provider's
//!   own accounts only. Empty `accounts` means every account of the
//!   provider in ID order; otherwise they are tried in the given order, the
//!   first of the chosen provider, later ones of either provider. `echo`
//!   takes no model and no accounts.
//! - `POST /api/ai/remove` `{"account_id":n}` erases the account's profile
//!   directory, then its row, its provider sessions, and its place in every
//!   bot's order, and answers `{"ok":true}`. An account in use by a run, a
//!   login, or a status check is `conflict`; a directory that cannot be
//!   erased keeps the account (`unavailable`). A bot whose explicit order
//!   becomes empty falls back to `echo` rather than to every account.
//!
//! The first sign-in of the engine (see [`login_succeeded`]) may switch an
//! untouched `echo` default to the signed-in provider, once: every later
//! sign-in, and a first one that did not switch, leaves the settings alone.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};

use crate::api::{device, read_json, respond};
use crate::http::{self, AppState};
use crate::settings::{self, BotAi};
use crate::{Fault, guard};

/// Settings key of the engine-wide default provider.
const DEFAULT: &str = "ai.default";
/// Longest account label, in characters.
const MAX_LABEL: usize = 48;
/// Longest model name, in characters.
const MAX_MODEL: usize = 96;
/// Longest account name or email reported by a CLI, in characters.
const MAX_ACCOUNT_LABEL: usize = 254;

/// AI provider of a bot or an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    /// Replies with the prompt; needs no account.
    Echo,
    /// OpenAI Codex CLI.
    Codex,
    /// Claude Code CLI.
    Claude,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Echo => "echo",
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

/// Stores `initial` (`echo`, `codex`, or `claude`) as the default provider
/// unless a default exists already, so only a fresh database takes it.
pub async fn seed(pool: &PgPool, initial: &str) -> Result<(), Fault> {
    settings::seed_ai(pool, initial).await
}

/// The AI of `bot`: provider, model (empty for the CLI's default), and the
/// accounts to try in order, whatever their login status. `echo` has none.
pub async fn choices(pool: &PgPool, bot: i64) -> Result<(Provider, String, Vec<Profile>), Fault> {
    let choice = match stored(pool, bot).await? {
        Some(choice) => choice,
        None => inherited(default(pool).await?),
    };
    let rows: Vec<(i64, String, String)> = match choice.provider {
        Provider::Echo => Vec::new(),
        provider if choice.accounts.is_empty() => {
            sqlx::query_as(
                "SELECT id, provider, dir FROM croffle.ai_accounts \
                 WHERE provider = $1 ORDER BY id",
            )
            .bind(provider.as_str())
            .fetch_all(pool)
            .await?
        }
        _ => {
            sqlx::query_as(
                "SELECT a.id, a.provider, a.dir \
                 FROM unnest($1::bigint[]) WITH ORDINALITY AS o (id, n) \
                 JOIN croffle.ai_accounts a ON a.id = o.id ORDER BY o.n",
            )
            .bind(&choice.accounts)
            .fetch_all(pool)
            .await?
        }
    };
    let profiles = rows
        .into_iter()
        .map(Profile::from_row)
        .collect::<Result<_, _>>()?;
    Ok((choice.provider, choice.model, profiles))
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
/// seeded `echo` that no device wrote (or absent), and `device` is still
/// an active paired device. The switch is a [`settings::put`] by `device`,
/// so it appends one `settings_changed` event. Whatever it decides, the
/// first sign-in is used up: a later sign-in never switches, so an
/// explicit choice around the first login is never overridden.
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
    if profile.provider == Provider::Echo {
        return Err(Fault::Invalid);
    }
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

/// The provider session chat session `session` last used with `account`.
pub async fn resume(pool: &PgPool, session: i64, account: i64) -> Result<Option<String>, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT remote FROM croffle.ai_sessions WHERE session_id = $1 AND account_id = $2",
    )
    .bind(session)
    .bind(account)
    .fetch_optional(pool)
    .await?)
}

/// Stores `remote`, a lowercase hyphenated UUID, as the provider session of
/// `session` with `account`, replacing the previous one.
pub async fn remember(
    pool: &PgPool,
    session: i64,
    account: i64,
    remote: &str,
) -> Result<(), Fault> {
    if !is_uuid(remote) {
        return Err(Fault::Invalid);
    }
    sqlx::query(
        "INSERT INTO croffle.ai_sessions (session_id, account_id, remote) VALUES ($1, $2, $3) \
         ON CONFLICT (session_id, account_id) \
         DO UPDATE SET remote = EXCLUDED.remote, updated_at = now()",
    )
    .bind(session)
    .bind(account)
    .bind(remote)
    .execute(pool)
    .await?;
    Ok(())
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
    provider: Provider,
    model: String,
    accounts: Vec<i64>,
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
    let body: Choose = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match choose(&state.pool, device, body).await {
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

async fn listing(pool: &PgPool) -> Result<Listing, Fault> {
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
            .unwrap_or_else(|| inherited(default));
        bots.push(BotChoice { bot_id, choice });
    }
    Ok(Listing { accounts, bots })
}

async fn add(pool: &PgPool, provider: Provider, label: &str) -> Result<i64, Fault> {
    if provider == Provider::Echo {
        return Err(Fault::Invalid);
    }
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
/// follows an untouched `echo` default and `device` may still write.
/// Returns whether it did.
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
    let app: Option<bool> = sqlx::query_scalar(
        "SELECT kind <> 'node' FROM croffle.devices \
         WHERE id = $1 AND revoked_at IS NULL FOR SHARE",
    )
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
        Some((value, writer)) => writer.is_none() && parse_default(value)? == Provider::Echo,
    };
    if !untouched {
        return Ok(false);
    }
    let value = serde_json::to_value(provider).map_err(|_| Fault::Unavailable)?;
    settings::put(tx, device, DEFAULT, &value, false).await
}

async fn choose(pool: &PgPool, device: i64, body: Choose) -> Result<(), Fault> {
    let Choose {
        bot_id,
        provider,
        model,
        accounts,
    } = body;
    let model_ok = model.is_empty()
        || (model.len() <= MAX_MODEL
            && model.starts_with(|c: char| c.is_ascii_alphanumeric())
            && model
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte)));
    let unique = accounts
        .iter()
        .enumerate()
        .all(|(i, id)| *id > 0 && !accounts[..i].contains(id));
    if bot_id <= 0
        || !model_ok
        || !unique
        || (provider == Provider::Echo && (!model.is_empty() || !accounts.is_empty()))
    {
        return Err(Fault::Invalid);
    }
    guard::check(&model)?;
    let mut tx = pool.begin().await?;
    if let Some(&first) = accounts.first() {
        // Shared row locks keep the accounts from being removed until this
        // choice commits; a removal then rewrites it.
        let rows: Vec<(i64, String)> = sqlx::query_as(
            "SELECT id, provider FROM croffle.ai_accounts WHERE id = ANY($1) FOR SHARE",
        )
        .bind(&accounts)
        .fetch_all(&mut *tx)
        .await?;
        let first_provider = rows
            .iter()
            .find(|(id, _)| *id == first)
            .map(|(_, provider)| provider.as_str());
        if rows.len() != accounts.len() || first_provider != Some(provider.as_str()) {
            return Err(Fault::Invalid);
        }
    }
    let choice = BotAi {
        provider,
        model,
        accounts,
    };
    let value = serde_json::to_value(&choice).map_err(|_| Fault::Unavailable)?;
    settings::put(&mut tx, device, &settings::bot_key(bot_id), &value, false).await?;
    tx.commit().await?;
    Ok(())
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

/// Deletes the row of `profile` with its provider sessions and drops it from
/// every bot's explicit order. Returns whether a bot's choice changed.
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
    let mut affected = Vec::new();
    for bot in bots {
        let key = settings::bot_key(bot);
        let Some((value, _)) = settings::current(tx, &key).await? else {
            continue;
        };
        let choice = parse(value)?;
        if let Some(position) = choice.accounts.iter().position(|id| *id == profile.id) {
            affected.push((key, choice, position));
        }
    }
    let changed = !affected.is_empty();
    for (key, mut choice, position) in affected {
        choice.accounts.remove(position);
        match choice.accounts.first() {
            // An emptied order would mean every account: stop instead.
            None => choice = inherited(Provider::Echo),
            Some(&first) if position == 0 => {
                let provider: String =
                    sqlx::query_scalar("SELECT provider FROM croffle.ai_accounts WHERE id = $1")
                        .bind(first)
                        .fetch_optional(&mut **tx)
                        .await?
                        .ok_or(Fault::Unavailable)?;
                let provider = Provider::stored(&provider)?;
                if provider != choice.provider {
                    // The model belonged to the old provider.
                    choice.provider = provider;
                    choice.model.clear();
                }
            }
            Some(_) => {}
        }
        let value = serde_json::to_value(&choice).map_err(|_| Fault::Unavailable)?;
        settings::put(tx, device, &key, &value, false).await?;
    }
    sqlx::query("DELETE FROM croffle.ai_accounts WHERE id = $1")
        .bind(profile.id)
        .execute(&mut **tx)
        .await?;
    Ok(changed)
}

/// The stored choice of `bot`, if any.
async fn stored(pool: &PgPool, bot: i64) -> Result<Option<BotAi>, Fault> {
    settings::get(pool, &settings::bot_key(bot))
        .await?
        .map(parse)
        .transpose()
}

/// The default provider; `echo` until one is seeded.
async fn default(pool: &PgPool) -> Result<Provider, Fault> {
    match settings::get(pool, DEFAULT).await? {
        Some(value) => parse_default(value),
        None => Ok(Provider::Echo),
    }
}

fn parse_default(value: serde_json::Value) -> Result<Provider, Fault> {
    serde_json::from_value(value).map_err(|_| Fault::Unavailable)
}

/// The choice of a bot without its own: `provider` with its default model
/// and every account.
fn inherited(provider: Provider) -> BotAi {
    BotAi {
        provider,
        model: String::new(),
        accounts: Vec::new(),
    }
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
fn is_uuid(text: &str) -> bool {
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
    use super::*;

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
