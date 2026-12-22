//! Optional OAuth sign-in for registered MCP servers: the authorization
//! code flow with PKCE (`S256`) of a public client, started from
//! Settings → Connections → MCP servers. A server without a grant stays
//! anonymous. Discovery, client registration, the token requests, and
//! refresh are [`provider`]'s; the encrypted grants are [`store`]'s.
//!
//! - `GET /api/mcp/oauth` answers `{"enabled":bool,"redirect_uri":"…"|null,
//!   "servers":[{"id":"…","status":"none"|"connected"|"reconnect",
//!   "pending":bool,"outcome":"connected"|"failed"|null}]}` for every
//!   registered server in registration order. `enabled` is whether grants
//!   can be stored ([`store::enabled`]); `redirect_uri` is the callback URL
//!   of the origin the request was sent to (see
//!   [`callback_url`]), `null` when that origin is neither HTTPS nor
//!   loopback HTTP. `pending` and `outcome` describe only flows the
//!   requesting device started: `pending` while one waits for its callback
//!   or exchanges its code; `outcome` for
//!   [`OUTCOME_LIFETIME`] after one ended, `failed` also when it expired
//!   unanswered, and `null` while pending or otherwise.
//! - `POST /api/mcp/oauth` (JSON of at most [`MAX_MCP_OAUTH_BYTES`]) takes
//!   one of:
//!   - `{"op":"start","id":"…","client_id"?:"…","scope"?:"…"}`: discovers
//!     the server's authorization server, registers a public client
//!     dynamically unless `client_id` is given, and answers `{"url":"…"}`,
//!     the authorization URL to open in a new tab of the same browser,
//!     with a `Set-Cookie` binding the flow to that browser (see
//!     [`cookie`]). It replaces the server's earlier flow, from any device.
//!     `unavailable` unless `enabled`, `forbidden` from an origin
//!     without `redirect_uri`, `limited` past [`MAX_FLOWS`] flows;
//!     [`provider::start`]'s faults pass through.
//!   - `{"op":"cancel","id":"…"}`: ends the requesting device's flow for
//!     the server, if any, and answers `{"ok":true}`.
//!   - `{"op":"disconnect","id":"…"}`: forgets the server's grant and any
//!     flow for it, so it is anonymous again, and answers `{"ok":true}`.
//!
//!   An unknown server ID is `invalid`. Cancel and disconnect also expire
//!   the flow cookie. Both routes need `Authorization: Bearer <key>` of an
//!   active device.
//! - `GET /api/mcp/oauth/callback` is the redirect target: the only route
//!   with a query string, without the device key, `GET` only (`HEAD` is
//!   `method_not_allowed` and never touches a flow). It needs the flow's
//!   one-time `state`, the flow cookie, the same callback URL as at start,
//!   an issuer that [`provider::Pending::issuer_matches`], an active
//!   starting device, and a still registered server with the same URL. It
//!   always answers `303 See Other` to the fixed page [`CONNECTED_PATH`]
//!   or [`FAILED_PATH`], with no code or state in the address bar, and
//!   expires the flow cookie of a flow it identified. A wrong cookie or
//!   state leaves the flow waiting; a denial or refused code ends it as
//!   `failed` and keeps an earlier grant.
//!
//! The flows themselves ([`Flows`]: PKCE verifier, cookie digest, callback
//! URL) live only in this process, keyed by the SHA-256 digest of their
//! state, at most one per server, for [`FLOW_LIFETIME`]. PostgreSQL holds
//! only `croffle.mcp_oauth_pending` (server, state digest, starting device,
//! expiry), so a cancel, a disconnect, a new start, a server removal, or a
//! device revocation (which cascades) ends a flow even while its code
//! exchange is on the network: the grant is saved only if, under
//! [`settings::lock_mcp`], that row still exists and is deleted in the
//! same transaction. No lock is held across a network request. A saved
//! grant or a disconnect appends the `settings_changed` event `mcp`.

