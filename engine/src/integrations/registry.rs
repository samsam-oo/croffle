//! The stored provider profiles and connected accounts (migrations `0035`
//! and `0055`).
//!
//! Every change runs in one transaction that takes the registry lock first,
//! so changes never interleave, and commits with a `settings_changed` event
//! whose text is `integrations`. A change made for a device needs it to be
//! active; the caller wakes subscribers
//! ([`Events::notify`](crate::events::Events::notify)) after it. Lock order:
//! the registry lock, the device's row, the registry's rows, the event log.
//!
//! A change based on something read earlier, such as a finished sign-in or
//! a replaced key, names the generations it was read with and is a
//! [`Fault::Conflict`] once they are no longer the stored ones. So are
//! names, labels, identities, and connections that are already taken; an
//! imported connection is taken for every profile, since several may open
//! the same project.
//! Reads are fresh, so a change applies from a bot's next step on.
//!
//! When a bot that could use several accounts of one app is left with one,
//! however it lost the others, that one is recorded as unconfirmed for the
//! bot ([`Account::confirm_bot_ids`]) in the same transaction, until
//! [`confirm`] or until the bot loses that account too.

use croffle_proto::v1;
use sqlx::{PgExecutor, PgPool, Postgres, Transaction};

use super::{
    Account, COMPOSIO, COMPOSIO_PERSONAL, CONNECTED, Profile, RECONNECT, REVOCATION_FAILED, Target,
};
use crate::settings::{self, mcp_name as checked_name, same_mcp_name as same_name};
use crate::{Fault, events, guard, mcp};

/// Text of the event every change appends.
const KEY: &str = "integrations";
/// Most profiles.
const MAX_PROFILES: usize = 16;
/// Most accounts, over all profiles.
const MAX_ACCOUNTS: usize = 64;
/// Longest app key, in bytes.
const MAX_APP_BYTES: usize = 64;
/// Longest identity, in bytes.
const MAX_IDENTITY_BYTES: usize = 320;
/// Longest user of an imported connection, in bytes.
const MAX_USER_ID_BYTES: usize = 256;
/// Advisory lock key of the registry's writers.
const LOCK: i64 = i64::from_be_bytes(*b"crofintg");

/// A verified connection to add as an account.
pub(crate) struct NewAccount<'a> {
    pub(crate) app: &'a str,
    pub(crate) label: &'a str,
    pub(crate) identity: Option<&'a str>,
    pub(crate) connection_id: &'a str,
    /// See [`Account::import_user_id`].
    pub(crate) import_user_id: Option<&'a str>,
    pub(crate) bot_ids: Option<Vec<i64>>,
}

impl Profile {
    /// A profile to be stored by [`add_profile`], with fresh random IDs.
    /// `Invalid` for a bad name or a provider the engine does not have.
    pub(crate) fn new(name: &str, provider: &str) -> Result<Self, Fault> {
        if ![COMPOSIO, COMPOSIO_PERSONAL].contains(&provider) {
            return Err(Fault::Invalid);
        }
        Ok(Self {
            id: random::<16>()?,
            name: checked_name(name)?.to_owned(),
            provider: provider.to_owned(),
            generation: new_generation()?,
            user_id: random::<16>()?,
        })
    }
}

/// A fresh generation of a profile or an account.
pub(crate) fn new_generation() -> Result<String, Fault> {
    random::<32>()
}

/// Every profile and account, each in creation order, from one snapshot.
pub(crate) async fn overview(pool: &PgPool) -> Result<(Vec<Profile>, Vec<Account>), Fault> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let profiles = profiles(&mut *tx).await?;
    let accounts = accounts(&mut *tx).await?;
    tx.commit().await?;
    Ok((profiles, accounts))
}

