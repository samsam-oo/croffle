//! Optional OAuth sign-in for registered MCP servers: the authorization
//! code flow with PKCE (`S256`) of a public client, started from
//! Settings → Connections → MCP servers. A server without a grant stays
//! anonymous; one that a node calls never has a grant or a flow.
//! Discovery, client registration, the token requests, and refresh are
//! [`provider`]'s; the encrypted grants are [`store`]'s.
//!
//! - `McpOauthGet` answers `{"enabled":bool,"redirect_uri":"…"|null,
//!   "servers":[{"id":"…","status":"none"|"connected"|"reconnect",
//!   "pending":bool,"outcome":"connected"|"failed"|null}]}` for every
//!   registered server in registration order, always `none` without a flow
//!   for one that a node calls. `enabled` is whether grants can be stored
//!   ([`store::enabled`]); `redirect_uri` is the callback URL of the origin
//!   the request was sent to (see
//!   [`callback_url`]), `null` when that origin is neither HTTPS nor
//!   loopback HTTP. `pending` and `outcome` describe only flows the
//!   requesting device started: `pending` while one waits for its callback
//!   or exchanges its code; `outcome` for
//!   [`OUTCOME_LIFETIME`] after one ended, `failed` also when it expired
//!   unanswered, and `null` while pending or otherwise.
//! - `McpOauthChange` (domain input of at most [`MAX_MCP_OAUTH_BYTES`]) takes
//!   one of:
//!   - `{"op":"start","id":"…","client_id"?:"…","scope"?:"…"}`: discovers
//!     the server's authorization server, registers a public client
//!     dynamically unless `client_id` is given, and answers `{"url":"…"}`,
//!     the authorization URL to open in a new tab of the same browser,
//!     bound to the HttpOnly session proof set by the same-origin `/rpc`
//!     upgrade (see [`bind_rpc`]). No browser proof is returned in the reply.
//!     It replaces the server's earlier flow, from any device.
//!     `unavailable` unless `enabled`, `forbidden` from an origin
//!     without `redirect_uri`, `limited` past [`MAX_FLOWS`] flows;
//!     [`provider::start`]'s faults pass through.
//!   - `{"op":"cancel","id":"…"}`: ends the requesting device's flow for
//!     the server, if any, and answers `{"ok":true}`.
//!   - `{"op":"disconnect","id":"…"}`: forgets the server's grant and any
//!     flow for it, so it is anonymous again, and answers `{"ok":true}`.
//!
//!   A start from the native app carries typed port metadata (internally
//!   [`PORT_HEADER`]), the port on
//!   `127.0.0.1` where the app itself waits for the redirect: whatever origin
//!   the request was sent to, the flow's callback URL is then
//!   `http://127.0.0.1:<port>` with [`CALLBACK_PATH`], and only the app's
//!   `McpOauthNativeComplete` below completes it (see [`native_port`]). No body field chooses a
//!   port or a callback URL.
//!
//!   An unknown server ID, or that of a server a node calls, is `invalid`.
//!   Native cancel and disconnect also expire the per-flow cookie. All
//!   calls need an active device authenticated on `/rpc`.
//! - `GET /api/mcp/oauth/callback` is the redirect target of a flow started
//!   in a browser: the only route here with a query string, without the
//!   device key (`HEAD` is `method_not_allowed` and never touches a flow).
//!   It needs the flow's one-time `state`, the flow cookie, the same callback
//!   URL as at start,
//!   an issuer that [`provider::Pending::issuer_matches`], an active
//!   starting device, and a still registered server with the same URL. It
//!   always answers `303 See Other` to the fixed page [`CONNECTED_PATH`]
//!   or [`FAILED_PATH`], with no code or state in the address bar, and
//!   retains the session proof for other sockets and flows. A wrong cookie or
//!   state leaves the flow waiting; a denial or refused code ends it as
//!   `failed` and keeps an earlier grant. It never completes a flow the
//!   native app started.
//! - `McpOauthNativeComplete` `{"query":"…"}` (at most
//!   [`MAX_MCP_OAUTH_BYTES`]) hands in the query, without its `?`, of the
//!   redirect the native app received. It needs the key of the starting
//!   device, the flow's typed port and cookie metadata, and the same `state` and
//!   issuer as above; it never completes a flow started in a browser. It
//!   answers `{"ok":true}` once the grant is saved, `forbidden` when it fits
//!   no waiting flow, which leaves every flow as it was, and `unavailable`
//!   when the flow ended as `failed`.
//!
//! The flows themselves ([`Flows`]: PKCE verifier, cookie digest, callback
//! URL) live only in this process, keyed by the SHA-256 digest of their
//! state, at most one per server, for [`FLOW_LIFETIME`]. PostgreSQL holds
//! only `croffle.mcp_oauth_pending` (server, state digest, starting device,
//! expiry), so a cancel, a disconnect, a new start, a server removal, a
//! change of its URL or caller, or a device revocation (which cascades) ends
//! a flow even while its code exchange is on the network: the grant is saved
//! only if, under [`settings::lock_mcp`], that row still exists and is
//! deleted in the same transaction. No lock is held across a network
//! request. A saved grant or a disconnect appends the `settings_changed`
//! event `mcp`.
//!
//! A start through [`post_with_completion`] also tells its caller, once, how
//! exactly that flow ended: `true` only after the transaction that saved its
//! grant committed, `false` when it failed or expired, and a closed channel
//! when it was cancelled, replaced, disconnected, or its server removed or
//! given another URL or caller before that commit; whatever comes after it
//! changes nothing. Expiry is noticed at the next use of [`Flows`], so a
//! caller bounds its wait by [`COMPLETION_LIFETIME`] itself.