pub(crate) mod provider;
pub(crate) mod store;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::header::{self, HeaderMap, HeaderValue};
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse as _, Response};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use croffle_proto::v1;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use subtle::ConstantTimeEq as _;
use zeroize::Zeroizing;

use super::{KEY, parsed};
use crate::api::{device, read_json_within, respond};
use crate::http::{self, AppState, MAX_MCP_OAUTH_BYTES};
use crate::ingress::ClientAddr;
use crate::settings::{self, McpServers};
use crate::{Fault, events};

/// Path of the redirect target.
pub(crate) const CALLBACK_PATH: &str = "/api/mcp/oauth/callback";
/// Page a successful callback redirects to.
pub(crate) const CONNECTED_PATH: &str = "/mcp/oauth/connected";
/// Page every other callback redirects to.
pub(crate) const FAILED_PATH: &str = "/mcp/oauth/failed";
/// How long a started flow waits for its callback; also the cookie's
/// `Max-Age` and the bound of a code exchange.
pub(crate) const FLOW_LIFETIME: Duration = Duration::from_secs(600);
/// How long the end of a flow stays visible to its device.
pub(crate) const OUTCOME_LIFETIME: Duration = Duration::from_secs(600);
/// Most flows held at once, ended ones included: one per server, plus
/// those of servers removed within their lifetime.
pub(crate) const MAX_FLOWS: usize = 2 * settings::MAX_MCP_SERVERS;
/// Name prefix of the flow cookie; the server ID follows.
const COOKIE_PREFIX: &str = "croffle_mcp_oauth_";
/// Random bytes of a state and of a cookie value.
const SECRET_BYTES: usize = 32;

const CONNECTED_PAGE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width\"><title>croffle</title></head>\
<body><p>The MCP server is connected. You can close this tab and return to croffle.</p>\
</body></html>";
const FAILED_PAGE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width\"><title>croffle</title></head>\
<body><p>Sign-in did not finish. Close this tab and try again from croffle's \
Settings.</p></body></html>";

/// The OAuth flows of this process, shared by every request.
#[derive(Clone, Default)]
pub(crate) struct Flows(Arc<Mutex<HashMap<[u8; 32], Flow>>>);

struct Flow {
    server: String,
    url: String,
    device: i64,
    /// SHA-256 digest of the flow cookie's value.
    cookie: [u8; 32],
    redirect_uri: String,
    stage: Stage,
    /// When the stage ends: a waiting or exchanging flow then counts as
    /// failed, an ended one is forgotten.
    until: Instant,
}

enum Stage {
    Waiting(provider::Pending),
    Exchanging,
    Done(bool),
}

/// A flow whose callback was accepted, now exchanging.
struct Claimed {
    server: String,
    url: String,
    device: i64,
    secure: bool,
    pending: provider::Pending,
}

