//! Settings → Connections → Integrations: provider profiles and the app
//! accounts connected through them. The records are [`registry`]'s, the
//! sealed API keys [`vault`]'s, and every provider request [`provider`]'s.
//!
//! - `GET /api/integrations` answers `{"enabled":bool,
//!   "profiles":[{"id":"…","name":"…","provider":"composio"|
//!   "composio_personal"}],
//!   "accounts":[{"id":"…","profile_id":"…","app":"…","label":"…",
//!   "identity":"…"|null,"status":"connected"|"reconnect"|
//!   "revocation_failed","bot_ids":[n]|null,
//!   "imported"?:true}]}`. `enabled` is whether keys can be stored
//!   ([`vault::enabled`]). A `composio_personal` profile has a person's own
//!   key and only their connections, a `composio` one a project's key.
//!   `imported` is there only for an account added by `import`: its
//!   connection is managed at the provider, so croffle neither signs in to
//!   it again nor revokes or deletes it.
//! - `POST /api/integrations` (JSON of at most [`MAX_INTEGRATIONS_BYTES`])
//!   takes one of these and answers `{"ok":true}` unless noted:
//!   - `{"op":"add_profile","provider":"composio","name":"…",
//!     "api_key":"…","org_id"?:"…"}` → `{"id":"…"}` or
//!     `{"organizations":[{"id":"…","name":"…"}]}`: checks the key with the
//!     provider and stores it. A key the provider refuses is `invalid`. A
//!     user key (`uak_…`) makes a `composio_personal` profile. When its
//!     owner is in several organizations, nothing is stored and they are
//!     answered: send the same again with the `org_id` of one. `invalid`
//!     for an organization the owner is not in, and for an `org_id` with a
//!     project key.
//!   - `{"op":"replace_key","id":"…","api_key":"…"}`: `invalid` for a key of
//!     the other kind. A project key is accepted only when it reads a
//!     connection the profile already has, which proves the same project;
//!     `conflict` when it reads none or there is none. A user key is
//!     accepted only for the same person in the same organization, else
//!     `conflict`.
//!   - `{"op":"remove_profile","id":"…"}`: forgets the profile, its key, and
//!     its accounts; the provider keeps their sign-ins.
//!   - `{"op":"apps","profile_id":"…","search":"…","cursor"?:"…"}` →
//!     `{"apps":[{"slug":"…","name":"…"}],"next_cursor":"…"|null}`.
//!   - `{"op":"existing","profile_id":"…","cursor"?:"…"|null}` →
//!     `{"accounts":[{"id":"…","app":"…","identity":"…"|null,
//!     "alias":"…"|null,"needs_user_id":bool,"reason"?:"added"|"disabled"|
//!     "expired"|"pending"|"failed"|"unavailable"}],
//!     "next_cursor":"…"|null}`: a page of all connections of the profile's
//!     project, whoever made them, or for a `composio_personal` profile of
//!     its person's alone. `id` is the provider's. `reason` is there only
//!     for one that cannot be imported now: `added` when an account here,
//!     of any profile, uses it, else its state at the provider;
//!     `needs_user_id` is then false. A page may be empty and still have a
//!     next one.
//!   - `{"op":"import","profile_id":"…","id":"…","app":"…",
//!     "identity":"…"|null,"user_id"?:"…"|null,"label":"…",
//!     "bot_ids":[n]|null}` → `{"id":"…"}`: adds such a connection as an
//!     account without a sign-in, once the provider confirms it again.
//!     `identity` is the one `existing` answered, `user_id` its owner at the
//!     provider, needed when `needs_user_id` and `invalid` for a
//!     `composio_personal` profile. `bot_ids` is never assumed.
//!     `invalid` when the project has no such connection or `user_id` is
//!     missing or not its owner; `conflict` when the connection changed
//!     since, or it, its identity, or the label is already in use.
//!   - `{"op":"start","profile_id":"…","app":"…","reconnect_id"?:"…"}` →
//!     `{"attempt":"…","url":"…"}`: a sign-in page for a new connection.
//!     `conflict` to reconnect an imported account.
//!   - `{"op":"poll","attempt":"…"}` → `{"status":"pending"|"ready"|"failed",
//!     "identity":"…"|null,"same_account":bool}`. `same_account` is true only
//!     when a reconnect signed in with the identity the account already has.
//!     An unknown, expired, or other device's attempt is `failed`. An
//!     `identity` the provider does not vouch for as unique is only shown
//!     here: the account is stored without one.
//!   - `{"op":"finish","attempt":"…","label":"…","bot_ids":[n]|null}` →
//!     `{"id":"…","old_connection_kept":bool}`: connects the account of a
//!     `ready` attempt. The same account keeps its ID, label, and bots,
//!     whatever is sent; a reconnect with another or no identity becomes a
//!     new account without bots and leaves the old one as it was.
//!     `old_connection_kept` is true when the same account was reconnected
//!     but the provider did not confirm deleting the connection this
//!     replaced, so it still holds the earlier sign-in. `conflict` for a
//!     label or identity already connected; the attempt then stays, so
//!     another label can be tried. `invalid` for an attempt that ended, also
//!     because its sign-in is no longer what `poll` reported.
//!   - `{"op":"cancel","attempt":"…"}`: forgets the attempt, if it exists;
//!     `conflict` while it finishes. As with an expired attempt, a sign-in
//!     that was already completed stays at the provider.
//!   - `{"op":"assign","id":"…","bot_ids":[n]|null}` and
//!     `{"op":"rename","id":"…","label":"…"}`.
//!   - `{"op":"disconnect","id":"…","revoke":bool}` →
//!     `{"revoked":bool,"deleted":bool}`: without `revoke` only croffle
//!     forgets the account (both `false`). With it the account is unusable
//!     at once, then revoked and deleted at the provider; it goes away only
//!     once deleted there and otherwise stays as `revocation_failed`, to be
//!     disconnected again, also when the answer is `forbidden` because the
//!     profile's key was refused. `conflict`, changing nothing, to `revoke`
//!     an imported account.
//!
//! Both routes need `Authorization: Bearer <key>` of an active device.
//! Adding or replacing a key and starting a sign-in are `unavailable`
//! unless `enabled`. When the provider refuses a profile's stored key, the
//! answer is `forbidden`, never `unauthorized`, which only ever means the
//! device key.
//!
//! Attempts ([`Flows`]) live only in this process, for [`FLOW_LIFETIME`],
//! and only the device that started one can use it. The sign-in URL is
//! answered once and never kept. No key, URL, or provider text is logged.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Transaction};
use zeroize::Zeroizing;