pub(crate) mod provider;
pub(crate) mod store;

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::db::PgPool;
use axum::extract::{Request, State};
use axum::http::header::{self, HeaderMap, HeaderName, HeaderValue};
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse as _, Response};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use croffle_proto::v1;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use sqlx::{Postgres, Transaction};
use subtle::ConstantTimeEq as _;
use tokio::sync::oneshot;
use zeroize::Zeroizing;

use super::transport::Listed;
use super::{KEY, parsed};
use crate::accounts::ROUTE_BYTES;
use crate::api::{device, read_json_within, respond};
use crate::http::{self, MAX_MCP_OAUTH_BYTES};
use crate::ingress::ClientAddr;
use crate::services::{Route, Services};
use crate::settings::{self, McpServers};
use crate::{Fault, events};

/// Path of the redirect target.
pub(crate) const CALLBACK_PATH: &str = "/api/mcp/oauth/callback";
/// Page a successful callback redirects to.
pub(crate) const CONNECTED_PATH: &str = "/mcp/oauth/connected";
/// Page every other callback redirects to.
pub(crate) const FAILED_PATH: &str = "/mcp/oauth/failed";
/// Header in which the native app names its own callback port.
pub(crate) const PORT_HEADER: HeaderName = HeaderName::from_static("x-croffle-mcp-port");
/// Header browsers add to every request and scripts cannot remove.
const SEC_FETCH_SITE: HeaderName = HeaderName::from_static("sec-fetch-site");
/// How long a started flow waits for its callback; also the cookie's
/// `Max-Age`.
pub(crate) const FLOW_LIFETIME: Duration = Duration::from_secs(600);
/// Bound of everything between an accepted callback and the commit of its
/// grant: the token request, a refresh in flight, and the database.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(60);
/// How long the caller of [`post_with_completion`] waits after a successful
/// start: a callback at the very end of [`FLOW_LIFETIME`], its exchange, and
/// a margin for the commit.
pub(crate) const COMPLETION_LIFETIME: Duration =
    Duration::from_secs(FLOW_LIFETIME.as_secs() + EXCHANGE_TIMEOUT.as_secs() + 5);
/// How long the end of a flow stays visible to its device.
pub(crate) const OUTCOME_LIFETIME: Duration = Duration::from_secs(600);
/// Most flows held at once, ended ones included: one per server, plus
/// those of servers removed within their lifetime.
pub(crate) const MAX_FLOWS: usize = 2 * settings::MAX_MCP_SERVERS;
/// Name prefix of the flow cookie; the server ID follows.
const COOKIE_PREFIX: &str = "croffle_mcp_oauth_";
/// A browser proof is shared by flows, not authentication. Distinct names
/// prevent simultaneous first upgrades from overwriting each other's proof.
const RPC_COOKIE_PREFIX: &str = "croffle_rpc_oauth_";
const SECURE_RPC_COOKIE_PREFIX: &str = "__Host-croffle_rpc_oauth_";
/// Selected only by `bind_rpc`, never accepted from the upgrading client.
const RPC_BINDING: HeaderName = HeaderName::from_static("x-croffle-rpc-oauth-binding");
/// Bytes of a routed state and of a random cookie value.
const SECRET_BYTES: usize = 32;

const CONNECTED_PAGE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width\"><title>Croffle</title></head>\
<body><p>The MCP server is connected. You can close this tab and return to Croffle.</p>\
</body></html>";
const FAILED_PAGE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width\"><title>Croffle</title></head>\
<body><p>Sign-in did not finish. Close this tab and try again from Croffle's \
Settings.</p></body></html>";

/// The OAuth flows of this process, shared by every request.
#[derive(Clone, Default)]
pub(crate) struct Flows(Arc<Mutex<HashMap<[u8; 32], Flow>>>);

struct Flow {
    server: String,
    url: String,
    device: i64,
    /// Name and SHA-256 digest of the callback's proof cookie.
    cookie_name: String,
    cookie: [u8; 32],
    callback: Callback,
    stage: Stage,
    /// When the stage ends: a waiting or exchanging flow then counts as
    /// failed, an ended one is forgotten.
    until: Instant,
    /// Told once whether the flow saved its grant; dropped with a flow that
    /// is forgotten first.
    completion: Option<oneshot::Sender<bool>>,
    /// Dropped when replaced, cancelled, or ended, stopping its timer.
    expiry: Option<oneshot::Sender<()>>,
}

impl Flow {
    /// Ends the flow with its outcome, visible until `until`.
    fn end(&mut self, ok: bool, until: Instant) {
        self.stage = Stage::Done(ok);
        self.until = until;
        drop(self.expiry.take());
        if let Some(completion) = self.completion.take() {
            // Nobody waits any more when the receiver is gone.
            let _ = completion.send(ok);
        }
    }
}

/// Where the redirect of a flow arrives and who may hand it in. A browser
/// flow and a native one never match, even at the same URL.
#[derive(Clone, PartialEq, Eq)]
enum Callback {
    /// At the engine, at this URL.
    Browser(String),
    /// At the native app of `device`, on `127.0.0.1`.
    Native { port: u16, device: i64 },
}

impl Callback {
    fn url(&self) -> Cow<'_, str> {
        match self {
            Self::Browser(url) => url.into(),
            Self::Native { port, .. } => format!("http://127.0.0.1:{port}{CALLBACK_PATH}").into(),
        }
    }
}

/// Proof chosen by the trusted upgrade, or generated for a native start.
struct Binding {
    callback: Callback,
    name: String,
    value: Option<String>,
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

    /// Timer-driven expiry needs no request or device credential. Notify
    /// only when this still-current flow actually transitions to failed.
    fn expire(&self, state: &[u8; 32]) -> bool {
        let now = Instant::now();
        let mut flows = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(flow) = flows.get_mut(state) else {
            return false;
        };
        if flow.until > now || matches!(flow.stage, Stage::Done(_)) {
            return false;
        }
        flow.end(false, flow.until + OUTCOME_LIFETIME);
        true
    }