impl Flows {
    fn lock(&self) -> MutexGuard<'_, HashMap<[u8; 32], Flow>> {
        let mut flows = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        purge(&mut flows, Instant::now());
        flows
    }

    /// Holds `flow` under `state`, replacing the flows of its server.
    fn insert(&self, state: [u8; 32], flow: Flow) -> Result<(), Fault> {
        let mut flows = self.lock();
        flows.retain(|_, held| held.server != flow.server);
        if flows.len() >= MAX_FLOWS {
            return Err(Fault::Limited);
        }
        flows.insert(state, flow);
        Ok(())
    }

    fn remove(&self, state: &[u8; 32]) {
        self.lock().remove(state);
    }

    /// Takes the waiting flow of `state` for its exchange when the request
    /// carries its cookie and arrived at its callback URL; `None` leaves
    /// every flow as it was.
    fn claim(&self, state: &[u8; 32], headers: &HeaderMap, redirect_uri: &str) -> Option<Claimed> {
        let mut flows = self.lock();
        let flow = flows.get_mut(state)?;
        if !matches!(flow.stage, Stage::Waiting(_)) || flow.redirect_uri != redirect_uri {
            return None;
        }
        let value = cookie_value(headers, &cookie_name(&flow.server))?;
        if !bool::from(digest(value)[..].ct_eq(&flow.cookie[..])) {
            return None;
        }
        let Stage::Waiting(pending) = std::mem::replace(&mut flow.stage, Stage::Exchanging) else {
            return None;
        };
        flow.until = Instant::now() + FLOW_LIFETIME;
        Some(Claimed {
            server: flow.server.clone(),
            url: flow.url.clone(),
            device: flow.device,
            secure: flow.redirect_uri.starts_with("https:"),
            pending,
        })
    }

    /// Records how the exchanging flow of `state` ended, unless it was
    /// replaced or forgotten meanwhile.
    fn finish(&self, state: &[u8; 32], ok: bool) {
        if let Some(flow) = self.lock().get_mut(state)
            && matches!(flow.stage, Stage::Exchanging)
        {
            flow.stage = Stage::Done(ok);
            flow.until = Instant::now() + OUTCOME_LIFETIME;
        }
    }

    /// Forgets `device`'s flow for `server`.
    fn cancel(&self, server: &str, device: i64) {
        self.lock()
            .retain(|_, flow| flow.server != server || flow.device != device);
    }

    /// Forgets every flow for `server`.
    pub(crate) fn forget(&self, server: &str) {
        self.lock().retain(|_, flow| flow.server != server);
    }

    /// `(pending, outcome)` of `device`'s flow per server.
    fn view(&self, device: i64) -> HashMap<String, (bool, Option<bool>)> {
        self.lock()
            .values()
            .filter(|flow| flow.device == device)
            .map(|flow| {
                let state = match flow.stage {
                    Stage::Waiting(_) | Stage::Exchanging => (true, None),
                    Stage::Done(ok) => (false, Some(ok)),
                };
                (flow.server.clone(), state)
            })
            .collect()
    }
}

/// Ends the stages that are over at `now`: a flow still waiting or
/// exchanging fails, an ended one is dropped once its outcome expired.
fn purge(flows: &mut HashMap<[u8; 32], Flow>, now: Instant) {
    flows.retain(|_, flow| {
        if flow.until > now {
            return true;
        }
        if matches!(flow.stage, Stage::Done(_)) {
            return false;
        }
        flow.stage = Stage::Done(false);
        flow.until += OUTCOME_LIFETIME;
        flow.until > now
    });
}

/// Answer of `GET /api/mcp/oauth`.
#[derive(Serialize)]
struct Overview<'a> {
    enabled: bool,
    redirect_uri: Option<String>,
    servers: Vec<ServerState<'a>>,
}

#[derive(Serialize)]
struct ServerState<'a> {
    id: &'a str,
    status: &'static str,
    pending: bool,
    outcome: Option<&'static str>,
}

/// One change of `POST /api/mcp/oauth`.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Op {
    Start {
        id: String,
        #[serde(default)]
        client_id: Option<String>,
        #[serde(default)]
        scope: Option<String>,
    },
    Cancel {
        id: String,
    },
    Disconnect {
        id: String,
    },
}

#[derive(Serialize)]
struct Started {
    url: String,
}

#[derive(Serialize)]
struct Acknowledged {
    ok: bool,
}

/// The authorization server's answer at the callback.
enum Answer {
    Code(Zeroizing<String>),
    Refused,
}

/// `GET /api/mcp/oauth`.
pub(crate) async fn get(State(state): State<AppState>, request: Request) -> Response {
    // Only the parts: the body is not `Sync`, so no reference to the
    // request may live across an `await`.
    let (parts, _) = request.into_parts();
    let redirect_uri = parts
        .extensions
        .get::<ClientAddr>()
        .and_then(|client| callback_url(&parts.headers, client));
    let headers = &parts.headers;
    let read = async {
        let device = device(&state, headers).await?;
        let registry = parsed(settings::get(&state.pool, KEY).await?)?;
        let statuses = store::statuses(&state.pool).await?;
        Ok::<_, Fault>((device, registry, statuses))
    };
    let (device, registry, statuses) = match read.await {
        Ok(read) => read,
        Err(fault) => return http::fault(fault),
    };
    let flows = state.oauth.view(device);
    let overview = Overview {
        enabled: store::enabled(),
        redirect_uri,
        servers: registry
            .servers
            .iter()
            .map(|server| {
                let (pending, outcome) = flows.get(&server.id).copied().unwrap_or_default();
                ServerState {
                    id: &server.id,
                    status: statuses.get(&server.id).copied().unwrap_or("none"),
                    pending,
                    outcome: outcome.map(|ok| if ok { "connected" } else { "failed" }),
                }
            })
            .collect(),
    };
    respond(StatusCode::OK, &overview)
}