use super::provider::{Client, Connection, Enrollment};
use super::registry::{self, NewAccount};
use super::{
    Account, COMPOSIO, COMPOSIO_PERSONAL, CONNECTED, Profile, REVOCATION_FAILED, Target, client,
    vault,
};
use crate::api::{device, read_json_within, respond};
use crate::http::{self, MAX_INTEGRATIONS_BYTES};
use crate::services::Services;
use crate::{Fault, guard};

/// How long an attempt waits for its sign-in, and then for being finished.
const FLOW_LIFETIME: Duration = Duration::from_secs(600);
/// Most attempts held at once.
const MAX_FLOWS: usize = 64;
/// Random bytes of an attempt ID.
const ATTEMPT_BYTES: usize = 32;
/// Upper bound for checking what a submitted key opens.
const PROOF_TIMEOUT: Duration = Duration::from_secs(40);
/// Start of a Composio user key, which no other kind of its keys has.
const USER_KEY: &str = "uak_";
/// Upper bound for deleting the connection a reconnect replaced.
const DISCARD_TIMEOUT: Duration = Duration::from_secs(15);

/// The sign-in attempts of this process, shared by every request.
#[derive(Clone, Default)]
pub(crate) struct Flows(Arc<Mutex<HashMap<String, Flow>>>);

#[derive(Clone)]
struct Flow {
    device: i64,
    profile: String,
    app: String,
    connection: String,
    /// The account to reconnect, as it was at the start.
    replaces: Option<Account>,
    /// What the provider reported once the sign-in was complete, which is
    /// what the user confirms by finishing.
    signed: Option<Signed>,
    finishing: bool,
    until: Instant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Signed {
    identity: Option<String>,
    /// Whether `identity` names exactly one app account.
    verified: bool,
    same_account: bool,
}

impl Flow {
    /// The completed sign-in of `connection`. It is the same account only
    /// when the provider vouches for its identity and that is the stored
    /// one, which was verified when it was stored.
    fn signed(&self, connection: Connection) -> Signed {
        let Connection {
            identity, verified, ..
        } = connection;
        Signed {
            same_account: verified
                && identity.is_some()
                && self
                    .replaces
                    .as_ref()
                    .is_some_and(|account| account.identity == identity),
            identity,
            verified,
        }
    }
}

impl Flows {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Flow>> {
        let mut flows = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        flows.retain(|_, flow| flow.until > now);
        flows
    }

    /// `Limited` when no further attempt fits.
    fn room(&self) -> Result<(), Fault> {
        if self.lock().len() >= MAX_FLOWS {
            return Err(Fault::Limited);
        }
        Ok(())
    }

    fn insert(&self, attempt: String, flow: Flow) -> Result<(), Fault> {
        let mut flows = self.lock();
        if flows.len() >= MAX_FLOWS {
            return Err(Fault::Limited);
        }
        flows.insert(attempt, flow);
        Ok(())
    }

    fn get(&self, attempt: &str, device: i64) -> Option<Flow> {
        self.lock()
            .get(attempt)
            .filter(|flow| flow.device == device)
            .cloned()
    }

    /// The device that started `attempt`, if there is one.
    pub(crate) fn starter(&self, attempt: &str) -> Option<i64> {
        self.lock().get(attempt).map(|flow| flow.device)
    }

    /// Records a completed sign-in and gives the user a full lifetime to
    /// finish it. Of concurrent polls the first one counts; `None` when the
    /// attempt ended meanwhile.
    fn ready(&self, attempt: &str, connection: Connection) -> Option<Signed> {
        let mut flows = self.lock();
        let flow = flows.get_mut(attempt)?;
        if flow.signed.is_none() {
            flow.signed = Some(flow.signed(connection));
            flow.until = Instant::now() + FLOW_LIFETIME;
        }
        flow.signed.clone()
    }