    /// At most one timer per held flow. Dropping its sender on replacement,
    /// cancellation or completion also drops the timer's workspace handles.
    fn watch(&self, hash: [u8; 32], changes: crate::changes::Changes) {
        let (cancel, cancelled) = oneshot::channel();
        let mut flows = self.lock();
        let Some(flow) = flows.get_mut(&hash) else {
            return;
        };
        let until = flow.until;
        flow.expiry = Some(cancel);
        drop(flows);
        let flows = self.clone();
        tokio::spawn(async move {
            tokio::select! {
                () = tokio::time::sleep_until(until.into()) => {
                    if flows.expire(&hash) {
                        changes.publish(v1::RpcMethod::McpOauthChange);
                    }
                }
                _ = cancelled => {}
            }
        });
    }

    /// Takes the waiting flow of `state` for its exchange when the request
    /// carries its cookie and arrived at its callback; `None` leaves every
    /// flow as it was.
    fn claim(&self, state: &[u8; 32], headers: &HeaderMap, callback: &Callback) -> Option<Claimed> {
        let mut flows = self.lock();
        let flow = flows.get_mut(state)?;
        if !matches!(flow.stage, Stage::Waiting(_)) || flow.callback != *callback {
            return None;
        }
        let value = cookie_value(headers, &flow.cookie_name)?;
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
            pending,
        })
    }

    /// Records how the exchanging flow of `state` ended, unless it was
    /// replaced or forgotten meanwhile.
    fn finish(&self, state: &[u8; 32], ok: bool) {
        if let Some(flow) = self.lock().get_mut(state)
            && matches!(flow.stage, Stage::Exchanging)
        {
            flow.end(ok, Instant::now() + OUTCOME_LIFETIME);
        }
    }

    /// Takes the completion of the flow of `state`, so that forgetting or
    /// replacing the flow no longer closes it.
    fn detach(&self, state: &[u8; 32]) -> Option<oneshot::Sender<bool>> {
        self.lock().get_mut(state)?.completion.take()
    }

    /// The device that started the flow for `server`, if there is one.
    pub(crate) fn starter(&self, server: &str) -> Option<i64> {
        let flows = self.lock();
        let flow = flows.values().find(|flow| flow.server == server)?;
        Some(flow.device)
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
        flow.end(false, flow.until + OUTCOME_LIFETIME);
        flow.until > now
    });
}

/// Answer of `McpOauthGet`.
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

/// One change of `McpOauthChange`.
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

/// Body of `McpOauthNativeComplete`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Relayed {
    /// The query of the redirect as it arrived, without its `?`.
    query: String,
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

/// `McpOauthGet`, using only trusted upgrade context.
pub(crate) async fn get(State(state): State<Services>, request: Request) -> Response {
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

/// `McpOauthChange`, using only trusted upgrade context.
pub(crate) async fn post(state: State<Services>, request: Request) -> Response {
    post_with_completion(state, request, None).await
}

/// [`post`], where `completion` learns how the flow of a successful start
/// ended (see the [module](self)). It is dropped with any other answer.
pub(crate) async fn post_with_completion(
    State(state): State<Services>,
    request: Request,
    completion: Option<oneshot::Sender<bool>>,
) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let client = request.extensions().get::<ClientAddr>();
    let secure = client.is_some_and(|client| client.https());
    let callback = match native_port(request.headers()) {
        Ok(Some(port)) => Some(Callback::Native { port, device }),
        Ok(None) => client
            .and_then(|client| callback_url(request.headers(), client))
            .map(Callback::Browser),
        Err(fault) => return http::fault(fault),
    };
    let browser_proof = browser_binding(request.headers());
    let native = matches!(callback, Some(Callback::Native { .. }));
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
                callback.and_then(|callback| {
                    let proof = if native {
                        Some((cookie_name(&id), None))
                    } else {
                        browser_proof.map(|(name, value)| (name, Some(value)))
                    };
                    proof.map(|(name, value)| Binding {
                        callback,
                        name,
                        value,
                    })
                }),
                &id,
                client_id.as_deref(),
                scope.as_deref(),
                completion,
            )
            .await;
            return match started {
                Ok((url, value)) => {
                    let mut response = respond(StatusCode::OK, &Started { url });
                    if let Some(value) = value {
                        set_cookie(&mut response, &cookie(&id, &value, secure));
                    }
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
            if native {
                set_cookie(&mut response, &expired_cookie(&id, secure));
            }
            response
        }
        Err(fault) => http::fault(fault),
    }
}

/// `GET /api/mcp/oauth/callback`.
pub(crate) async fn callback<S: Route>(State(state): State<S>, request: Request) -> Response {
    let (parts, _) = request.into_parts();
    let headers = &parts.headers;
    let Some(client) = parts
        .extensions
        .get::<ClientAddr>()
        .filter(|client| http::same_origin(headers, client))
    else {
        return redirect(FAILED_PATH, None);
    };
    let (Some(url), Some(query)) = (callback_url(headers, client), parts.uri.query()) else {
        return redirect(FAILED_PATH, None);
    };
    let Some(route) = callback_route(query) else {
        return redirect(FAILED_PATH, None);
    };
    let Ok(member) = state.by_route(&route).await else {
        return redirect(FAILED_PATH, None);
    };
    let state = member.as_ref().unwrap_or(&state).services().clone();
    if state.auth.active().await.is_err() {
        return redirect(FAILED_PATH, None);
    }
    let Some((hash, claimed, answer)) =
        accept(&state.oauth, headers, &Callback::Browser(url), query)
    else {
        return redirect(FAILED_PATH, None);
    };
    // The browser proof also binds other waiting flows and sockets. Never
    // clear or rotate it when one flow completes.
    // The exchange runs on its own task, so a dropped request never leaves
    // a claimed flow half done.
    let ok = tokio::spawn(complete(state, hash, claimed, answer))
        .await
        .unwrap_or(false);
    redirect(if ok { CONNECTED_PATH } else { FAILED_PATH }, None)
}