/// `POST /api/mcp/oauth`.
pub(crate) async fn post(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let redirect_uri = request
        .extensions()
        .get::<ClientAddr>()
        .and_then(|client| callback_url(request.headers(), client));
    let secure = redirect_uri
        .as_deref()
        .is_some_and(|uri| uri.starts_with("https:"));
    let op: Op = match read_json_within(request, MAX_MCP_OAUTH_BYTES).await {
        Ok(op) => op,
        Err(response) => return response,
    };
    let (result, id) = match op {
        Op::Start {
            id,
            client_id,
            scope,
        } => {
            let started = start(
                &state,
                device,
                redirect_uri,
                &id,
                client_id.as_deref(),
                scope.as_deref(),
            )
            .await;
            return match started {
                Ok((url, value)) => {
                    let mut response = respond(StatusCode::OK, &Started { url });
                    set_cookie(&mut response, &cookie(&id, &value, secure));
                    response
                }
                Err(fault) => http::fault(fault),
            };
        }
        Op::Cancel { id } => (cancel(&state, device, &id).await, id),
        Op::Disconnect { id } => (disconnect(&state, device, &id).await, id),
    };
    match result {
        Ok(()) => {
            let mut response = respond(StatusCode::OK, &Acknowledged { ok: true });
            set_cookie(&mut response, &expired_cookie(&id, secure));
            response
        }
        Err(fault) => http::fault(fault),
    }
}

/// `GET /api/mcp/oauth/callback`.
pub(crate) async fn callback(State(state): State<AppState>, request: Request) -> Response {
    let Some((hash, claimed, answer)) = accept(&state, &request) else {
        return redirect(FAILED_PATH, None);
    };
    let clear = expired_cookie(&claimed.server, claimed.secure);
    // The exchange runs on its own task, so a dropped request never leaves
    // a claimed flow half done.
    let ok = tokio::spawn(complete(state, hash, claimed, answer))
        .await
        .unwrap_or(false);
    redirect(if ok { CONNECTED_PATH } else { FAILED_PATH }, Some(&clear))
}

/// `GET /mcp/oauth/connected`.
pub(crate) async fn connected(uri: Uri) -> Response {
    page(&uri, CONNECTED_PAGE)
}

/// `GET /mcp/oauth/failed`.
pub(crate) async fn failed(uri: Uri) -> Response {
    page(&uri, FAILED_PAGE)
}

/// The callback URL of the origin a request was sent to: its
/// [`http::own_origin`] with [`CALLBACK_PATH`].
fn callback_url(headers: &HeaderMap, client: &ClientAddr) -> Option<String> {
    let mut url = http::own_origin(headers, client)?;
    url.set_path(CALLBACK_PATH);
    Some(url.into())
}