    /// Takes `device`'s ready attempt for finishing. `Invalid` for one that
    /// ended, `Conflict` for one not ready or already being finished.
    fn claim(&self, attempt: &str, device: i64) -> Result<(Flow, Signed), Fault> {
        let mut flows = self.lock();
        let flow = flows
            .get_mut(attempt)
            .filter(|flow| flow.device == device)
            .ok_or(Fault::Invalid)?;
        let signed = flow.signed.clone().ok_or(Fault::Conflict)?;
        if flow.finishing {
            return Err(Fault::Conflict);
        }
        flow.finishing = true;
        flow.until = Instant::now() + FLOW_LIFETIME;
        Ok((flow.clone(), signed))
    }

    /// Lets a claimed attempt be finished again.
    fn release(&self, attempt: &str) {
        if let Some(flow) = self.lock().get_mut(attempt) {
            flow.finishing = false;
        }
    }

    fn remove(&self, attempt: &str) {
        self.lock().remove(attempt);
    }

    /// Forgets `device`'s attempt, if any; `Conflict` while it finishes.
    fn cancel(&self, attempt: &str, device: i64) -> Result<(), Fault> {
        let mut flows = self.lock();
        if let Some(flow) = flows.get(attempt)
            && flow.device == device
        {
            if flow.finishing {
                return Err(Fault::Conflict);
            }
            flows.remove(attempt);
        }
        Ok(())
    }

    /// Forgets every attempt of profile `id`.
    fn forget_profile(&self, id: &str) {
        self.lock().retain(|_, flow| flow.profile != id);
    }

    /// Forgets every attempt to reconnect account `id`.
    fn forget_account(&self, id: &str) {
        self.lock().retain(|_, flow| {
            flow.replaces
                .as_ref()
                .is_none_or(|account| account.id != id)
        });
    }
}

/// Answer of `GET /api/integrations`.
#[derive(Serialize)]
struct Overview {
    enabled: bool,
    profiles: Vec<Profile>,
    accounts: Vec<Listed>,
}

impl From<(Vec<Profile>, Vec<Account>)> for Overview {
    fn from((profiles, accounts): (Vec<Profile>, Vec<Account>)) -> Self {
        Self {
            enabled: vault::enabled(),
            profiles,
            accounts: accounts.into_iter().map(Listed::from).collect(),
        }
    }
}

/// An account as Settings lists it, without whose connection it uses.
#[derive(Serialize)]
struct Listed {
    #[serde(flatten)]
    account: Account,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    imported: bool,
}

impl From<Account> for Listed {
    fn from(account: Account) -> Self {
        Self {
            imported: account.import_user_id.is_some(),
            account,
        }
    }
}

/// One request of `POST /api/integrations`. Not `Debug`: it may hold a key.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Op {
    AddProfile {
        provider: String,
        name: String,
        api_key: String,
        #[serde(default)]
        org_id: Option<String>,
    },
    ReplaceKey {
        id: String,
        api_key: String,
    },
    RemoveProfile {
        id: String,
    },
    Apps {
        profile_id: String,
        search: String,
        #[serde(default)]
        cursor: Option<String>,
    },
    Existing {
        profile_id: String,
        #[serde(default)]
        cursor: Option<String>,
    },
    Import(Import),
    Start {
        profile_id: String,
        app: String,
        #[serde(default)]
        reconnect_id: Option<String>,
    },
    Poll {
        attempt: String,
    },
    Finish {
        attempt: String,
        label: String,
        #[serde(deserialize_with = "crate::mcp::required")]
        bot_ids: Option<Vec<i64>>,
    },
    Cancel {
        attempt: String,
    },
    Assign {
        id: String,
        #[serde(deserialize_with = "crate::mcp::required")]
        bot_ids: Option<Vec<i64>>,
    },
    Rename {
        id: String,
        label: String,
    },
    Disconnect {
        id: String,
        revoke: bool,
    },
}

/// The connection to import, as `existing` answered it, and its account.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Import {
    profile_id: String,
    id: String,
    app: String,
    identity: Option<String>,
    #[serde(default)]
    user_id: Option<String>,
    label: String,
    #[serde(deserialize_with = "crate::mcp::required")]
    bot_ids: Option<Vec<i64>>,
}

/// The same public snapshot as [`get`], for `/manage` holding [`registry::lock`].
pub(crate) async fn overview_in(tx: &mut Transaction<'_, Postgres>) -> Result<Value, Fault> {
    let overview = Overview::from(registry::overview_in(tx).await?);
    serde_json::to_value(overview).map_err(|_| Fault::Unavailable)
}

/// Only the `rename` request of [`post`], with the same size and input
/// checks. `/manage` holds [`registry::lock`] and the active device's row.
pub(crate) async fn rename_in(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    body: &Map<String, Value>,
) -> Result<Value, Fault> {
    let Op::Rename { id, label } = asked(body)? else {
        return Err(Fault::Invalid);
    };
    registry::rename_in(tx, device, &id, &label).await?;
    Ok(json!({"ok": true}))
}