/// A browser has no device bearer on the return trip. Use only the route
/// from `state`; `accept` still requires the full one-time state, cookie,
/// issuer and callback URL to match, and rejects duplicate parameters.
fn callback_route(query: &str) -> Option<[u8; ROUTE_BYTES]> {
    let (_, encoded) =
        url::form_urlencoded::parse(query.as_bytes()).find(|(name, _)| name == "state")?;
    let mut bytes = Zeroizing::new([0_u8; SECRET_BYTES]);
    let len = URL_SAFE_NO_PAD
        .decode_slice(encoded.as_bytes(), &mut bytes[..])
        .ok()?;
    if len != SECRET_BYTES {
        return None;
    }
    bytes[..ROUTE_BYTES].try_into().ok()
}

/// `McpOauthNativeComplete`, never exposed as an HTTP POST.
pub(crate) async fn native_callback(State(state): State<Services>, request: Request) -> Response {
    let port = match native_port(request.headers()) {
        Ok(Some(port)) => port,
        Ok(None) => return http::fault(Fault::Invalid),
        Err(fault) => return http::fault(fault),
    };
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let headers = request.headers().clone();
    let query = match read_json_within(request, MAX_MCP_OAUTH_BYTES).await {
        Ok(Relayed { query }) => Zeroizing::new(query),
        Err(response) => return response,
    };
    let callback = Callback::Native { port, device };
    let Some((hash, claimed, answer)) = accept(&state.oauth, &headers, &callback, &query) else {
        return http::fault(Fault::Forbidden);
    };
    // On its own task, as in `callback`.
    let ok = tokio::spawn(complete(state, hash, claimed, answer))
        .await
        .unwrap_or(false);
    if ok {
        respond(StatusCode::OK, &Acknowledged { ok })
    } else {
        http::fault(Fault::Unavailable)
    }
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

/// Bind browser OAuth starts to a proof delivered only as an HttpOnly
/// cookie on this same-origin upgrade. This is not device authentication.
/// A session cookie outlives a socket and its pending flows; individual
/// one-time states and their database rows still expire after ten minutes.
pub(crate) fn bind_rpc(
    headers: &mut HeaderMap,
    client: &ClientAddr,
) -> Result<Option<HeaderValue>, Fault> {
    headers.remove(RPC_BINDING);
    if !headers.contains_key(header::ORIGIN) {
        return Ok(None);
    }
    if !http::same_origin(headers, client) {
        return Err(Fault::Forbidden);
    }
    if callback_url(headers, client).is_none() {
        return Ok(None);
    }
    let prefix = if client.https() {
        SECURE_RPC_COOKIE_PREFIX
    } else {
        RPC_COOKIE_PREFIX
    };
    // Reuse a unique, well-formed proof. Do not overwrite any other cookie:
    // parallel first upgrades may both have arrived without cookies.
    let existing = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|header| header.to_str().ok())
        .flat_map(|header| header.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .map(|(name, _)| name)
        .filter(|name| name.strip_prefix(prefix).is_some_and(valid_secret))
        .filter(|name| cookie_value(headers, name).is_some_and(valid_secret))
        .min()
        .map(str::to_owned);
    let (name, set) = if let Some(name) = existing {
        (name, None)
    } else {
        let name = format!("{prefix}{}", random()?);
        let pair = format!("{name}={}", random()?);
        let set = HeaderValue::from_str(&format!(
            "{pair}; Path=/; HttpOnly; SameSite=Lax{}",
            if client.https() { "; Secure" } else { "" },
        ))
        .map_err(|_| Fault::Unavailable)?;
        headers.append(
            header::COOKIE,
            HeaderValue::from_str(&pair).map_err(|_| Fault::Unavailable)?,
        );
        (name, Some(set))
    };
    headers.insert(
        RPC_BINDING,
        HeaderValue::from_str(&name).map_err(|_| Fault::Unavailable)?,
    );
    Ok(set)
}

fn valid_secret(value: &str) -> bool {
    let mut bytes = Zeroizing::new([0_u8; SECRET_BYTES]);
    value.len() == 43
        && URL_SAFE_NO_PAD.decode_slice(value, &mut bytes[..]).ok() == Some(SECRET_BYTES)
}

fn browser_binding(headers: &HeaderMap) -> Option<(String, String)> {
    let name = headers.get(RPC_BINDING)?.to_str().ok()?;
    let value = cookie_value(headers, name)?;
    valid_secret(value).then(|| (name.to_owned(), value.to_owned()))
}

/// The port of the native app's own callback, from its one [`PORT_HEADER`]:
/// a plain decimal from 1024 to 65535, or `Invalid`. `None` without the
/// header. Only the app itself may send it: with an `Origin`, the engine's
/// own included, or a `Sec-Fetch-Site`, the request comes from a web page
/// and is `Forbidden`.
pub(crate) fn native_port(headers: &HeaderMap) -> Result<Option<u16>, Fault> {
    let mut ports = headers.get_all(PORT_HEADER).iter();
    let Some(port) = ports.next() else {
        return Ok(None);
    };
    if headers.contains_key(header::ORIGIN) || headers.contains_key(SEC_FETCH_SITE) {
        return Err(Fault::Forbidden);
    }
    if ports.next().is_some() {
        return Err(Fault::Invalid);
    }
    port.to_str()
        .ok()
        .filter(|port| !port.starts_with('0') && port.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|port| port.parse().ok())
        .filter(|port| *port >= 1024)
        .map(Some)
        .ok_or(Fault::Invalid)
}

/// Starts a flow for server `id` and returns the authorization URL and the
/// flow cookie's value.
async fn start(
    state: &Services,
    device: i64,
    callback: Option<Binding>,
    id: &str,
    client_id: Option<&str>,
    scope: Option<&str>,
    completion: Option<oneshot::Sender<bool>>,
) -> Result<(String, Option<Zeroizing<String>>), Fault> {
    let url = registered(&parsed(settings::get(&state.pool, KEY).await?)?, id)?;
    if !store::enabled() {
        return Err(Fault::Unavailable);
    }
    let Binding {
        callback,
        name: cookie_name,
        value,
    } = callback.ok_or(Fault::Forbidden)?;
    let native = matches!(callback, Callback::Native { .. });
    let bytes = Zeroizing::new(state.auth.credential().await?);
    let secret = Zeroizing::new(URL_SAFE_NO_PAD.encode(&bytes[..]));
    let value = Zeroizing::new(value.map_or_else(random, Ok)?);
    let listed = Listed::for_pool(&state.pool);
    let (pending, authorize) =
        provider::start(&url, &callback.url(), &secret, client_id, scope, listed).await?;
    let hash = digest(secret.as_bytes());
    let mut tx = state.pool.begin().await?;
    settings::lock_mcp(&mut tx).await?;
    if registered(&current(&mut tx).await?, id)? != url {
        return Err(Fault::Invalid);
    }
    active(&mut tx, device).await?;
    // Not yet the row of a callback accepted just before its expiry.
    sqlx::query(
        "DELETE FROM croffle.mcp_oauth_pending \
         WHERE expires_at <= now() - $1 * interval '1 second'",
    )
    .bind(EXCHANGE_TIMEOUT.as_secs_f64())
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO croffle.mcp_oauth_pending (server_id, state_hash, device_id, expires_at) \
         VALUES ($1, $2, $3, now() + $4 * interval '1 second') \
         ON CONFLICT (workspace_id, server_id) DO UPDATE SET state_hash = EXCLUDED.state_hash, \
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
            cookie_name,
            cookie: digest(value.as_bytes()),
            callback,
            stage: Stage::Waiting(pending),
            until: Instant::now() + FLOW_LIFETIME,
            completion,
            expiry: None,
        },
    )?;
    if let Err(err) = tx.commit().await {
        state.oauth.remove(&hash);
        return Err(err.into());
    }
    state.oauth.watch(hash, state.changes.clone());
    // Only native callers receive a per-flow cookie. The browser's proof
    // stays in the trusted handshake headers, never in an RPC reply.
    Ok((authorize, native.then_some(value)))
}