/// The profile `id`; `Invalid` when there is none.
pub(crate) async fn profile(pool: &PgPool, id: &str) -> Result<Profile, Fault> {
    sqlx::query_as(
        "SELECT id, name, provider, generation, user_id \
         FROM croffle.integration_profiles WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or(Fault::Invalid)
}

/// The account `id` with its profile; `Invalid` when there is none.
pub(crate) async fn target(pool: &PgPool, id: &str) -> Result<Target, Fault> {
    matching(pool, |account| account.id == id)
        .await?
        .pop()
        .ok_or(Fault::Invalid)
}

/// The accounts assigned to `bot`, also those that need a new sign-in, in
/// creation order.
pub(crate) async fn targets(pool: &PgPool, bot: i64) -> Result<Vec<Target>, Fault> {
    matching(pool, |account| account.assigned(bot)).await
}

async fn matching(pool: &PgPool, wanted: impl Fn(&Account) -> bool) -> Result<Vec<Target>, Fault> {
    let (profiles, accounts) = overview(pool).await?;
    accounts
        .into_iter()
        .filter(wanted)
        .map(|account| {
            let profile = profiles
                .iter()
                .find(|profile| profile.id == account.profile_id)
                .cloned()
                .ok_or(Fault::Unavailable)?;
            Ok(Target { profile, account })
        })
        .collect()
}

/// Stores `profile`, whose key is already in the vault. `Limited` past
/// [`MAX_PROFILES`].
pub(crate) async fn add_profile(
    pool: &PgPool,
    device: i64,
    profile: &Profile,
) -> Result<(), Fault> {
    let name = checked_name(&profile.name)?;
    let mut tx = begin(pool, device).await?;
    let stored = profiles(&mut *tx).await?;
    if stored.iter().any(|other| same_name(&other.name, name)) {
        return Err(Fault::Conflict);
    }
    if stored.len() >= MAX_PROFILES {
        return Err(Fault::Limited);
    }
    sqlx::query(
        "INSERT INTO croffle.integration_profiles (id, name, provider, generation, user_id) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(&profile.id)
    .bind(name)
    .bind(&profile.provider)
    .bind(&profile.generation)
    .bind(&profile.user_id)
    .execute(&mut *tx)
    .await?;
    commit(tx, device).await
}

/// Moves the profile `expected` to `generation`, whose key is already in
/// the vault and proven to open the same connections.
pub(crate) async fn replace_key(
    pool: &PgPool,
    device: i64,
    expected: &Profile,
    generation: &str,
) -> Result<(), Fault> {
    let mut tx = begin(pool, device).await?;
    let replaced = sqlx::query(
        "UPDATE croffle.integration_profiles SET generation = $3 \
         WHERE id = $1 AND generation = $2",
    )
    .bind(&expected.id)
    .bind(&expected.generation)
    .bind(generation)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if replaced == 0 {
        return Err(Fault::Conflict);
    }
    commit(tx, device).await
}

/// Removes the profile `id` and its accounts; answers its generation, whose
/// key the caller then discards.
pub(crate) async fn remove_profile(pool: &PgPool, device: i64, id: &str) -> Result<String, Fault> {
    let mut tx = begin(pool, device).await?;
    let before = accounts(&mut *tx).await?;
    let generation: String = sqlx::query_scalar(
        "DELETE FROM croffle.integration_profiles WHERE id = $1 RETURNING generation",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Invalid)?;
    commit_grants(tx, device, &before).await?;
    Ok(generation)
}

/// Adds a connection made or found under the profile `expected` as a new
/// account and answers its ID. `Limited` past [`MAX_ACCOUNTS`].
pub(crate) async fn add_account(
    pool: &PgPool,
    device: i64,
    expected: &Profile,
    new: NewAccount<'_>,
) -> Result<String, Fault> {
    let label = checked_name(new.label)?;
    if !valid_app(new.app) {
        return Err(Fault::Invalid);
    }
    new.identity.map_or(Ok(()), check_identity)?;
    if new
        .import_user_id
        .is_some_and(|user| !bounded(user, MAX_USER_ID_BYTES))
    {
        return Err(Fault::Invalid);
    }
    let mut tx = begin(pool, device).await?;
    let current: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.integration_profiles \
         WHERE id = $1 AND generation = $2)",
    )
    .bind(&expected.id)
    .bind(&expected.generation)
    .fetch_one(&mut *tx)
    .await?;
    if !current {
        return Err(Fault::Conflict);
    }
    let bot_ids = mcp::bots(&mut tx, new.bot_ids).await?;
    let stored = accounts(&mut *tx).await?;
    let taken = stored.iter().any(|other| {
        let same_app = other.app == new.app;
        let same_profile = other.profile_id == expected.id;
        (same_app && same_name(&other.label, label))
            || (other.connection_id == new.connection_id
                && (same_profile || new.import_user_id.is_some() || other.import_user_id.is_some()))
            || (same_app
                && same_profile
                && new.identity.is_some()
                && other.identity.as_deref() == new.identity)
    });
    if taken {
        return Err(Fault::Conflict);
    }
    if stored.len() >= MAX_ACCOUNTS {
        return Err(Fault::Limited);
    }
    let id = format!("app_{}", random::<16>()?);
    sqlx::query(
        "INSERT INTO croffle.integration_accounts \
             (id, profile_id, app, label, identity, status, bot_ids, generation, connection_id, \
              import_user_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(&id)
    .bind(&expected.id)
    .bind(new.app)
    .bind(label)
    .bind(new.identity)
    .bind(CONNECTED)
    .bind(bot_ids)
    .bind(new_generation()?)
    .bind(new.connection_id)
    .bind(new.import_user_id)
    .execute(&mut *tx)
    .await?;
    commit(tx, device).await?;
    Ok(id)
}

/// Swaps a new sign-in into the account `expected`, keeping its ID, label,
/// and bots. `Conflict` unless `identity` is the known one of the account.
pub(crate) async fn reconnect(
    pool: &PgPool,
    device: i64,
    expected: &Target,
    connection_id: &str,
    identity: &str,
) -> Result<(), Fault> {
    let mut tx = begin(pool, device).await?;
    let stored = accounts(&mut *tx).await?;
    let account = unchanged(&mut tx, &stored, expected).await?;
    let taken = stored.iter().any(|other| {
        other.id != account.id
            && other.connection_id == connection_id
            && (other.profile_id == account.profile_id || other.import_user_id.is_some())
    });
    if taken || account.status == REVOCATION_FAILED || account.identity.as_deref() != Some(identity)
    {
        return Err(Fault::Conflict);
    }
    sqlx::query(
        "UPDATE croffle.integration_accounts \
         SET connection_id = $2, generation = $3, status = $4 WHERE id = $1",
    )
    .bind(&account.id)
    .bind(connection_id)
    .bind(new_generation()?)
    .bind(CONNECTED)
    .execute(&mut *tx)
    .await?;
    commit(tx, device).await
}

/// Replaces the bots of the account `id`. Other bots than before come with
/// a new generation, so no choice or approval made under the old ones holds
/// again once a bot gets the account back; the same bots change nothing.
pub(crate) async fn assign(
    pool: &PgPool,
    device: i64,
    id: &str,
    bot_ids: Option<Vec<i64>>,
) -> Result<(), Fault> {
    let mut tx = begin(pool, device).await?;
    let bot_ids = mcp::bots(&mut tx, bot_ids).await?;
    let before = accounts(&mut *tx).await?;
    if editable(&before, id)?.bot_ids == bot_ids {
        return Ok(());
    }
    sqlx::query(
        "UPDATE croffle.integration_accounts SET bot_ids = $2, generation = $3 WHERE id = $1",
    )
    .bind(id)
    .bind(bot_ids)
    .bind(new_generation()?)
    .execute(&mut *tx)
    .await?;
    commit_grants(tx, device, &before).await
}

/// Changes the label of the account `id`.
pub(crate) async fn rename(pool: &PgPool, device: i64, id: &str, label: &str) -> Result<(), Fault> {
    let label = checked_name(label)?;
    let mut tx = begin(pool, device).await?;
    let stored = accounts(&mut *tx).await?;
    let account = editable(&stored, id)?;
    if stored
        .iter()
        .any(|other| other.id != id && other.app == account.app && same_name(&other.label, label))
    {
        return Err(Fault::Conflict);
    }
    sqlx::query("UPDATE croffle.integration_accounts SET label = $2 WHERE id = $1")
        .bind(id)
        .bind(label)
        .execute(&mut *tx)
        .await?;
    commit(tx, device).await
}

/// Records that `bot` may use the account `id`, all it has left of its app,
/// without asking. Repeating it changes nothing. `Conflict` when the
/// account is not the bot's only one of the app.
pub(crate) async fn confirm(pool: &PgPool, device: i64, id: &str, bot: i64) -> Result<(), Fault> {
    let mut tx = begin(pool, device).await?;
    let stored = accounts(&mut *tx).await?;
    let account = find(&stored, id)?;
    if !account.assigned(bot) || held(&stored, &account.app, bot) != 1 {
        return Err(Fault::Conflict);
    }
    if !account.confirm_bot_ids.contains(&bot) {
        return Ok(());
    }
    sqlx::query(
        "UPDATE croffle.integration_accounts \
         SET confirm_bot_ids = array_remove(confirm_bot_ids, $2) WHERE id = $1",
    )
    .bind(id)
    .bind(bot)
    .execute(&mut *tx)
    .await?;
    commit(tx, device).await
}

/// Takes the account `expected` from every bot before the provider is asked
/// to revoke it, as [`REVOCATION_FAILED`] until [`remove_account`]: a crash
/// or a failure in between leaves it unusable and the revocation
/// repeatable.
pub(crate) async fn disconnecting(
    pool: &PgPool,
    device: i64,
    expected: &Target,
) -> Result<(), Fault> {
    let mut tx = begin(pool, device).await?;
    let before = accounts(&mut *tx).await?;
    let account = unchanged(&mut tx, &before, expected).await?;
    if account.status == REVOCATION_FAILED {
        return Ok(());
    }
    sqlx::query(
        "UPDATE croffle.integration_accounts SET status = $2, bot_ids = '{}' WHERE id = $1",
    )
    .bind(&account.id)
    .bind(REVOCATION_FAILED)
    .execute(&mut *tx)
    .await?;
    commit_grants(tx, device, &before).await
}

/// Forgets the account `id`.
pub(crate) async fn remove_account(pool: &PgPool, device: i64, id: &str) -> Result<(), Fault> {
    let mut tx = begin(pool, device).await?;
    let before = accounts(&mut *tx).await?;
    find(&before, id)?;
    sqlx::query("DELETE FROM croffle.integration_accounts WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    commit_grants(tx, device, &before).await
}

/// Marks the account of `target` as needing a new sign-in after the
/// provider refused it in a turn of `device`. Does nothing when the account
/// or its profile's key changed since `target` was read.
pub(crate) async fn mark_reconnect(
    pool: &PgPool,
    device: i64,
    target: &Target,
) -> Result<(), Fault> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    let marked = sqlx::query(
        "UPDATE croffle.integration_accounts a SET status = $4 \
         FROM croffle.integration_profiles p \
         WHERE a.id = $1 AND a.generation = $2 AND a.status = $5 \
             AND p.id = a.profile_id AND p.generation = $3",
    )
    .bind(&target.account.id)
    .bind(&target.account.generation)
    .bind(&target.profile.generation)
    .bind(RECONNECT)
    .bind(CONNECTED)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if marked == 0 {
        return Ok(());
    }
    commit(tx, device).await
}

/// A transaction holding the registry lock, for the active `device`.
async fn begin(pool: &PgPool, device: i64) -> Result<Transaction<'static, Postgres>, Fault> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    mcp::oauth::active(&mut tx, device).await?;
    Ok(tx)
}