/// Only the `apps` and `existing` requests of [`post`], with the same size
/// and input checks. They only read, here and at the provider.
pub(crate) async fn look_up(state: &Services, body: &Map<String, Value>) -> Result<Value, Fault> {
    match asked(body)? {
        Op::Apps {
            profile_id,
            search,
            cursor,
        } => apps(state, &profile_id, &search, cursor.as_deref()).await,
        Op::Existing { profile_id, cursor } => {
            existing(state, &profile_id, cursor.as_deref()).await
        }
        _ => Err(Fault::Invalid),
    }
}

/// `body` as [`post`] reads it.
fn asked(body: &Map<String, Value>) -> Result<Op, Fault> {
    let bytes = serde_json::to_vec(body).map_err(|_| Fault::Invalid)?;
    if bytes.len() > MAX_INTEGRATIONS_BYTES {
        return Err(Fault::Invalid);
    }
    serde_json::from_slice(&bytes).map_err(|_| Fault::Invalid)
}

/// `GET /api/integrations`.
pub(crate) async fn get(State(state): State<Services>, request: Request) -> Response {
    // Only the parts: the body is not `Sync`, so no reference to the
    // request may live across an `await`.
    let (parts, _) = request.into_parts();
    let read = async {
        device(&state, &parts.headers).await?;
        registry::overview(&state.pool).await.map(Overview::from)
    };
    match read.await {
        Ok(overview) => {
            vault::sweep(&state.pool).await;
            respond(StatusCode::OK, &overview)
        }
        Err(fault) => http::fault(fault),
    }
}

/// `POST /api/integrations`.
pub(crate) async fn post(State(state): State<Services>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let device = match device(&state, &parts.headers).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let op: Op =
        match read_json_within(Request::from_parts(parts, body), MAX_INTEGRATIONS_BYTES).await {
            Ok(op) => op,
            Err(response) => return response,
        };
    // On its own task, so a dropped request never leaves a change half done.
    let applied = tokio::spawn(async move { apply(&state, device, op).await }).await;
    match applied.unwrap_or(Err(Fault::Unavailable)) {
        Ok(answer) => respond(StatusCode::OK, &answer),
        Err(fault) => http::fault(fault),
    }
}

async fn apply(state: &Services, device: i64, op: Op) -> Result<Value, Fault> {
    let pool = &state.pool;
    if matches!(
        op,
        Op::AddProfile { .. } | Op::ReplaceKey { .. } | Op::Start { .. }
    ) && !vault::enabled()
    {
        return Err(Fault::Unavailable);
    }
    let answer = match op {
        Op::Apps {
            profile_id,
            search,
            cursor,
        } => return apps(state, &profile_id, &search, cursor.as_deref()).await,
        Op::Existing { profile_id, cursor } => {
            return existing(state, &profile_id, cursor.as_deref()).await;
        }
        Op::Import(new) => {
            let id = import(state, device, new).await?;
            json!({"id": id})
        }
        Op::Start {
            profile_id,
            app,
            reconnect_id,
        } => return start(state, device, &profile_id, app, reconnect_id.as_deref()).await,
        Op::Poll { attempt } => return poll(state, device, &attempt).await,
        Op::Cancel { attempt } => {
            state.integrations.cancel(&attempt, device)?;
            return Ok(json!({"ok": true}));
        }
        Op::Disconnect { id, revoke } => return disconnect(state, device, &id, revoke).await,
        Op::AddProfile {
            provider,
            name,
            api_key,
            org_id,
        } => {
            let key = api_key.into();
            return add_profile(state, device, &provider, &name, key, org_id.as_deref()).await;
        }
        Op::Finish {
            attempt,
            label,
            bot_ids,
        } => finish(state, device, &attempt, &label, bot_ids).await?,
        Op::ReplaceKey { id, api_key } => {
            replace_key(state, device, &id, api_key.into()).await?;
            json!({"ok": true})
        }
        Op::RemoveProfile { id } => {
            let generation = registry::remove_profile(pool, device, &id).await?;
            state.integrations.forget_profile(&id);
            vault::discard(pool, &generation).await;
            json!({"ok": true})
        }
        Op::Assign { id, bot_ids } => {
            registry::assign(pool, device, &id, bot_ids).await?;
            json!({"ok": true})
        }
        Op::Rename { id, label } => {
            registry::rename(pool, device, &id, &label).await?;
            json!({"ok": true})
        }
    };
    state.events.notify();
    state
        .changes
        .publish(croffle_proto::v1::RpcMethod::IntegrationsGet);
    Ok(answer)
}