/// Ends `device`'s flow for server `id`.
async fn cancel(state: &Services, device: i64, id: &str) -> Result<(), Fault> {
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
async fn disconnect(state: &Services, device: i64, id: &str) -> Result<(), Fault> {
    let mut tx = state.pool.begin().await?;
    settings::lock_mcp(&mut tx).await?;
    registered(&current(&mut tx).await?, id)?;
    active(&mut tx, device).await?;
    let removed = store::remove(&mut tx, id).await?;
    if removed.is_some() {
        events::append_in(&mut tx, device, changed()).await?;
    }
    // Under the MCP lock, so it never forgets a flow started afterwards.
    state.oauth.forget(id);
    tx.commit().await?;
    if let Some(generation) = removed {
        store::discard(&state.pool, &generation).await;
        state.events.notify();
    }
    Ok(())
}

/// Claims the flow of the redirect that arrived at `callback` with `query`,
/// which holds each of `state`, `code`, `error`, and `iss` at most once,
/// `state` and one of `code` or `error`; `headers` carry the flow's cookie.
fn accept(
    flows: &Flows,
    headers: &HeaderMap,
    callback: &Callback,
    query: &str,
) -> Option<([u8; 32], Claimed, Answer)> {
    let mut secret = None;
    let mut code = None;
    let mut error = None;
    let mut issuer = None;
    for (name, value) in url::form_urlencoded::parse(query.as_bytes()) {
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
    let claimed = flows.claim(&hash, headers, callback)?;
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
async fn complete(state: Services, hash: [u8; 32], claimed: Claimed, answer: Answer) -> bool {
    let ok = finish(&state, &hash, &claimed, answer)
        .await
        .unwrap_or_else(|fault| {
            tracing::warn!(error = fault.code(), "MCP OAuth callback failed");
            false
        });
    // Already recorded when it came to the commit of a grant.
    state.oauth.finish(&hash, ok);
    // The unauthenticated external callback has no domain RPC response to
    // invalidate the initiating device's pending/outcome view.
    state.changes.publish(v1::RpcMethod::McpOauthChange);
    ok
}

/// Commits the grant of a claimed flow that [`save`] prepared within
/// [`EXCHANGE_TIMEOUT`], and records the result before any cleanup; whether
/// a grant was saved.
async fn finish(
    state: &Services,
    hash: &[u8; 32],
    claimed: &Claimed,
    answer: Answer,
) -> Result<bool, Fault> {
    let saved = tokio::time::timeout(EXCHANGE_TIMEOUT, save(state, hash, claimed, answer))
        .await
        .map_err(|_| Fault::Unavailable)??;
    let Some((tx, installed)) = saved else {
        return Ok(false);
    };
    // `tx` still holds the MCP lock, so the flow is current here, and what
    // ends or replaces it from now on comes after this commit.
    let completion = state.oauth.detach(hash);
    let committed = tx.commit().await;
    let ok = committed.is_ok();
    state.oauth.finish(hash, ok);
    if let Some(completion) = completion {
        // Nobody waits any more when the receiver is gone.
        let _ = completion.send(ok);
    }
    if let Err(err) = committed {
        store::discard(&state.pool, &installed.generation).await;
        return Err(err.into());
    }
    if let Some(old) = installed.superseded {
        store::discard(&state.pool, &old).await;
    }
    state.events.notify();
    Ok(true)
}

/// Exchanges the code of a claimed flow that is still current and saves
/// the grant, ending the flow's row in the same transaction, which is
/// returned uncommitted and holding the MCP lock; a refusal only ends the
/// row. A flow that was cancelled, replaced, disconnected, or whose server
/// was removed or given another URL or caller, or whose device was revoked
/// meanwhile saves nothing.
async fn save(
    state: &Services,
    hash: &[u8; 32],
    claimed: &Claimed,
    answer: Answer,
) -> Result<Option<(Transaction<'static, Postgres>, store::Installed)>, Fault> {
    let grant = match answer {
        Answer::Code(code) => {
            match live(&state.pool, hash, claimed).await? {
                Some(true) => {}
                Some(false) => return Ok(None),
                // Ended by someone who may not have forgotten the flow yet:
                // its completion closes instead of hearing a failure. The
                // same below.
                None => {
                    drop(state.oauth.detach(hash));
                    return Ok(None);
                }
            }
            let listed = Listed::for_pool(&state.pool);
            match provider::exchange(&claimed.pending, &code, listed).await {
                Ok(grant) => Some(grant),
                Err(fault) => {
                    tracing::warn!(error = fault.code(), "MCP OAuth code exchange failed");
                    None
                }
            }
        }
        Answer::Refused => None,
    };
    state.auth.active().await?;
    let mut tx = state.pool.begin().await?;
    settings::lock_mcp(&mut tx).await?;
    let current =
        registered(&current(&mut tx).await?, &claimed.server).is_ok_and(|url| url == claimed.url);
    if !current {
        drop(state.oauth.detach(hash));
        return Ok(None);
    }
    // The device row before the flow's row, as a revocation locks them.
    if active(&mut tx, claimed.device).await.is_err() {
        return Ok(None);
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
        drop(state.oauth.detach(hash));
        return Ok(None);
    }
    let Some(grant) = grant else {
        tx.commit().await?;
        return Ok(None);
    };
    let installed =
        store::save(&state.pool, &mut tx, &claimed.server, &claimed.url, &grant).await?;
    if let Err(fault) = events::append_in(&mut tx, claimed.device, changed()).await {
        // Not while this transaction holds its locks and connection.
        drop(tx);
        store::discard(&state.pool, &installed.generation).await;
        return Err(fault);
    }
    Ok(Some((tx, installed)))
}

/// Whether a claimed flow's row is unexpired; `None` when it no longer
/// exists for its active device.
async fn live(pool: &PgPool, hash: &[u8; 32], claimed: &Claimed) -> Result<Option<bool>, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT p.expires_at > now() FROM croffle.mcp_oauth_pending p \
         JOIN croffle.devices d ON d.id = p.device_id \
         WHERE p.server_id = $1 AND p.state_hash = $2 AND p.device_id = $3 \
         AND d.kind = 'device'",
    )
    .bind(&claimed.server)
    .bind(&hash[..])
    .bind(claimed.device)
    .fetch_optional(pool)
    .await?)
}