/// Starts a flow for server `id` and returns the authorization URL and the
/// flow cookie's value.
async fn start(
    state: &AppState,
    device: i64,
    redirect_uri: Option<String>,
    id: &str,
    client_id: Option<&str>,
    scope: Option<&str>,
) -> Result<(String, String), Fault> {
    let url = registered(&parsed(settings::get(&state.pool, KEY).await?)?, id)?;
    if !store::enabled() {
        return Err(Fault::Unavailable);
    }
    let redirect_uri = redirect_uri.ok_or(Fault::Forbidden)?;
    let secret = Zeroizing::new(random()?);
    let value = random()?;
    let (pending, authorize) =
        provider::start(&url, &redirect_uri, &secret, client_id, scope).await?;
    let hash = digest(secret.as_bytes());
    let mut tx = state.pool.begin().await?;
    settings::lock_mcp(&mut tx).await?;
    if registered(&current(&mut tx).await?, id)? != url {
        return Err(Fault::Invalid);
    }
    active(&mut tx, device).await?;
    sqlx::query("DELETE FROM croffle.mcp_oauth_pending WHERE expires_at <= now()")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO croffle.mcp_oauth_pending (server_id, state_hash, device_id, expires_at) \
         VALUES ($1, $2, $3, now() + $4 * interval '1 second') \
         ON CONFLICT (server_id) DO UPDATE SET state_hash = EXCLUDED.state_hash, \
         device_id = EXCLUDED.device_id, expires_at = EXCLUDED.expires_at",
    )
    .bind(id)
    .bind(&hash[..])
    .bind(device)
    .bind(FLOW_LIFETIME.as_secs_f64())
    .execute(&mut *tx)
    .await?;
    // Held before the commit, under the MCP lock, so the process holds the
    // flow of the row that commits last.
    state.oauth.insert(
        hash,
        Flow {
            server: id.to_owned(),
            url,
            device,
            cookie: digest(&value),
            redirect_uri,
            stage: Stage::Waiting(pending),
            until: Instant::now() + FLOW_LIFETIME,
        },
    )?;
    if let Err(err) = tx.commit().await {
        state.oauth.remove(&hash);
        return Err(err.into());
    }
    Ok((authorize, value))
}

/// Ends `device`'s flow for server `id`.
async fn cancel(state: &AppState, device: i64, id: &str) -> Result<(), Fault> {
    let mut tx = state.pool.begin().await?;
    settings::lock_mcp(&mut tx).await?;
    registered(&current(&mut tx).await?, id)?;
    sqlx::query("DELETE FROM croffle.mcp_oauth_pending WHERE server_id = $1 AND device_id = $2")
        .bind(id)
        .bind(device)
        .execute(&mut *tx)
        .await?;
    state.oauth.cancel(id, device);
    tx.commit().await?;
    Ok(())
}

/// Forgets server `id`'s grant and flows.
async fn disconnect(state: &AppState, device: i64, id: &str) -> Result<(), Fault> {
    let mut tx = state.pool.begin().await?;
    settings::lock_mcp(&mut tx).await?;
    registered(&current(&mut tx).await?, id)?;
    active(&mut tx, device).await?;
    let removed = store::remove(&mut tx, id).await?;
    if removed.is_some() {
        events::append_in(&mut tx, device, changed()).await?;
    }
    tx.commit().await?;
    state.oauth.forget(id);
    if let Some(generation) = removed {
        store::discard(&state.pool, &generation).await;
        state.events.notify();
    }
    Ok(())
}

/// Checks a callback and claims its flow: a same-origin or Origin-less
/// request whose query holds each of `state`, `code`, `error`, and `iss` at
/// most once, `state` and one of `code` or `error`.
fn accept(state: &AppState, request: &Request) -> Option<([u8; 32], Claimed, Answer)> {
    let headers = request.headers();
    let client = request.extensions().get::<ClientAddr>()?;
    if !http::same_origin(headers, client) {
        return None;
    }
    let redirect_uri = callback_url(headers, client)?;
    let mut secret = None;
    let mut code = None;
    let mut error = None;
    let mut issuer = None;
    for (name, value) in url::form_urlencoded::parse(request.uri().query()?.as_bytes()) {
        let slot = match &*name {
            "state" => &mut secret,
            "code" => &mut code,
            "error" => &mut error,
            "iss" => &mut issuer,
            _ => continue,
        };
        if slot.replace(Zeroizing::new(value.into_owned())).is_some() {
            return None;
        }
    }
    let hash = digest(secret?.as_bytes());
    let answer = match (code, error) {
        (Some(code), None) => Answer::Code(code),
        (None, Some(_)) => Answer::Refused,
        _ => return None,
    };
    let claimed = state.oauth.claim(&hash, headers, &redirect_uri)?;
    let answer = if claimed
        .pending
        .issuer_matches(issuer.as_deref().map(String::as_str))
    {
        answer
    } else {
        Answer::Refused
    };
    Some((hash, claimed, answer))
}