async fn lock(tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(LOCK)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn record(tx: &mut Transaction<'_, Postgres>, device: i64) -> Result<(), Fault> {
    let event = v1::Event {
        kind: settings::EVENT_KIND.to_owned(),
        text: KEY.to_owned(),
        ..v1::Event::default()
    };
    events::append_in(tx, device, event).await?;
    Ok(())
}

/// Commits a change that takes no account from any bot.
async fn commit(mut tx: Transaction<'_, Postgres>, device: i64) -> Result<(), Fault> {
    record(&mut tx, device).await?;
    Ok(tx.commit().await?)
}

/// Commits a change that may have taken accounts from bots, given the
/// accounts before it, with the confirmations it makes necessary.
async fn commit_grants(
    mut tx: Transaction<'_, Postgres>,
    device: i64,
    before: &[Account],
) -> Result<(), Fault> {
    // The event comes first: a bot is created under the event log's lock,
    // so every bot that existed before this change is read below, and a
    // later one never had the accounts it took away.
    record(&mut tx, device).await?;
    let after = accounts(&mut *tx).await?;
    let bots: Vec<i64> = sqlx::query_scalar("SELECT id FROM croffle.bots ORDER BY id")
        .fetch_all(&mut *tx)
        .await?;
    for account in &after {
        let confirm = unconfirmed(account, before, &after, &bots);
        if confirm != account.confirm_bot_ids {
            sqlx::query(
                "UPDATE croffle.integration_accounts SET confirm_bot_ids = $2 WHERE id = $1",
            )
            .bind(&account.id)
            .bind(confirm)
            .execute(&mut *tx)
            .await?;
        }
    }
    Ok(tx.commit().await?)
}

/// The `bots` that must confirm `account`, one of `after`: those that still
/// had to, and those that had several accounts of its app `before` and have
/// only this one now.
fn unconfirmed(account: &Account, before: &[Account], after: &[Account], bots: &[i64]) -> Vec<i64> {
    bots.iter()
        .copied()
        .filter(|&bot| {
            account.assigned(bot)
                && (account.confirm_bot_ids.binary_search(&bot).is_ok()
                    || (held(before, &account.app, bot) > 1 && held(after, &account.app, bot) == 1))
        })
        .collect()
}

/// How many of `accounts` of `app` are assigned to `bot`.
fn held(accounts: &[Account], app: &str, bot: i64) -> usize {
    accounts
        .iter()
        .filter(|account| account.app == app && account.assigned(bot))
        .count()
}

fn find<'a>(accounts: &'a [Account], id: &str) -> Result<&'a Account, Fault> {
    accounts
        .iter()
        .find(|account| account.id == id)
        .ok_or(Fault::Invalid)
}