/// The registry inside `tx`, read under [`settings::lock_mcp`].
async fn current(tx: &mut Transaction<'_, Postgres>) -> Result<McpServers, Fault> {
    parsed(settings::current(tx, KEY).await?.map(|(value, _)| value))
}

/// The URL of registered server `id`; `Invalid` for an unknown one and for
/// one that a node calls, which never signs in.
fn registered(registry: &McpServers, id: &str) -> Result<String, Fault> {
    registry
        .servers
        .iter()
        .find(|server| server.id == id && server.node_id.is_none())
        .and_then(|server| server.url.clone())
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
    use axum::http::Method;
    use tokio::sync::oneshot::error::TryRecvError;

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
    fn rpc_browser_proof_is_upgrade_only_host_scoped_and_reused() {
        let mut headers = HeaderMap::from_iter([
            (header::HOST, HeaderValue::from_static("engine.example.com")),
            (
                header::ORIGIN,
                HeaderValue::from_static("https://engine.example.com"),
            ),
            (RPC_BINDING, HeaderValue::from_static("attacker")),
        ]);
        let set = bind_rpc(&mut headers, &client(true))
            .expect("same origin")
            .expect("new proof");
        let set = set.to_str().expect("cookie");
        assert!(set.starts_with(SECURE_RPC_COOKIE_PREFIX));
        assert!(set.ends_with("; Path=/; HttpOnly; SameSite=Lax; Secure"));
        assert!(!set.contains("Domain="));
        assert!(
            !set.contains("Max-Age="),
            "proof lasts for the browser session"
        );
        let bound = browser_binding(&headers).expect("trusted proof");
        assert_ne!(bound.0, "attacker");
        let first = headers.clone();
        assert!(
            bind_rpc(&mut headers, &client(true))
                .expect("reconnect")
                .is_none()
        );
        assert_eq!(browser_binding(&headers), Some(bound));
        assert_eq!(headers.get(header::COOKIE), first.get(header::COOKIE));

        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        assert_eq!(bind_rpc(&mut headers, &client(true)), Err(Fault::Forbidden));
        assert!(
            browser_binding(&headers).is_none(),
            "failed upgrades retain no binding"
        );
        headers.remove(header::ORIGIN);
        headers.insert(RPC_BINDING, HeaderValue::from_static("attacker"));
        assert!(
            bind_rpc(&mut headers, &client(true))
                .expect("native")
                .is_none()
        );
        assert!(
            browser_binding(&headers).is_none(),
            "native cannot select a browser proof"
        );
    }

    #[test]
    fn simultaneous_browser_upgrades_and_callbacks_do_not_invalidate_other_flows() {
        let origin = HeaderMap::from_iter([
            (header::HOST, HeaderValue::from_static("engine.example.com")),
            (
                header::ORIGIN,
                HeaderValue::from_static("https://engine.example.com"),
            ),
        ]);
        let mut first = origin.clone();
        let mut second = origin.clone();
        bind_rpc(&mut first, &client(true)).expect("first upgrade");
        bind_rpc(&mut second, &client(true)).expect("concurrent upgrade");
        let (first_name, first_value) = browser_binding(&first).expect("first proof");
        let (second_name, second_value) = browser_binding(&second).expect("second proof");
        assert_ne!(first_name, second_name, "no shared Set-Cookie name to race");
        let callback =
            Callback::Browser("https://engine.example.com/api/mcp/oauth/callback".into());
        let flows = Flows::default();
        for (state, server, name, value) in [
            ("first", "a", &first_name, &first_value),
            ("second", "b", &second_name, &second_value),
        ] {
            let mut flow = waiting(server, callback.clone(), None);
            flow.cookie_name = name.clone();
            flow.cookie = digest(value);
            flows.insert(digest(state), flow).expect("start");
        }
        let query = |state| format!("state={state}&code=c&iss=https%3A%2F%2Fauth.example.com");
        assert!(accept(&flows, &second, &callback, &query("first")).is_none());
        let mut browser = first.clone();
        browser.append(header::COOKIE, second[header::COOKIE].clone());
        let mut duplicate = browser.clone();
        duplicate.append(header::COOKIE, first[header::COOKIE].clone());
        assert!(accept(&flows, &duplicate, &callback, &query("first")).is_none());
        assert!(accept(&flows, &browser, &callback, &query("first")).is_some());
        flows.finish(&digest("first"), true);
        assert!(accept(&flows, &browser, &callback, &query("second")).is_some());
        assert!(accept(&flows, &browser, &callback, &query("first")).is_none());
    }

    #[test]
    fn native_port_is_one_plain_unprivileged_port_no_page_can_send() {
        let port = |ports: &[&str], extra: Option<(HeaderName, &'static str)>| {
            let mut headers = HeaderMap::new();
            for port in ports {
                headers.append(PORT_HEADER, HeaderValue::from_str(port).expect("valid"));
            }
            if let Some((name, value)) = extra {
                headers.insert(name, HeaderValue::from_static(value));
            }
            native_port(&headers)
        };
        assert_eq!(port(&[], None), Ok(None));
        assert_eq!(port(&["1024"], None), Ok(Some(1024)));
        assert_eq!(port(&["65535"], None), Ok(Some(65535)));
        for bad in [
            "",
            "0",
            "80",
            "1023",
            "65536",
            "99999999999999999999",
            "+8080",
            "-8080",
            "08080",
            " 8080",
            "8080 ",
            "8080,8081",
            "0x1f90",
            "8080/x",
            "8080@engine.example.com",
        ] {
            assert_eq!(port(&[bad], None), Err(Fault::Invalid), "{bad:?}");
        }
        assert_eq!(port(&["8080", "8080"], None), Err(Fault::Invalid));
        for page in [
            (header::ORIGIN, "http://127.0.0.1:8080"),
            (header::ORIGIN, "null"),
            (SEC_FETCH_SITE, "same-origin"),
            (SEC_FETCH_SITE, "none"),
        ] {
            assert_eq!(port(&["8080"], Some(page)), Err(Fault::Forbidden));
        }
        // An ordinary page's request is not affected.
        let page = (header::ORIGIN, "http://127.0.0.1:8080");
        assert_eq!(port(&[], Some(page)), Ok(None));
    }

    #[test]
    fn a_start_body_never_chooses_the_callback() {
        for field in ["port", "redirect_uri", "callback", "origin"] {
            let body = serde_json::json!({"op": "start", "id": "a", field: "8080"});
            assert!(serde_json::from_value::<Op>(body).is_err(), "{field}");
        }
    }

    /// Device 1's flow for `server`, waiting at `callback` with the cookie
    /// value `cookie`.
    fn waiting(
        server: &str,
        callback: Callback,
        completion: Option<oneshot::Sender<bool>>,
    ) -> Flow {
        let pending = serde_json::from_value(serde_json::json!({
            "issuer": "https://auth.example.com",
            "iss_required": true,
            "token_endpoint": "https://auth.example.com/token",
            "client_id": "c",
            "redirect_uri": "",
            "resource": "https://mcp.example.com/mcp",
            "verifier": "v",
        }))
        .expect("pending flow");
        Flow {
            server: server.to_owned(),
            url: String::new(),
            device: 1,
            cookie_name: cookie_name(server),
            cookie: digest("cookie"),
            callback,
            stage: Stage::Waiting(pending),
            until: Instant::now() + FLOW_LIFETIME,
            completion,
            expiry: None,
        }
    }

    /// Headers with `value` as the flow cookie of server `a`.
    fn cookies(value: &str) -> HeaderMap {
        let cookie = format!("{}={value}", cookie_name("a"));
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_str(&cookie).expect("valid"),
        );
        headers
    }

    #[test]
    fn a_callback_completes_only_a_flow_of_its_own_kind() {
        let native = |port, device| Callback::Native { port, device };
        let browser = |port| Callback::Browser(native(port, 1).url().into_owned());
        assert_eq!(
            native(8080, 1).url(),
            "http://127.0.0.1:8080/api/mcp/oauth/callback"
        );
        let started = |callback| {
            let flows = Flows::default();
            let flow = waiting("a", callback, None);
            assert!(flows.insert(digest("s"), flow).is_ok());
            flows
        };
        let query = "state=s&code=c&iss=https%3A%2F%2Fauth.example.com";
        // The same URL as the browser's, on an engine at that loopback port.
        for (own, others) in [
            (
                native(8080, 1),
                [browser(8080), native(8081, 1), native(8080, 2)],
            ),
            (
                browser(8080),
                [native(8080, 1), browser(8081), native(8080, 2)],
            ),
        ] {
            let flows = started(own.clone());
            for other in &others {
                assert!(accept(&flows, &cookies("cookie"), other, query).is_none());
            }
            assert!(accept(&flows, &cookies("other"), &own, query).is_none());
            assert!(accept(&flows, &HeaderMap::new(), &own, query).is_none());
            for bad in [
                "",
                "?state=s&code=c",
                "state=x&code=c",
                "state=s",
                "state=s&state=s&code=c",
                "state=s&code=c&code=c",
                "state=s&code=c&error=e",
            ] {
                assert!(
                    accept(&flows, &cookies("cookie"), &own, bad).is_none(),
                    "{bad}"
                );
            }
            // Nothing above used the flow up, and one callback does.
            let accepted = accept(&flows, &cookies("cookie"), &own, query);
            assert!(matches!(accepted, Some((_, _, Answer::Code(code))) if *code == "c"));
            assert!(accept(&flows, &cookies("cookie"), &own, query).is_none());
        }
        for refused in ["state=s&code=c", "state=s&code=c&iss=x", "state=s&error=e"] {
            let own = native(8080, 1);
            let accepted = accept(&started(own.clone()), &cookies("cookie"), &own, refused);
            assert!(
                matches!(accepted, Some((_, _, Answer::Refused))),
                "{refused}"
            );
        }
    }

    #[test]
    fn a_completion_hears_only_the_end_of_its_own_flow() {
        let own = Callback::Native {
            port: 8080,
            device: 1,
        };
        let flows = Flows::default();
        let begin = |state: &str, server: &str| {
            let (done, ended) = oneshot::channel();
            let flow = waiting(server, own.clone(), Some(done));
            assert!(flows.insert(digest(state), flow).is_ok());
            ended
        };
        let claim = |state: &str, cookie: &str| {
            let query = format!("state={state}&code=c&iss=https%3A%2F%2Fauth.example.com");
            accept(&flows, &cookies(cookie), &own, &query).is_some()
        };

        // A callback that does not fit and an outcome without an exchange
        // leave the caller waiting, and another flow's end is not its own.
        let mut first = begin("1", "a");
        let mut other = begin("2", "b");
        assert!(!claim("1", "wrong"));
        assert!(!claim("x", "cookie"));
        flows.finish(&digest("1"), true);
        flows.forget("b");
        assert_eq!(other.try_recv(), Err(TryRecvError::Closed));
        assert_eq!(first.try_recv(), Err(TryRecvError::Empty));

        // Replaced during its exchange: no late success, for neither flow.
        assert!(claim("1", "cookie"));
        assert_eq!(first.try_recv(), Err(TryRecvError::Empty));
        let mut second = begin("3", "a");
        flows.finish(&digest("1"), true);
        assert_eq!(first.try_recv(), Err(TryRecvError::Closed));
        assert_eq!(second.try_recv(), Err(TryRecvError::Empty));

        // An outcome that comes before anyone waits is kept.
        assert!(claim("3", "cookie"));
        flows.finish(&digest("3"), true);
        flows.forget("a");
        assert_eq!(second.try_recv(), Ok(true));

        let mut failed = begin("4", "a");
        assert!(claim("4", "cookie"));
        flows.finish(&digest("4"), false);
        assert_eq!(failed.try_recv(), Ok(false));

        // Only the starting device's cancel ends it.
        let mut cancelled = begin("5", "a");
        flows.cancel("a", 2);
        assert_eq!(cancelled.try_recv(), Err(TryRecvError::Empty));
        flows.cancel("a", 1);
        assert_eq!(cancelled.try_recv(), Err(TryRecvError::Closed));

        // Once its grant is being committed, neither a cancel nor a new
        // flow closes it, and it still hears nothing before the commit.
        let mut committing = begin("6", "a");
        assert!(claim("6", "cookie"));
        let completion = flows.detach(&digest("6")).expect("still current");
        flows.cancel("a", 1);
        let mut newer = begin("7", "a");
        flows.finish(&digest("6"), true);
        assert_eq!(committing.try_recv(), Err(TryRecvError::Empty));
        assert!(completion.send(true).is_ok());
        assert_eq!(committing.try_recv(), Ok(true));
        assert_eq!(newer.try_recv(), Err(TryRecvError::Empty));
    }

    #[test]
    fn an_expired_flow_tells_its_completion_it_failed() {
        let start = Instant::now();
        for late in [Duration::ZERO, OUTCOME_LIFETIME] {
            let (done, mut ended) = oneshot::channel();
            let flow = Flow {
                until: start + FLOW_LIFETIME,
                ..waiting("a", Callback::Browser(String::new()), Some(done))
            };
            let mut flows = HashMap::from([([1; 32], flow)]);
            purge(&mut flows, start);
            assert_eq!(ended.try_recv(), Err(TryRecvError::Empty));
            purge(&mut flows, start + FLOW_LIFETIME + late);
            assert_eq!(ended.try_recv(), Ok(false), "{late:?}");
        }
    }

    #[test]
    fn a_stale_expiry_timer_does_not_consume_another_flows_transition() {
        let flows = Flows::default();
        let (done, mut ended) = oneshot::channel();
        let flow = Flow {
            until: Instant::now() - Duration::from_secs(1),
            ..waiting("a", Callback::Browser(String::new()), Some(done))
        };
        flows
            .0
            .lock()
            .expect("flow lock")
            .insert(digest("current"), flow);
        assert!(!flows.expire(&digest("replaced")));
        assert_eq!(ended.try_recv(), Err(TryRecvError::Empty));
        assert!(flows.expire(&digest("current")));
        assert_eq!(ended.try_recv(), Ok(false));
        assert!(!flows.expire(&digest("current")));
    }

    #[test]
    fn unanswered_flows_fail_then_disappear() {
        let start = Instant::now();
        let mut flows = HashMap::new();
        let ended = |ok| Flow {
            server: "a".to_owned(),
            url: String::new(),
            device: 1,
            cookie_name: cookie_name("a"),
            cookie: [0; 32],
            callback: Callback::Browser(String::new()),
            stage: Stage::Done(ok),
            until: start + FLOW_LIFETIME,
            completion: None,
            expiry: None,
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