/// Finishes a claimed flow and records its outcome; whether a grant was
/// saved.
async fn complete(state: AppState, hash: [u8; 32], claimed: Claimed, answer: Answer) -> bool {
    let ok = finish(&state, &hash, &claimed, answer)
        .await
        .unwrap_or_else(|fault| {
            tracing::warn!(error = fault.code(), "MCP OAuth callback failed");
            false
        });
    state.oauth.finish(&hash, ok);
    ok
}

/// Exchanges the code of a claimed flow that is still current and saves
/// the grant, ending the flow's row in the same transaction; a refusal only
/// ends the row. A flow that was cancelled, replaced, disconnected,
/// removed, or whose device was revoked meanwhile saves nothing.
async fn finish(
    state: &AppState,
    hash: &[u8; 32],
    claimed: &Claimed,
    answer: Answer,
) -> Result<bool, Fault> {
    let grant = match answer {
        Answer::Code(code) => {
            if !live(&state.pool, hash, claimed).await? {
                return Ok(false);
            }
            match provider::exchange(&claimed.pending, &code).await {
                Ok(grant) => Some(grant),
                Err(fault) => {
                    tracing::warn!(error = fault.code(), "MCP OAuth code exchange failed");
                    None
                }
            }
        }
        Answer::Refused => None,
    };
    let mut tx = state.pool.begin().await?;
    settings::lock_mcp(&mut tx).await?;
    let current =
        registered(&current(&mut tx).await?, &claimed.server).is_ok_and(|url| url == claimed.url);
    // The device row before the flow's row, as a revocation locks them.
    if !current || active(&mut tx, claimed.device).await.is_err() {
        return Ok(false);
    }
    let ended = sqlx::query(
        "DELETE FROM croffle.mcp_oauth_pending \
         WHERE server_id = $1 AND state_hash = $2 AND device_id = $3",
    )
    .bind(&claimed.server)
    .bind(&hash[..])
    .bind(claimed.device)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if !ended {
        return Ok(false);
    }
    let Some(grant) = grant else {
        tx.commit().await?;
        return Ok(false);
    };
    let installed = store::save(&mut tx, &claimed.server, &claimed.url, &grant).await?;
    let appended = events::append_in(&mut tx, claimed.device, changed()).await;
    let committed = match appended {
        Ok(_) => tx.commit().await.map_err(Fault::from),
        Err(fault) => Err(fault),
    };
    match committed {
        Ok(()) => {
            if let Some(old) = installed.superseded {
                store::discard(&state.pool, &old).await;
            }
            state.events.notify();
            Ok(true)
        }
        Err(fault) => {
            store::discard(&state.pool, &installed.generation).await;
            Err(fault)
        }
    }
}

/// Whether a claimed flow's row still exists unexpired for its active
/// device.
async fn live(pool: &PgPool, hash: &[u8; 32], claimed: &Claimed) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.mcp_oauth_pending p \
         JOIN croffle.devices d ON d.id = p.device_id \
         WHERE p.server_id = $1 AND p.state_hash = $2 AND p.device_id = $3 \
         AND d.kind = 'device' AND p.expires_at > now())",
    )
    .bind(&claimed.server)
    .bind(&hash[..])
    .bind(claimed.device)
    .fetch_one(pool)
    .await?)
}

/// The registry inside `tx`, read under [`settings::lock_mcp`].
async fn current(tx: &mut Transaction<'_, Postgres>) -> Result<McpServers, Fault> {
    parsed(settings::current(tx, KEY).await?.map(|(value, _)| value))
}

/// The URL of registered server `id`; `Invalid` for an unknown one.
fn registered(registry: &McpServers, id: &str) -> Result<String, Fault> {
    registry
        .servers
        .iter()
        .find(|server| server.id == id)
        .map(|server| server.url.clone())
        .ok_or(Fault::Invalid)
}