/// The account `id`, unless it is only waiting to be removed.
fn editable<'a>(accounts: &'a [Account], id: &str) -> Result<&'a Account, Fault> {
    let account = find(accounts, id)?;
    if account.status == REVOCATION_FAILED {
        return Err(Fault::Conflict);
    }
    Ok(account)
}

/// The account of `expected` among the stored `accounts`, while it and its
/// profile still have the generations of `expected`.
async fn unchanged<'a>(
    tx: &mut Transaction<'_, Postgres>,
    accounts: &'a [Account],
    expected: &Target,
) -> Result<&'a Account, Fault> {
    let account = accounts
        .iter()
        .find(|account| {
            account.id == expected.account.id && account.generation == expected.account.generation
        })
        .ok_or(Fault::Conflict)?;
    let generation: String =
        sqlx::query_scalar("SELECT generation FROM croffle.integration_profiles WHERE id = $1")
            .bind(&account.profile_id)
            .fetch_one(&mut **tx)
            .await?;
    if generation != expected.profile.generation {
        return Err(Fault::Conflict);
    }
    Ok(account)
}

async fn profiles(db: impl PgExecutor<'_>) -> Result<Vec<Profile>, Fault> {
    Ok(sqlx::query_as(
        "SELECT id, name, provider, generation, user_id \
         FROM croffle.integration_profiles ORDER BY position",
    )
    .fetch_all(db)
    .await?)
}