/// Stores a new profile whose key the provider accepts; answers as
/// documented for `add_profile`.
async fn add_profile(
    state: &Services,
    device: i64,
    provider: &str,
    name: &str,
    key: Zeroizing<String>,
    org_id: Option<&str>,
) -> Result<Value, Fault> {
    if provider != COMPOSIO {
        return Err(Fault::Invalid);
    }
    let user_key = user_key(&key);
    let provider = match (&user_key, org_id) {
        (Some(_), _) => COMPOSIO_PERSONAL,
        (None, None) => COMPOSIO,
        (None, Some(_)) => return Err(Fault::Invalid),
    };
    let profile = Profile::new(name, provider)?;
    let enrolled = proven(async {
        let enrolled = match user_key {
            Some(key) => Client::enroll(&profile, key, org_id).await?,
            None => Enrollment::Ready(key),
        };
        if let Enrollment::Ready(key) = &enrolled {
            Client::new(&profile, key.clone())?.check().await?;
        }
        Ok(enrolled)
    });
    let key = match enrolled.await? {
        Enrollment::Ready(key) => key,
        Enrollment::Choose(organizations) => {
            return Ok(json!({"organizations": organizations}));
        }
    };
    vault::write(&state.pool, &profile, &key)?;
    let added = registry::add_profile(&state.pool, device, &profile).await;
    if added.is_err() {
        // Kept if the row was committed after all.
        vault::discard(&state.pool, &profile.generation).await;
    }
    added?;
    state.events.notify();
    state
        .changes
        .publish(croffle_proto::v1::RpcMethod::IntegrationsGet);
    Ok(json!({"id": profile.id}))
}

/// The submitted `key`, trimmed, when it is a person's own and not a
/// project's.
fn user_key(key: &str) -> Option<Zeroizing<String>> {
    let key = key.trim();
    key.starts_with(USER_KEY).then(|| key.to_owned().into())
}

/// The outcome of `check`ing a key just entered, within [`PROOF_TIMEOUT`].
async fn proven<T>(check: impl Future<Output = Result<T, Fault>>) -> Result<T, Fault> {
    tokio::time::timeout(PROOF_TIMEOUT, check)
        .await
        .unwrap_or(Err(Fault::Unavailable))
        .map_err(submitted)
}

/// Replaces profile `id`'s key by one of the same kind proven to open the
/// same project or, for a personal profile, the same person's connections.
async fn replace_key(
    state: &Services,
    device: i64,
    id: &str,
    key: Zeroizing<String>,
) -> Result<(), Fault> {
    let current = registry::profile(&state.pool, id).await?;
    let mut next = current.clone();
    next.generation = registry::new_generation()?;
    let key = match (current.provider == COMPOSIO_PERSONAL, user_key(&key)) {
        (true, Some(key)) => {
            let previous = client(&state.pool, &current)?;
            proven(async {
                let key = previous.rotate(key).await?;
                Client::new(&next, key.clone())?.check().await?;
                Ok(key)
            })
            .await?
        }
        (false, None) => {
            let (_, mut accounts) = registry::overview(&state.pool).await?;
            accounts.retain(|account| account.profile_id == current.id);
            // The likeliest to still exist at the provider first.
            accounts.sort_by_key(|account| account.status != CONNECTED);
            let client = Client::new(&current, key.clone()).map_err(submitted)?;
            proven(same_project(&client, &accounts)).await?;
            key
        }
        _ => return Err(Fault::Invalid),
    };
    vault::write(&state.pool, &next, &key)?;
    let replaced = registry::replace_key(&state.pool, device, &current, &next.generation).await;
    // Whichever key no profile names; both calls keep one still in use.
    let unused = if replaced.is_ok() { &current } else { &next };
    vault::discard(&state.pool, &unused.generation).await;
    replaced
}

/// Whether `client`'s key reads one of `accounts`' connections, which
/// projects never share; `Conflict` otherwise.
async fn same_project(client: &Client, accounts: &[Account]) -> Result<(), Fault> {
    for account in accounts {
        match client.inspect_account(account).await {
            Ok(_) => return Ok(()),
            // Not in this key's project, or deleted there.
            Err(Fault::Invalid) => {}
            Err(fault) => return Err(fault),
        }
    }
    Err(Fault::Conflict)
}

async fn apps(
    state: &Services,
    profile: &str,
    search: &str,
    cursor: Option<&str>,
) -> Result<Value, Fault> {
    guard::check(search)?;
    let profile = registry::profile(&state.pool, profile).await?;
    let apps = client(&state.pool, &profile)?
        .apps(search, cursor)
        .await
        .map_err(stored)?;
    serde_json::to_value(apps).map_err(|_| Fault::Unavailable)
}

/// One page of the project's connections. One that an account uses is
/// `added`, whatever its state and under any profile: two profiles may hold
/// keys of one project.
async fn existing(state: &Services, profile: &str, cursor: Option<&str>) -> Result<Value, Fault> {
    let profile = registry::profile(&state.pool, profile).await?;
    let mut page = client(&state.pool, &profile)?
        .existing(cursor)
        .await
        .map_err(stored)?;
    let (_, accounts) = registry::overview(&state.pool).await?;
    for candidate in &mut page.accounts {
        if accounts
            .iter()
            .any(|account| account.connection_id == candidate.id)
        {
            candidate.reason = Some("added");
            candidate.needs_user_id = false;
        }
    }
    serde_json::to_value(page).map_err(|_| Fault::Unavailable)
}