/// Holds off `device`'s revocation until `tx` ends; `Unauthorized` unless it
/// is an active device, `Forbidden` for a node.
pub(crate) async fn active(tx: &mut Transaction<'_, Postgres>, device: i64) -> Result<(), Fault> {
    let node: bool =
        sqlx::query_scalar("SELECT kind = 'node' FROM croffle.devices WHERE id = $1 FOR SHARE")
            .bind(device)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(Fault::Unauthorized)?;
    if node {
        return Err(Fault::Forbidden);
    }
    Ok(())
}

/// The `settings_changed` event `mcp`.
fn changed() -> v1::Event {
    v1::Event {
        kind: settings::EVENT_KIND.to_owned(),
        text: KEY.to_owned(),
        ..v1::Event::default()
    }
}

/// [`SECRET_BYTES`] random bytes, URL-safe base64 without padding.
fn random() -> Result<String, Fault> {
    let mut bytes = Zeroizing::new([0_u8; SECRET_BYTES]);
    getrandom::fill(&mut bytes[..]).map_err(|_| Fault::Unavailable)?;
    Ok(URL_SAFE_NO_PAD.encode(&bytes[..]))
}

fn digest(value: impl AsRef<[u8]>) -> [u8; 32] {
    Sha256::digest(value).into()
}

fn cookie_name(server: &str) -> String {
    format!("{COOKIE_PREFIX}{server}")
}

/// The flow cookie of server `id`: sent only to [`CALLBACK_PATH`], to
/// top-level navigations from other sites (`SameSite=Lax`), never to
/// scripts, for [`FLOW_LIFETIME`], and over HTTPS only when `secure`.
fn cookie(id: &str, value: &str, secure: bool) -> String {
    format!(
        "{}={value}; Path={CALLBACK_PATH}; Max-Age={}; HttpOnly; SameSite=Lax{}",
        cookie_name(id),
        FLOW_LIFETIME.as_secs(),
        if secure { "; Secure" } else { "" },
    )
}

fn expired_cookie(id: &str, secure: bool) -> String {
    format!(
        "{}=; Path={CALLBACK_PATH}; Max-Age=0; HttpOnly; SameSite=Lax{}",
        cookie_name(id),
        if secure { "; Secure" } else { "" },
    )
}

fn set_cookie(response: &mut Response, cookie: &str) {
    if let Ok(value) = HeaderValue::from_str(cookie) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
}

/// The only value of cookie `name` across the `Cookie` headers; `None`
/// when absent or repeated.
fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut found = None;
    for pair in headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
    {
        if let Some((key, value)) = pair.trim().split_once('=')
            && key == name
            && found.replace(value).is_some()
        {
            return None;
        }
    }
    found
}

fn redirect(location: &'static str, cookie: Option<&str>) -> Response {
    let mut response = (
        StatusCode::SEE_OTHER,
        [(header::LOCATION, HeaderValue::from_static(location))],
    )
        .into_response();
    if let Some(cookie) = cookie {
        set_cookie(&mut response, cookie);
    }
    response
}