async fn accounts(db: impl PgExecutor<'_>) -> Result<Vec<Account>, Fault> {
    Ok(sqlx::query_as(
        "SELECT id, profile_id, app, label, identity, status, bot_ids, confirm_bot_ids, \
             generation, connection_id, import_user_id \
         FROM croffle.integration_accounts ORDER BY position",
    )
    .fetch_all(db)
    .await?)
}

fn valid_app(app: &str) -> bool {
    (1..=MAX_APP_BYTES).contains(&app.len())
        && app
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

/// The provider's text, shown to the user and stored: bounded, without
/// control characters, and not credential-shaped.
fn check_identity(identity: &str) -> Result<(), Fault> {
    if !bounded(identity, MAX_IDENTITY_BYTES) {
        return Err(Fault::Invalid);
    }
    guard::check(identity)
}

/// Whether `text` has 1 to `max` bytes and no control characters.
fn bounded(text: &str, max: usize) -> bool {
    (1..=max).contains(&text.len()) && !text.chars().any(char::is_control)
}

/// `N` random bytes as lowercase hex.
fn random<const N: usize>() -> Result<String, Fault> {
    let mut bytes = [0_u8; N];
    getrandom::fill(&mut bytes).map_err(|_| Fault::Unavailable)?;
    Ok(hex::encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str, app: &str, bot_ids: Option<&[i64]>, confirm: &[i64]) -> Account {
        Account {
            id: id.to_owned(),
            profile_id: "profile".to_owned(),
            app: app.to_owned(),
            label: id.to_owned(),
            identity: None,
            status: CONNECTED.to_owned(),
            bot_ids: bot_ids.map(<[i64]>::to_vec),
            confirm_bot_ids: confirm.to_vec(),
            generation: String::new(),
            connection_id: String::new(),
            import_user_id: None,
        }
    }

    #[test]
    fn losing_one_of_two_accounts_leaves_the_other_unconfirmed() {
        let work = account("work", "gmail", Some(&[1, 2]), &[]);
        let home = account("home", "gmail", None, &[]);
        let code = account("code", "github", None, &[]);
        let before = [work, home.clone(), code.clone()];
        let after = [home, code];
        // Bot 3 only ever had `home`; the other app is not affected.
        assert_eq!(unconfirmed(&after[0], &before, &after, &[1, 2, 3]), [1, 2]);
        assert!(unconfirmed(&after[1], &before, &after, &[1, 2, 3]).is_empty());
    }

    #[test]
    fn several_left_accounts_are_flagged_only_once_one_remains() {
        let accounts = ["a", "b", "c"].map(|id| account(id, "gmail", Some(&[1]), &[]));
        assert!(unconfirmed(&accounts[0], &accounts, &accounts[..2], &[1]).is_empty());
        assert_eq!(
            unconfirmed(&accounts[0], &accounts[..2], &accounts[..1], &[1]),
            [1]
        );
        // Both lost at once, as when their profile is removed.
        assert_eq!(
            unconfirmed(&accounts[0], &accounts, &accounts[..1], &[1]),
            [1]
        );
    }

    #[test]
    fn a_confirmation_stays_due_until_the_bot_loses_the_account() {
        let before = [account("home", "gmail", Some(&[1, 2]), &[1, 2])];
        let after = [account("home", "gmail", Some(&[2, 3]), &[1, 2])];
        assert_eq!(unconfirmed(&after[0], &before, &after, &[1, 2, 3]), [2]);
    }

    #[test]
    fn internals_are_not_serialized() {
        let mut account = account("id", "gmail", None, &[]);
        account.generation = "internal".to_owned();
        account.connection_id = "internal".to_owned();
        account.import_user_id = Some("internal".to_owned());
        let mut profile = Profile::new(" Home ", COMPOSIO).expect("valid profile");
        profile.user_id = "internal".to_owned();
        profile.generation = "internal".to_owned();
        let text = serde_json::to_string(&(&profile, &account)).expect("serialize");
        assert!(!text.contains("internal"), "{text}");
        assert_eq!(profile.name, "Home");
    }
}