/// Adds a connection made elsewhere as an account, with the owner the
/// provider confirms for it now; returns the account's ID.
async fn import(state: &Services, device: i64, new: Import) -> Result<String, Fault> {
    let profile = registry::profile(&state.pool, &new.profile_id).await?;
    let (connection, owner) = client(&state.pool, &profile)?
        .import(
            &new.app,
            &new.id,
            new.identity.as_deref(),
            new.user_id.as_deref(),
        )
        .await
        .map_err(stored)?;
    let account = NewAccount {
        app: &new.app,
        label: &new.label,
        identity: connection
            .identity
            .as_deref()
            .filter(|_| connection.verified),
        connection_id: &new.id,
        bot_ids: new.bot_ids,
        import_user_id: Some(&owner),
    };
    registry::add_account(&state.pool, device, &profile, account).await
}

/// Starts a sign-in to `app`, to reconnect account `reconnect` if given.
async fn start(
    state: &Services,
    device: i64,
    profile: &str,
    app: String,
    reconnect: Option<&str>,
) -> Result<Value, Fault> {
    let profile = registry::profile(&state.pool, profile).await?;
    let replaces = match reconnect {
        Some(id) => {
            let account = registry::target(&state.pool, id).await?.account;
            if account.profile_id != profile.id || account.app != app {
                return Err(Fault::Invalid);
            }
            if account.status == REVOCATION_FAILED || account.import_user_id.is_some() {
                return Err(Fault::Conflict);
            }
            Some(account)
        }
        None => None,
    };
    state.integrations.room()?;
    let link = client(&state.pool, &profile)?
        .start(&app)
        .await
        .map_err(stored)?;
    let mut random = [0_u8; ATTEMPT_BYTES];
    getrandom::fill(&mut random).map_err(|_| Fault::Unavailable)?;
    let attempt = hex::encode(random);
    state.integrations.insert(
        attempt.clone(),
        Flow {
            device,
            profile: profile.id,
            app,
            connection: link.connection_id,
            replaces,
            signed: None,
            finishing: false,
            until: Instant::now() + FLOW_LIFETIME,
        },
    )?;
    Ok(json!({"attempt": attempt, "url": link.url}))
}

async fn poll(state: &Services, device: i64, attempt: &str) -> Result<Value, Fault> {
    let Some(flow) = state.integrations.get(attempt, device) else {
        return Ok(progress("failed", None));
    };
    if let Some(signed) = flow.signed {
        return Ok(progress("ready", Some(signed)));
    }
    let profile = registry::profile(&state.pool, &flow.profile).await?;
    let connection = client(&state.pool, &profile)?
        .inspect(&flow.app, &flow.connection)
        .await;
    let signed = match connection {
        Ok(connection) if connection.status == "pending" => {
            return Ok(progress("pending", None));
        }
        Ok(connection) if connection.status == CONNECTED => {
            state.integrations.ready(attempt, connection)
        }
        // Refused, expired, or not the connection that was started.
        Ok(_) | Err(Fault::Invalid) => {
            state.integrations.remove(attempt);
            None
        }
        Err(fault) => return Err(stored(fault)),
    };
    Ok(match signed {
        Some(signed) => progress("ready", Some(signed)),
        None => progress("failed", None),
    })
}

/// Answer of a poll.
fn progress(status: &str, signed: Option<Signed>) -> Value {
    let (identity, same_account) = signed.map_or((None, false), |signed| {
        (signed.identity, signed.same_account)
    });
    json!({"status": status, "identity": identity, "same_account": same_account})
}

/// Connects the account of a ready attempt; answers as documented for
/// `finish`.
async fn finish(
    state: &Services,
    device: i64,
    attempt: &str,
    label: &str,
    bot_ids: Option<Vec<i64>>,
) -> Result<Value, Fault> {
    let (flow, signed) = state.integrations.claim(attempt, device)?;
    let attached = match unchanged(state, &flow, &signed).await {
        Ok(Some(profile)) => attach(state, device, &profile, &flow, &signed, label, bot_ids).await,
        Ok(None) => {
            state.integrations.remove(attempt);
            return Err(Fault::Invalid);
        }
        Err(fault) => Err(fault),
    };
    if attached.is_ok() {
        state.integrations.remove(attempt);
    } else {
        state.integrations.release(attempt);
    }
    let (id, replaced) = attached?;
    let old_connection_kept = match replaced {
        Some(target) => !discarded(&state.pool, &target).await,
        None => false,
    };
    Ok(json!({"id": id, "old_connection_kept": old_connection_kept}))
}

/// The profile of a claimed attempt, read now, if the provider still
/// reports the sign-in the user confirmed and the account to reconnect, if
/// it is the same one, was not signed in to again meanwhile.
async fn unchanged(
    state: &Services,
    flow: &Flow,
    signed: &Signed,
) -> Result<Option<Profile>, Fault> {
    let profile = registry::profile(&state.pool, &flow.profile).await?;
    let connection = match client(&state.pool, &profile)?
        .inspect(&flow.app, &flow.connection)
        .await
    {
        Ok(connection) => connection,
        Err(Fault::Invalid) => return Ok(None),
        Err(fault) => return Err(stored(fault)),
    };
    let mut same = connection.status == CONNECTED
        && connection.identity == signed.identity
        && connection.verified == signed.verified;
    if let (true, Some(account)) = (signed.same_account, &flow.replaces) {
        let current = registry::target(&state.pool, &account.id).await?.account;
        // Not the generation, which a change of its bots renews too.
        same &=
            current.connection_id == account.connection_id && current.status != REVOCATION_FAILED;
    }
    Ok(same.then_some(profile))
}