fn page(uri: &Uri, body: &'static str) -> Response {
    if uri.query().is_some() {
        return http::fault(Fault::Invalid);
    }
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        )],
        body,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderName, Method};

    fn client(https: bool) -> ClientAddr {
        let key = "ab".repeat(32);
        let policy = crate::ingress::IngressPolicy::from_lookup(|name| {
            (name == crate::ingress::PROXY_KEY).then(|| key.clone().into())
        })
        .expect("valid proxy key");
        let mut headers = HeaderMap::new();
        for (name, value) in [
            (crate::ingress::PROXY_KEY_HEADER, key.as_str()),
            (crate::ingress::FORWARDED_FOR_HEADER, "127.0.0.1"),
            (
                HeaderName::from_static("x-forwarded-proto"),
                if https { "https" } else { "http" },
            ),
        ] {
            headers.insert(name, HeaderValue::from_str(value).expect("valid value"));
        }
        policy
            .admit(
                std::net::IpAddr::from([127, 0, 0, 1]),
                &Method::GET,
                &Uri::from_static("/"),
                &mut headers,
            )
            .expect("admitted")
    }

    fn callback_for(hosts: &[&str], https: bool) -> Option<String> {
        let mut headers = HeaderMap::new();
        for host in hosts {
            headers.append(header::HOST, HeaderValue::from_str(host).expect("valid"));
        }
        callback_url(&headers, &client(https))
    }

    #[test]
    fn callback_url_needs_https_or_loopback() {
        assert_eq!(
            callback_for(&["Engine.Example.com:443"], true).as_deref(),
            Some("https://engine.example.com/api/mcp/oauth/callback")
        );
        assert_eq!(
            callback_for(&["127.0.0.1:8080"], false).as_deref(),
            Some("http://127.0.0.1:8080/api/mcp/oauth/callback")
        );
        assert_eq!(
            callback_for(&["localhost"], false).as_deref(),
            Some("http://localhost/api/mcp/oauth/callback")
        );
        assert_eq!(
            callback_for(&["[::1]:8080"], false).as_deref(),
            Some("http://[::1]:8080/api/mcp/oauth/callback")
        );
        for host in [
            "engine.example.com",
            "192.168.1.2:8080",
            "localhost.example.com",
            "",
        ] {
            assert_eq!(callback_for(&[host], false), None, "{host}");
        }
        for host in [
            "user@engine.example.com",
            "engine.example.com/x",
            "engine.example.com?x",
            "engine.example.com#x",
            "engine.example.com:99999",
        ] {
            assert_eq!(callback_for(&[host], true), None, "{host}");
        }
        assert_eq!(callback_for(&[], true), None);
        assert_eq!(
            callback_for(&["engine.example.com", "engine.example.com"], true),
            None
        );
    }

    #[test]
    fn flow_cookie_is_scoped_and_read_exactly_once() {
        let id = "0".repeat(32);
        let set = cookie(&id, "v", true);
        assert_eq!(
            set,
            format!(
                "croffle_mcp_oauth_{id}=v; Path=/api/mcp/oauth/callback; Max-Age=600; \
                 HttpOnly; SameSite=Lax; Secure"
            )
        );
        assert!(!cookie(&id, "v", false).contains("Secure"));
        assert!(expired_cookie(&id, false).contains("Max-Age=0"));
        let name = cookie_name(&id);
        let mut headers = HeaderMap::new();
        headers.append(
            header::COOKIE,
            HeaderValue::from_str(&format!("other=1; {name}=abc")).expect("valid"),
        );
        assert_eq!(cookie_value(&headers, &name), Some("abc"));
        assert_eq!(cookie_value(&headers, "missing"), None);
        headers.append(
            header::COOKIE,
            HeaderValue::from_str(&format!("{name}=def")).expect("valid"),
        );
        assert_eq!(cookie_value(&headers, &name), None, "repeated");
    }

    #[test]
    fn unanswered_flows_fail_then_disappear() {
        let start = Instant::now();
        let mut flows = HashMap::new();
        let ended = |ok| Flow {
            server: "a".to_owned(),
            url: String::new(),
            device: 1,
            cookie: [0; 32],
            redirect_uri: String::new(),
            stage: Stage::Done(ok),
            until: start + FLOW_LIFETIME,
        };
        flows.insert([1; 32], ended(true));
        flows.insert(
            [2; 32],
            Flow {
                stage: Stage::Exchanging,
                server: "b".to_owned(),
                ..ended(false)
            },
        );
        purge(&mut flows, start + FLOW_LIFETIME);
        assert!(!flows.contains_key(&[1; 32]), "an outcome expires");
        assert!(matches!(flows[&[2; 32]].stage, Stage::Done(false)));
        purge(&mut flows, start + FLOW_LIFETIME + OUTCOME_LIFETIME);
        assert!(flows.is_empty());
    }
}