/// Stores the connection of a checked attempt: under the reconnected
/// account when it is the same one, else as a new account, which after a
/// reconnect has no bots. Returns the account's ID and, for the same one,
/// the target as it was before.
async fn attach(
    state: &Services,
    device: i64,
    profile: &Profile,
    flow: &Flow,
    signed: &Signed,
    label: &str,
    bot_ids: Option<Vec<i64>>,
) -> Result<(String, Option<Target>), Fault> {
    let pool = &state.pool;
    if let (true, Some(account), Some(identity)) =
        (signed.same_account, &flow.replaces, &signed.identity)
    {
        let target = registry::target(pool, &account.id).await?;
        if target.profile.generation != profile.generation
            || target.account.connection_id != account.connection_id
        {
            return Err(Fault::Conflict);
        }
        registry::reconnect(pool, device, &target, &flow.connection, identity).await?;
        return Ok((target.account.id.clone(), Some(target)));
    }
    let account = NewAccount {
        app: &flow.app,
        label,
        identity: signed.identity.as_deref().filter(|_| signed.verified),
        connection_id: &flow.connection,
        bot_ids: if flow.replaces.is_some() {
            Some(Vec::new())
        } else {
            bot_ids
        },
        import_user_id: None,
    };
    let id = registry::add_account(pool, device, profile, account).await?;
    Ok((id, None))
}

/// Whether the provider deleted the connection of `replaced`, which its
/// account no longer uses. The app's own grant is not revoked: the new
/// connection of the same identity may rest on it.
async fn discarded(pool: &crate::db::PgPool, replaced: &Target) -> bool {
    let discard = async {
        client(pool, &replaced.profile)?
            .discard(&replaced.account.connection_id)
            .await
    };
    match tokio::time::timeout(DISCARD_TIMEOUT, discard)
        .await
        .unwrap_or(Err(Fault::Unavailable))
    {
        Ok(()) => true,
        Err(fault) => {
            tracing::warn!(
                error = fault.code(),
                "replaced integration connection could not be deleted"
            );
            false
        }
    }
}

/// Forgets account `id`, with `revoke` only once the provider deleted it. An
/// imported account's connection is not croffle's to revoke.
async fn disconnect(state: &Services, device: i64, id: &str, revoke: bool) -> Result<Value, Fault> {
    let pool = &state.pool;
    let (mut revoked, mut deleted) = (false, false);
    if revoke {
        let target = registry::target(pool, id).await?;
        if target.account.import_user_id.is_some() {
            return Err(Fault::Conflict);
        }
        // Unusable before the provider is asked, and until it succeeded.
        registry::disconnecting(pool, device, &target).await?;
        state.integrations.forget_account(id);
        state.events.notify();
        state
            .changes
            .publish(croffle_proto::v1::RpcMethod::IntegrationsGet);
        let asked = match client(pool, &target.profile) {
            Ok(client) => client
                .disconnect(&target.account.connection_id)
                .await
                .map_err(stored),
            Err(fault) => Err(fault),
        };
        match asked {
            Ok(result) => (revoked, deleted) = result,
            // The profile's key is at fault, not the account.
            Err(Fault::Forbidden) => return Err(Fault::Forbidden),
            Err(fault) => tracing::warn!(
                error = fault.code(),
                "integration account could not be revoked"
            ),
        }
    }
    if deleted || !revoke {
        registry::remove_account(pool, device, id).await?;
        state.integrations.forget_account(id);
        state.events.notify();
        state
            .changes
            .publish(croffle_proto::v1::RpcMethod::IntegrationsGet);
    }
    Ok(json!({"revoked": revoked, "deleted": deleted}))
}

/// A provider fault under a stored key: `unauthorized` would tell the web
/// UI that the device was revoked. `Forbidden` is an address the engine does
/// not allow, such as an unexpected sign-in host.
fn stored(fault: Fault) -> Fault {
    match fault {
        Fault::Unauthorized => Fault::Forbidden,
        Fault::Forbidden => Fault::Unavailable,
        fault => fault,
    }
}

/// A provider fault under a key just entered: a refused key is bad input.
/// `Forbidden` is as in [`stored`], and would read as a refused stored key.
fn submitted(fault: Fault) -> Fault {
    match fault {
        Fault::Unauthorized => Fault::Invalid,
        Fault::Forbidden => Fault::Unavailable,
        fault => fault,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(identity: Option<&str>) -> Flow {
        Flow {
            device: 1,
            profile: "p".to_owned(),
            app: "gmail".to_owned(),
            connection: "c".to_owned(),
            replaces: Some(Account {
                id: "a".to_owned(),
                profile_id: "p".to_owned(),
                app: "gmail".to_owned(),
                label: "Work".to_owned(),
                identity: identity.map(str::to_owned),
                status: "reconnect".to_owned(),
                bot_ids: None,
                generation: "g".to_owned(),
                connection_id: "old".to_owned(),
                import_user_id: None,
            }),
            signed: None,
            finishing: false,
            until: Instant::now() + FLOW_LIFETIME,
        }
    }

    fn connected(identity: Option<&str>, verified: bool) -> Connection {
        Connection {
            status: "connected".to_owned(),
            identity: identity.map(str::to_owned),
            verified,
        }
    }

    #[test]
    fn only_a_verified_equal_identity_is_the_same_account() {
        let same = |held: Option<&str>, reported: Option<&str>, verified: bool| {
            flow(held)
                .signed(connected(reported, verified))
                .same_account
        };
        let (work, home) = (Some("dana@work.example"), Some("dana@home.example"));
        assert!(same(work, work, true));
        assert!(!same(work, work, false), "a display name proves nothing");
        assert!(!same(work, home, true));
        assert!(!same(work, None, true));
        assert!(!same(None, work, true));
        assert!(!same(None, None, true));
        let new = Flow {
            replaces: None,
            ..flow(None)
        };
        assert!(!new.signed(connected(work, true)).same_account);
    }

    #[test]
    fn an_import_never_assumes_its_bots() {
        let body = json!({
            "op": "import", "profile_id": "p", "id": "ca_1", "app": "gmail",
            "identity": null, "label": "Work",
        });
        assert!(serde_json::from_value::<Op>(body.clone()).is_err());
        let mut every = body;
        every["bot_ids"] = Value::Null;
        assert!(matches!(
            serde_json::from_value(every),
            Ok(Op::Import(Import { bot_ids: None, .. }))
        ));
    }

    #[test]
    fn only_imported_accounts_say_so_and_never_whose_they_are() {
        let account = flow(None).replaces.expect("an account");
        let own = serde_json::to_value(Listed::from(account.clone())).expect("serialize");
        assert_eq!(own.get("imported"), None);
        let imported = Account {
            import_user_id: Some("remote-owner".to_owned()),
            ..account
        };
        let listed = serde_json::to_value(Listed::from(imported)).expect("serialize");
        assert_eq!(listed["imported"], true);
        assert_eq!(listed["id"], "a");
        assert!(!listed.to_string().contains("remote-owner"), "{listed}");
    }

    #[test]
    fn attempts_belong_to_their_device_and_finish_once() {
        let flows = Flows::default();
        flows.insert("x".to_owned(), flow(None)).expect("fits");
        assert!(flows.get("x", 2).is_none());
        assert_eq!(flows.cancel("x", 2), Ok(()));
        assert!(
            flows.get("x", 1).is_some(),
            "another device cancels nothing"
        );
        assert_eq!(flows.claim("x", 1).err(), Some(Fault::Conflict), "pending");

        let first = flows
            .ready("x", connected(Some("dana"), true))
            .expect("held");
        assert_eq!(
            flows.ready("x", connected(Some("eve"), true)),
            Some(first),
            "what the user confirms does not change"
        );
        assert_eq!(flows.claim("x", 2).err(), Some(Fault::Invalid));
        assert!(flows.claim("x", 1).is_ok());
        assert_eq!(flows.claim("x", 1).err(), Some(Fault::Conflict));
        assert_eq!(flows.cancel("x", 1), Err(Fault::Conflict));
        flows.release("x");
        assert!(
            flows.claim("x", 1).is_ok(),
            "a refused label can be retried"
        );
        flows.release("x");
        assert_eq!(flows.cancel("x", 1), Ok(()));
        assert_eq!(
            flows.ready("x", connected(None, false)),
            None,
            "a late poll revives nothing"
        );
        assert_eq!(flows.claim("x", 1).err(), Some(Fault::Invalid));
    }

    #[test]
    fn expired_attempts_disappear_and_free_their_room() {
        let flows = Flows::default();
        for n in 0..MAX_FLOWS {
            flows.insert(n.to_string(), flow(None)).expect("fits");
        }
        assert_eq!(flows.room(), Err(Fault::Limited));
        assert_eq!(
            flows.insert("over".to_owned(), flow(None)),
            Err(Fault::Limited)
        );
        flows
            .0
            .lock()
            .expect("not poisoned")
            .get_mut("0")
            .expect("held")
            .until = Instant::now();
        assert!(flows.get("0", 1).is_none());
        assert_eq!(flows.room(), Ok(()));
    }

    #[test]
    fn a_refused_provider_key_never_reads_as_a_revoked_device() {
        assert_eq!(stored(Fault::Unauthorized), Fault::Forbidden);
        assert_eq!(submitted(Fault::Unauthorized), Fault::Invalid);
        assert_eq!(stored(Fault::Forbidden), Fault::Unavailable);
        assert_eq!(submitted(Fault::Forbidden), Fault::Unavailable);
        assert_eq!(submitted(Fault::Limited), Fault::Limited);
        assert_eq!(submitted(Fault::Conflict), Fault::Conflict);
    }

    #[test]
    fn only_the_prefix_makes_a_key_personal() {
        let personal = |key: &str| user_key(key).map(|key| key.to_string());
        assert_eq!(personal(" uak_fake\n").as_deref(), Some("uak_fake"));
        // Among them a stored personal key as it is sealed.
        for key in ["ak_fake", "oak_fake", "x_uak_fake", r#"{"key":"uak_fake"}"#] {
            assert_eq!(personal(key), None, "{key}");
        }
    }
}
