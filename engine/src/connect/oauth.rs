//! OAuth 2.1 authorization server for external AI apps that connect to a
//! bot through the engine's MCP endpoint.
//!
//! Registration and pending requests live in the control database: the
//! destination is unknown until a paired device consents. Bot choices,
//! codes and grants belong to that device's workspace alone.
//!
//! - `POST /oauth/register` (RFC 7591) registers a public client. Only its
//!   name and redirect URIs are used; every other field is ignored.
//! - `GET /oauth/authorize` checks a request (code flow with PKCE `S256`,
//!   a registered redirect URI, and this endpoint as `resource`), stores
//!   it, and sends the browser to the app with `/#connect=<request>`. It
//!   never redirects anywhere else: anyone can register a client, so a
//!   refused request gets a page instead. A redirect URI on a loopback IP
//!   address may name another port than the registered one (RFC 8252,
//!   section 7.3); the code is then bound to the URI of the request.
//! - App RPC ConnectedAppConsent is for paired devices only.
//!   `{"op":"inspect","request":"…"}` answers `{"client_name":"…",
//!   "redirect_uri":"…","bots":[{"id":n,"name":"…"}],"scopes":["…"]}`.
//!   `{"op":"allow","request":"…","bot_id":n,"scopes":["…"]}` (a subset of
//!   those scopes) and `{"op":"deny","request":"…"}` decide the request once
//!   and answer `{"redirect_uri":"…"}`, the address to continue at. To allow
//!   `questions:ask`, a full chat with the bot, `allow` also needs
//!   `"enable_chat":true`, so a page from before it meant that cannot grant
//!   it; it is `invalid` otherwise and the request stays undecided. A
//!   request that is unknown, expired, or already decided is `conflict`; a
//!   bot with [`MAX_GRANTS`] connections is `limited`.
//! - `POST /oauth/token` exchanges a code, or a refresh token for new tokens.
//!
//! The device alone chooses the bot. The code and the grant carry it from
//! there, and no request of the app can name or change it. A grant is bound
//! to the origin it was approved on. Its scopes are read from its row on
//! every use, so a refresh never brings back scopes a device took away.
//!
//! Each refresh replaces both tokens. Using a refresh token or a code a
//! second time revokes the grant. Only digests of codes and tokens are
//! stored, and nothing here logs. Writes that need no device are bounded: a
//! rate limit per source and overall, and a cap on unapproved clients.

use std::borrow::Cow;
use std::net::{IpAddr, Ipv4Addr};

use crate::db::PgPool;
use axum::Extension;
use axum::extract::{Request, State};
use axum::http::header::{self, HeaderMap};
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse as _, Response};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{FromRow, Postgres, Transaction};
use url::{Host, Url, form_urlencoded};

use super::{Grant, SCOPES};
use crate::accounts::routing;
use crate::ai::catalog::invisible;
use crate::api::{device, read_json, read_json_within, respond};
use crate::auth::{decode, digest, secret, source};
use crate::http::{self, AppState, MAX_OAUTH_BYTES};
use crate::ingress::ClientAddr;
use crate::mcp::oauth::active;
use crate::{Fault, guard};

/// Lifetime of an access token, in seconds.
const ACCESS_SECS: u32 = 60 * 60;
/// Lifetime of a grant and its refresh token, in seconds, renewed by every
/// refresh.
const GRANT_SECS: u32 = 90 * 24 * 60 * 60;
/// Most grants and unused codes of one bot.
const MAX_GRANTS: i64 = 32;
/// Most clients kept that no device has approved.
const MAX_UNAPPROVED: i64 = 1000;
const MAX_NAME_BYTES: usize = 128;
const MAX_REDIRECTS: usize = 10;
const MAX_REDIRECT_BYTES: usize = 512;
const MAX_STATE_BYTES: usize = 1024;
/// Random bytes of a client ID, which is not a secret.
const CLIENT_BYTES: usize = 16;
/// Keep tokens recognizable, and unlike a device key.
const ACCESS_PREFIX: &str = "croffle_at_";
const REFRESH_PREFIX: &str = "croffle_rt_";
/// Advisory lock that serializes the limiter, the client cap, and the grant
/// cap across engine instances.
const LOCK: i64 = 0x6372_6f66_6f61_7574;

/// A rate limited public write: attempts per minute, by source and overall.
struct Limit {
    kind: &'static str,
    per_source: i64,
    global: i64,
}

const REGISTER: Limit = Limit {
    kind: "register",
    per_source: 10,
    global: 30,
};
const AUTHORIZE: Limit = Limit {
    kind: "authorize",
    per_source: 20,
    global: 60,
};

/// Why a request of an app is refused.
enum Refusal {
    /// An OAuth error code.
    OAuth(StatusCode, &'static str),
    Fault(Fault),
}

impl Refusal {
    fn response(self) -> Response {
        match self {
            Self::OAuth(status, code) => respond(status, &json!({ "error": code })),
            Self::Fault(fault) => http::fault(fault),
        }
    }
}

impl From<Fault> for Refusal {
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

impl From<sqlx::Error> for Refusal {
    fn from(err: sqlx::Error) -> Self {
        Self::Fault(err.into())
    }
}

fn refuse(code: &'static str) -> Refusal {
    Refusal::OAuth(StatusCode::BAD_REQUEST, code)
}

/// Decoded query or form parameters.
struct Params<'a>(Vec<(Cow<'a, str>, Cow<'a, str>)>);

impl<'a> Params<'a> {
    fn parse(encoded: &'a [u8]) -> Self {
        Self(form_urlencoded::parse(encoded).collect())
    }

    /// The value of `name`; an empty one counts as absent, a repeated one is
    /// refused.
    fn get(&self, name: &str) -> Result<Option<&str>, Refusal> {
        let mut values = self
            .0
            .iter()
            .filter(|(key, _)| **key == *name)
            .map(|(_, value)| &**value);
        let value = values.next();
        if values.next().is_some() {
            return Err(refuse("invalid_request"));
        }
        Ok(value.filter(|value| !value.is_empty()))
    }

    fn need(&self, name: &str) -> Result<&str, Refusal> {
        self.get(name)?.ok_or_else(|| refuse("invalid_request"))
    }
}

/// The fields of a registration that are used.
#[derive(Deserialize)]
struct Registration {
    client_name: Option<String>,
    #[serde(default)]
    redirect_uris: Vec<String>,
}

/// `POST /oauth/register`.
pub(super) async fn register(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    request: Request,
) -> Response {
    if let Err(fault) = super::origin(request.headers(), &client) {
        return http::fault(fault);
    }
    let registration: Registration = match read_json_within(request, MAX_OAUTH_BYTES).await {
        Ok(registration) => registration,
        Err(response) => return response,
    };
    match add_client(&state.pool, client.ip(), &registration).await {
        Ok((id, name)) => respond(
            StatusCode::CREATED,
            &json!({
                "client_id": id,
                "client_name": name,
                "redirect_uris": registration.redirect_uris,
                "grant_types": ["authorization_code", "refresh_token"],
                "response_types": ["code"],
                "token_endpoint_auth_method": "none",
            }),
        ),
        Err(refusal) => refusal.response(),
    }
}

/// Stores a client and returns its ID and name, the host it returns to when
/// it gave none.
async fn add_client(
    pool: &PgPool,
    ip: IpAddr,
    registration: &Registration,
) -> Result<(String, String), Refusal> {
    let uris = &registration.redirect_uris;
    if uris.len() > MAX_REDIRECTS || uris.iter().any(|uri| redirect(uri).is_none()) {
        return Err(refuse("invalid_redirect_uri"));
    }
    let first = uris
        .first()
        .and_then(|uri| redirect(uri))
        .ok_or_else(|| refuse("invalid_redirect_uri"))?;
    let name = registration
        .client_name
        .as_deref()
        .or(first.host_str())
        .unwrap_or_default()
        .trim();
    if name.is_empty()
        || name.len() > MAX_NAME_BYTES
        || name.chars().any(invisible)
        || guard::check(name).is_err()
    {
        return Err(refuse("invalid_client_metadata"));
    }
    let mut random = [0u8; CLIENT_BYTES];
    getrandom::fill(&mut random).map_err(|_| Fault::Unavailable)?;
    let id = hex::encode(random);

    let mut tx = pool.begin().await?;
    admit(&mut tx, &REGISTER, ip).await?;
    sqlx::query(
        "INSERT INTO croffle.connect_clients (id, name, redirect_uris) VALUES ($1, $2, $3)",
    )
    .bind(&id)
    .bind(name)
    .bind(uris)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "DELETE FROM croffle.connect_clients WHERE NOT approved AND id IN ( \
             SELECT id FROM croffle.connect_clients WHERE NOT approved \
             ORDER BY used_at DESC, id OFFSET $1)",
    )
    .bind(MAX_UNAPPROVED)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((id, name.to_owned()))
}

/// `GET /oauth/authorize`.
pub(super) async fn authorize(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let query = uri.query().unwrap_or_default();
    let (status, text) = match begin(&state.pool, &client, &headers, query).await {
        Ok(request) => {
            return (
                StatusCode::SEE_OTHER,
                [(header::LOCATION, format!("/#connect={request}"))],
            )
                .into_response();
        }
        Err(Refusal::OAuth(status, _)) => (
            status,
            "This connection request is not valid. Start again in the app you are connecting.",
        ),
        Err(Refusal::Fault(fault)) => (
            http::fault(fault).status(),
            match fault {
                Fault::Limited => "Too many connection requests. Try again in a minute.",
                Fault::Forbidden => "Connecting an app needs the HTTPS address of this engine.",
                _ => "The connection could not be started. Try again later.",
            },
        ),
    };
    (status, text).into_response()
}

/// Checks and stores an authorization request; returns its ID.
async fn begin(
    pool: &PgPool,
    client: &ClientAddr,
    headers: &HeaderMap,
    query: &str,
) -> Result<String, Refusal> {
    let resource = super::resource(&super::origin(headers, client)?);
    let params = Params::parse(query.as_bytes());
    if params.need("response_type")? != "code" {
        return Err(refuse("unsupported_response_type"));
    }
    if params.need("resource")? != resource {
        return Err(refuse("invalid_target"));
    }
    if params.need("code_challenge_method")? != "S256" {
        return Err(refuse("invalid_request"));
    }
    let challenge = URL_SAFE_NO_PAD
        .decode(params.need("code_challenge")?)
        .ok()
        .filter(|challenge| challenge.len() == 32)
        .ok_or_else(|| refuse("invalid_request"))?;
    let state = params.get("state")?;
    if state.is_some_and(|state| {
        state.len() > MAX_STATE_BYTES || !state.bytes().all(|b| matches!(b, b' '..=b'~'))
    }) {
        return Err(refuse("invalid_request"));
    }
    let scopes = match params.get("scope")? {
        None => SCOPES.to_vec(),
        Some(scope) => {
            let asked: Vec<&str> = scope.split(' ').filter(|scope| !scope.is_empty()).collect();
            choose(&asked, SCOPES).ok_or_else(|| refuse("invalid_scope"))?
        }
    };
    let redirect_uri = params.need("redirect_uri")?;
    if redirect(redirect_uri).is_none() {
        return Err(refuse("invalid_request"));
    }
    let client_id = params.need("client_id")?;
    if !is_client_id(client_id) {
        return Err(refuse("invalid_client"));
    }
    let registered: Vec<String> =
        sqlx::query_scalar("SELECT redirect_uris FROM croffle.connect_clients WHERE id = $1")
            .bind(client_id)
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| refuse("invalid_client"))?;
    if !registered.iter().any(|known| matches(known, redirect_uri)) {
        return Err(refuse("invalid_client"));
    }

    let request = secret()?;
    let mut tx = pool.begin().await?;
    admit(&mut tx, &AUTHORIZE, client.ip()).await?;
    let kept = sqlx::query("UPDATE croffle.connect_clients SET used_at = now() WHERE id = $1")
        .bind(client_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if kept == 0 {
        return Err(refuse("invalid_client"));
    }
    sqlx::query("DELETE FROM croffle.connect_requests WHERE expires_at <= now()")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO croffle.connect_requests \
             (hash, client_id, redirect_uri, state, challenge, resource, scopes, expires_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, now() + interval '10 minutes')",
    )
    .bind(digest(&request).as_slice())
    .bind(client_id)
    .bind(redirect_uri)
    .bind(state)
    .bind(challenge)
    .bind(&resource)
    .bind(scopes)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(hex::encode(request))
}

/// One step of ConnectedAppConsent.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Consent {
    Inspect {
        request: String,
    },
    Allow {
        request: String,
        bot_id: i64,
        scopes: Vec<String>,
        #[serde(default)]
        enable_chat: bool,
    },
    Deny {
        request: String,
    },
}

/// What a device decides on.
#[derive(Serialize)]
struct Inspection {
    client_name: String,
    redirect_uri: String,
    bots: Vec<Bot>,
    scopes: Vec<String>,
}

#[derive(Serialize, FromRow)]
struct Bot {
    id: i64,
    name: String,
}

/// A request taken out of the table to be decided.
#[derive(FromRow)]
struct Pending {
    client_id: String,
    redirect_uri: String,
    state: Option<String>,
    challenge: Vec<u8>,
    scopes: Vec<String>,
}

impl Pending {
    /// The client's redirect URI with the decision `name`=`value`.
    fn answer(&self, origin: &str, name: &str, value: &str) -> Result<String, Fault> {
        let mut url = redirect(&self.redirect_uri).ok_or(Fault::Unavailable)?;
        {
            let mut query = url.query_pairs_mut();
            query.append_pair(name, value);
            if let Some(state) = &self.state {
                query.append_pair("state", state);
            }
            query.append_pair("iss", origin);
        }
        Ok(url.into())
    }
}

/// Paired-device ConnectedAppConsent domain operation.
pub(crate) async fn consent(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    request: Request,
) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let origin = match super::origin(request.headers(), &client) {
        Ok(origin) => origin,
        Err(fault) => return http::fault(fault),
    };
    let step: Consent = match read_json(request).await {
        Ok(step) => step,
        Err(response) => return response,
    };
    let decided = match step {
        Consent::Inspect { request } => {
            return match inspect(&state, &origin, &request).await {
                Ok(inspection) => respond(StatusCode::OK, &inspection),
                Err(fault) => http::fault(fault),
            };
        }
        Consent::Allow {
            request,
            bot_id,
            scopes,
            enable_chat,
        } => {
            if !enable_chat && scopes.iter().any(|scope| scope == "questions:ask") {
                Err(Fault::Invalid)
            } else {
                allow(&state, device, &origin, &request, bot_id, &scopes).await
            }
        }
        Consent::Deny { request } => deny(&state, device, &origin, &request).await,
    };
    match decided {
        Ok(uri) => respond(StatusCode::OK, &json!({ "redirect_uri": uri })),
        Err(fault) => http::fault(fault),
    }
}

async fn inspect(state: &AppState, origin: &str, request: &str) -> Result<Inspection, Fault> {
    let hash = decode(request).ok_or(Fault::Invalid)?;
    let (client_name, redirect_uri, scopes): (String, String, Vec<String>) = sqlx::query_as(
        "SELECT c.name, r.redirect_uri, r.scopes \
         FROM croffle.connect_requests r \
         JOIN croffle.connect_clients c ON c.id = r.client_id \
         WHERE r.hash = $1 AND r.resource = $2 AND r.expires_at > now()",
    )
    .bind(hash.as_slice())
    .bind(super::resource(origin))
    .fetch_optional(state.accounts.control())
    .await?
    .ok_or(Fault::Conflict)?;
    let bots = sqlx::query_as("SELECT id, name FROM croffle.bots ORDER BY id")
        .fetch_all(&state.pool)
        .await?;
    Ok(Inspection {
        client_name,
        redirect_uri,
        bots,
        scopes,
    })
}

/// Issues a code for `bot` with `scopes` and returns the address that hands
/// it to the client.
async fn allow(
    state: &AppState,
    device: i64,
    origin: &str,
    request: &str,
    bot: i64,
    scopes: &[String],
) -> Result<String, Fault> {
    let code = state.auth.credential().await?;
    let mut tx = state.pool.begin().await?;
    // The device row first, in the order of a device revocation.
    active(&mut tx, device).await?;
    lock(&mut tx).await?;
    let resource = super::resource(origin);
    let mut control = control_tx(state).await?;
    let pending = take(control.as_mut().unwrap_or(&mut tx), request, &resource).await?;
    let scopes = choose(scopes, &pending.scopes).ok_or(Fault::Invalid)?;
    sqlx::query("DELETE FROM croffle.connect_grants WHERE expires_at <= now()")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM croffle.connect_codes WHERE expires_at <= now()")
        .execute(&mut *tx)
        .await?;
    let held: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM croffle.connect_grants WHERE bot_id = b.id) \
              + (SELECT count(*) FROM croffle.connect_codes \
                 WHERE bot_id = b.id AND grant_id IS NULL) \
         FROM croffle.bots b WHERE b.id = $1 FOR KEY SHARE OF b",
    )
    .bind(bot)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Invalid)?;
    if held >= MAX_GRANTS {
        return Err(Fault::Limited);
    }
    if let Some(control) = control.as_mut() {
        // The member database needs the approved public registration for
        // its code and grant foreign keys, but no other clients or requests.
        let (name, uris): (String, Vec<String>) = sqlx::query_as(
            "UPDATE croffle.connect_clients SET approved = TRUE WHERE id = $1 \
             RETURNING name, redirect_uris",
        )
        .bind(&pending.client_id)
        .fetch_one(&mut **control)
        .await?;
        sqlx::query(
            "INSERT INTO croffle.connect_clients (id, name, redirect_uris, approved) \
             VALUES ($1, $2, $3, TRUE) ON CONFLICT (workspace_id, id) DO NOTHING",
        )
        .bind(&pending.client_id)
        .bind(name)
        .bind(uris)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query("UPDATE croffle.connect_clients SET approved = TRUE WHERE id = $1")
            .bind(&pending.client_id)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "INSERT INTO croffle.connect_codes \
             (hash, client_id, redirect_uri, challenge, resource, bot_id, device_id, scopes, \
              expires_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now() + interval '5 minutes')",
    )
    .bind(digest(&code).as_slice())
    .bind(&pending.client_id)
    .bind(&pending.redirect_uri)
    .bind(&pending.challenge)
    .bind(&resource)
    .bind(bot)
    .bind(device)
    .bind(scopes)
    .execute(&mut *tx)
    .await?;
    let uri = pending.answer(origin, "code", &hex::encode(code))?;
    // Consume consent before releasing a code. A failed member commit can
    // require a new sign-in but can never let a second workspace consent.
    if let Some(control) = control {
        control.commit().await?;
    }
    tx.commit().await?;
    Ok(uri)
}

/// The original workspace uses its existing transaction for both roles.
async fn control_tx(state: &AppState) -> Result<Option<Transaction<'static, Postgres>>, Fault> {
    if state.accounts.is_primary() {
        Ok(None)
    } else {
        Ok(Some(state.accounts.control().begin().await?))
    }
}

async fn deny(state: &AppState, device: i64, origin: &str, request: &str) -> Result<String, Fault> {
    let mut tx = state.pool.begin().await?;
    active(&mut tx, device).await?;
    let mut control = control_tx(state).await?;
    let registry = control.as_mut().unwrap_or(&mut tx);
    let pending = take(registry, request, &super::resource(origin)).await?;
    let uri = pending.answer(origin, "error", "access_denied")?;
    if let Some(control) = control {
        control.commit().await?;
    }
    tx.commit().await?;
    Ok(uri)
}

/// Removes a request that can still be decided on this origin; `Conflict`
/// when there is none.
async fn take(
    tx: &mut Transaction<'_, Postgres>,
    request: &str,
    resource: &str,
) -> Result<Pending, Fault> {
    let hash = decode(request).ok_or(Fault::Invalid)?;
    sqlx::query_as(
        "DELETE FROM croffle.connect_requests \
         WHERE hash = $1 AND resource = $2 AND expires_at > now() \
         RETURNING client_id, redirect_uri, state, challenge, scopes",
    )
    .bind(hash.as_slice())
    .bind(resource)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Conflict)
}

/// New tokens of a grant; only their digests are stored.
struct Tokens {
    access: [u8; 32],
    family: [u8; 32],
    refresh: [u8; 32],
}

/// `POST /oauth/token`.
pub(super) async fn token(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    request: Request,
) -> Response {
    let resource = match super::origin(request.headers(), &client) {
        Ok(origin) => super::resource(&origin),
        Err(fault) => return http::fault(fault),
    };
    let is_form = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|kind| {
            kind.trim()
                .eq_ignore_ascii_case("application/x-www-form-urlencoded")
        });
    if !is_form {
        return refuse("invalid_request").response();
    }
    let Ok(body) = axum::body::to_bytes(request.into_body(), MAX_OAUTH_BYTES).await else {
        return http::json(
            StatusCode::PAYLOAD_TOO_LARGE,
            r#"{"error":"payload_too_large"}"#,
        );
    };
    match grant(&state, &resource, &Params::parse(&body)).await {
        Ok(body) => respond(StatusCode::OK, &body),
        Err(refusal) => refusal.response(),
    }
}

/// Answers a token request with the token response.
async fn grant(
    state: &AppState,
    resource: &str,
    params: &Params<'_>,
) -> Result<serde_json::Value, Refusal> {
    let kind = params.need("grant_type")?;
    let client_id = params.need("client_id")?;
    if params
        .get("resource")?
        .is_some_and(|asked| asked != resource)
    {
        return Err(refuse("invalid_target"));
    }
    // Reported apart from a bad grant, so an app whose registration was
    // dropped registers again.
    let known: bool = is_client_id(client_id)
        && sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM croffle.connect_clients WHERE id = $1)",
        )
        .bind(client_id)
        .fetch_one(state.accounts.control())
        .await?;
    if !known {
        return Err(Refusal::OAuth(StatusCode::UNAUTHORIZED, "invalid_client"));
    }
    let presented = match kind {
        "authorization_code" => params.need("code")?,
        "refresh_token" => params
            .need("refresh_token")?
            .strip_prefix(REFRESH_PREFIX)
            .ok_or_else(|| refuse("invalid_grant"))?,
        _ => return Err(refuse("unsupported_grant_type")),
    };
    let member = routing::member(state, presented).await?;
    let state = member.as_ref().unwrap_or(state);
    let access = state.auth.credential().await.map_err(|fault| match fault {
        Fault::Forbidden => refuse("invalid_grant"),
        other => Refusal::Fault(other),
    })?;
    let (tokens, scopes) = if kind == "authorization_code" {
        exchange(state, resource, client_id, params, access).await?
    } else {
        refresh(&state.pool, resource, client_id, presented, access).await?
    };
    Ok(json!({
        "access_token": format!("{ACCESS_PREFIX}{}", hex::encode(tokens.access)),
        "token_type": "Bearer",
        "expires_in": ACCESS_SECS,
        "refresh_token": format!(
            "{REFRESH_PREFIX}{}{}",
            hex::encode(tokens.family),
            hex::encode(tokens.refresh)
        ),
        "scope": scopes.join(" "),
    }))
}

#[derive(FromRow)]
struct Code {
    client_id: String,
    redirect_uri: String,
    challenge: Vec<u8>,
    resource: String,
    bot_id: i64,
    scopes: Vec<String>,
    grant_id: Option<i64>,
    live: bool,
}

/// Turns a code into a grant. A code that was already used revokes the
/// grant it created, but only for a caller that also proves the verifier,
/// so a leaked code alone cannot end a connection.
async fn exchange(
    state: &AppState,
    resource: &str,
    client_id: &str,
    params: &Params<'_>,
    access: [u8; 32],
) -> Result<(Tokens, Vec<String>), Refusal> {
    let redirect_uri = params.need("redirect_uri")?;
    let verifier = params.need("code_verifier")?;
    let hash = decode(params.need("code")?).ok_or_else(|| refuse("invalid_grant"))?;
    let mut family = secret()?;
    if !state.accounts.is_primary() {
        family[..routing::ROUTE_BYTES].copy_from_slice(&access[..routing::ROUTE_BYTES]);
    }
    let tokens = Tokens {
        access,
        family,
        refresh: secret()?,
    };

    let mut tx = state.pool.begin().await?;
    let device: i64 = sqlx::query_scalar(
        "SELECT c.device_id FROM croffle.connect_codes c JOIN croffle.bots b ON b.id = c.bot_id \
         WHERE c.hash = $1 FOR KEY SHARE OF b",
    )
    .bind(hash.as_slice())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| refuse("invalid_grant"))?;
    // The device row before the code, in the order of a device revocation.
    active(&mut tx, device).await.map_err(|fault| match fault {
        Fault::Unavailable => Refusal::Fault(fault),
        _ => refuse("invalid_grant"),
    })?;
    let code: Code = sqlx::query_as(
        "SELECT client_id, redirect_uri, challenge, resource, bot_id, scopes, grant_id, \
                expires_at > now() AS live \
         FROM croffle.connect_codes WHERE hash = $1 FOR UPDATE",
    )
    .bind(hash.as_slice())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| refuse("invalid_grant"))?;
    if code.client_id != client_id
        || code.redirect_uri != redirect_uri
        || code.resource != resource
        || code.challenge != digest(verifier.as_bytes())
    {
        return Err(refuse("invalid_grant"));
    }
    if let Some(grant) = code.grant_id {
        revoke(tx, grant).await?;
        state
            .changes
            .publish(croffle_proto::v1::RpcMethod::ConnectedApps);
        return Err(refuse("invalid_grant"));
    }
    if !code.live {
        return Err(refuse("invalid_grant"));
    }
    let grant: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.connect_grants \
             (bot_id, device_id, client_id, client_name, resource, scopes, allowed_scopes, \
              expires_at, access_hash, access_expires_at, refresh_family, refresh_hash) \
         SELECT $1, $2, id, name, $4, $5, $5, now() + make_interval(secs => $6), \
                $7, now() + make_interval(secs => $8), $9, $10 \
         FROM croffle.connect_clients WHERE id = $3 \
         RETURNING id",
    )
    .bind(code.bot_id)
    .bind(device)
    .bind(client_id)
    .bind(resource)
    .bind(&code.scopes)
    .bind(f64::from(GRANT_SECS))
    .bind(digest(&tokens.access).as_slice())
    .bind(f64::from(ACCESS_SECS))
    .bind(digest(&tokens.family).as_slice())
    .bind(digest(&tokens.refresh).as_slice())
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("UPDATE croffle.connect_codes SET grant_id = $2 WHERE hash = $1")
        .bind(hash.as_slice())
        .bind(grant)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    state
        .changes
        .publish(croffle_proto::v1::RpcMethod::ConnectedApps);
    Ok((tokens, code.scopes))
}

#[derive(FromRow)]
struct Current {
    id: i64,
    client_id: String,
    resource: String,
    scopes: Vec<String>,
    refresh_hash: Vec<u8>,
    live: bool,
}

/// Replaces both tokens of a grant and renews it. The row lock makes the
/// second of two uses of one refresh token, also concurrent ones, a reuse,
/// which revokes the grant.
async fn refresh(
    pool: &PgPool,
    resource: &str,
    client_id: &str,
    presented: &str,
    access: [u8; 32],
) -> Result<(Tokens, Vec<String>), Refusal> {
    let (family_text, refresh_text) = presented
        .split_at_checked(64)
        .ok_or_else(|| refuse("invalid_grant"))?;
    let (Some(family_hash), Some(refresh_hash)) = (decode(family_text), decode(refresh_text))
    else {
        return Err(refuse("invalid_grant"));
    };
    let mut family = [0u8; 32];
    hex::decode_to_slice(family_text, &mut family).map_err(|_| refuse("invalid_grant"))?;
    let tokens = Tokens {
        access,
        family,
        refresh: secret()?,
    };

    let mut tx = pool.begin().await?;
    let current: Current = sqlx::query_as(
        "SELECT id, client_id, resource, scopes, refresh_hash, expires_at > now() AS live \
         FROM croffle.connect_grants WHERE refresh_family = $1 FOR UPDATE",
    )
    .bind(family_hash.as_slice())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| refuse("invalid_grant"))?;
    if current.client_id != client_id || current.resource != resource {
        return Err(refuse("invalid_grant"));
    }
    if current.refresh_hash != refresh_hash {
        revoke(tx, current.id).await?;
        crate::rpc::changes::publish(pool, croffle_proto::v1::RpcMethod::ConnectedApps);
        return Err(refuse("invalid_grant"));
    }
    if !current.live {
        return Err(refuse("invalid_grant"));
    }
    sqlx::query(
        "UPDATE croffle.connect_grants \
         SET expires_at = now() + make_interval(secs => $2), access_hash = $3, \
             access_expires_at = now() + make_interval(secs => $4), refresh_hash = $5 \
         WHERE id = $1",
    )
    .bind(current.id)
    .bind(f64::from(GRANT_SECS))
    .bind(digest(&tokens.access).as_slice())
    .bind(f64::from(ACCESS_SECS))
    .bind(digest(&tokens.refresh).as_slice())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    crate::rpc::changes::publish(pool, croffle_proto::v1::RpcMethod::ConnectedApps);
    Ok((tokens, current.scopes))
}

/// Deletes a grant and commits.
async fn revoke(mut tx: Transaction<'_, Postgres>, grant: i64) -> Result<(), Fault> {
    sqlx::query("DELETE FROM croffle.connect_grants WHERE id = $1")
        .bind(grant)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// The grant of the request's access token, when that token was issued for
/// `resource` and is still valid; `Unauthorized` otherwise. Records the use,
/// at most once a minute.
pub(super) async fn authenticate(
    state: &mut AppState,
    headers: &HeaderMap,
    resource: &str,
) -> Result<Grant, Fault> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let (Some(value), None) = (values.next(), values.next()) else {
        return Err(Fault::Unauthorized);
    };
    let token = value
        .to_str()
        .ok()
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .and_then(|(_, token)| token.strip_prefix(ACCESS_PREFIX))
        .ok_or(Fault::Unauthorized)?;
    let hash = decode(token).ok_or(Fault::Unauthorized)?;
    if let Some(member) = routing::member(state, token).await? {
        *state = member;
    }
    let pool = &state.pool;
    let (id, bot, scopes, stale): (i64, i64, Vec<String>, bool) = sqlx::query_as(
        "SELECT id, bot_id, scopes, \
                coalesce(last_used_at < now() - interval '1 minute', TRUE) \
         FROM croffle.connect_grants \
         WHERE access_hash = $1 AND resource = $2 \
           AND access_expires_at > now() AND expires_at > now()",
    )
    .bind(hash.as_slice())
    .bind(resource)
    .fetch_optional(pool)
    .await?
    .ok_or(Fault::Unauthorized)?;
    state.auth.active().await?;
    if stale {
        sqlx::query("UPDATE croffle.connect_grants SET last_used_at = now() WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await?;
    }
    Ok(Grant { id, bot, scopes })
}

async fn lock(tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(LOCK)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Counts one public write from `ip`, or refuses it with `Limited` once the
/// source or all sources used up the current minute. Holds [`LOCK`] until
/// `tx` ends.
async fn admit(tx: &mut Transaction<'_, Postgres>, limit: &Limit, ip: IpAddr) -> Result<(), Fault> {
    let source = source(ip);
    lock(tx).await?;
    sqlx::query(
        "DELETE FROM croffle.connect_attempts \
         WHERE window_start <> date_bin('1 minute', now(), timestamptz 'epoch')",
    )
    .execute(&mut **tx)
    .await?;
    let (mine, total): (i64, i64) = sqlx::query_as(
        "SELECT coalesce(sum(attempts) FILTER (WHERE source = $2), 0), \
                coalesce(sum(attempts), 0) \
         FROM croffle.connect_attempts WHERE kind = $1",
    )
    .bind(limit.kind)
    .bind(source.as_slice())
    .fetch_one(&mut **tx)
    .await?;
    if mine >= limit.per_source || total >= limit.global {
        return Err(Fault::Limited);
    }
    sqlx::query(
        "INSERT INTO croffle.connect_attempts AS a (kind, source, window_start, attempts) \
         VALUES ($1, $2, date_bin('1 minute', now(), timestamptz 'epoch'), 1) \
         ON CONFLICT (workspace_id, kind, source) DO UPDATE SET attempts = a.attempts + 1",
    )
    .bind(limit.kind)
    .bind(source.as_slice())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// `asked` in the order of [`SCOPES`] without duplicates, or `None` when it
/// holds a scope that is not in `allowed`.
fn choose(asked: &[impl AsRef<str>], allowed: &[impl AsRef<str>]) -> Option<Vec<&'static str>> {
    let within = asked
        .iter()
        .all(|scope| allowed.iter().any(|known| known.as_ref() == scope.as_ref()));
    within.then(|| {
        SCOPES
            .iter()
            .copied()
            .filter(|scope| asked.iter().any(|wanted| wanted.as_ref() == *scope))
            .collect()
    })
}

fn is_client_id(text: &str) -> bool {
    text.len() == CLIENT_BYTES * 2 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `uri` when a client may register it: HTTPS, or HTTP to this computer,
/// without user info, a fragment, or a parameter that the answer adds.
fn redirect(uri: &str) -> Option<Url> {
    if uri.len() > MAX_REDIRECT_BYTES || !uri.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') {
        return None;
    }
    let url = Url::parse(uri).ok()?;
    let reachable = match (url.scheme(), url.host()?) {
        ("https", _) => true,
        ("http", Host::Domain(name)) => name == "localhost",
        ("http", Host::Ipv4(ip)) => ip.is_loopback(),
        ("http", Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    let taken = url
        .query_pairs()
        .any(|(name, _)| matches!(&*name, "code" | "error" | "state" | "iss"));
    (reachable
        && !taken
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

/// Whether a client that registered `known` may be answered at `asked`: the
/// same text, except for the port of a loopback IP address, which a native
/// app gets from its system at each sign-in (RFC 8252, section 7.3).
fn matches(known: &str, asked: &str) -> bool {
    known == asked || portless(known).is_some_and(|known| portless(asked) == Some(known))
}

/// The host and everything after the port of an `http` URI on a loopback IP
/// address, as written; `None` for any other URI, `localhost` included.
fn portless(uri: &str) -> Option<(&str, &str)> {
    let rest = uri.strip_prefix("http://")?;
    let (authority, tail) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => host,
        _ => authority,
    };
    let loopback = host == "[::1]" || host.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_loopback());
    loopback.then_some((host, tail))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirects_only_to_https_or_this_computer() {
        for good in [
            "https://app.example.com/callback",
            "https://app.example.com/callback?tenant=1",
            "http://localhost:3118/callback",
            "http://127.0.0.1:33418/",
            "http://[::1]:8080/cb",
        ] {
            assert!(redirect(good).is_some(), "{good}");
        }
        for bad in [
            "",
            "/callback",
            "http://app.example.com/callback",
            "http://localhost.example.com/callback",
            "http://127.0.0.1.example.com/",
            "http://[::]/",
            "javascript:alert(1)",
            "data:text/html,x",
            "app://callback",
            "https://user@app.example.com/",
            "https://app.example.com/#",
            "https://app.example.com/?code=1",
            "https://app.example.com/ x",
            "https://app.example.com\\@other.example.com/",
        ] {
            assert!(redirect(bad).is_none(), "{bad}");
        }
        let long = format!("https://app.example.com/{}", "a".repeat(MAX_REDIRECT_BYTES));
        assert!(redirect(&long).is_none());
    }

    #[test]
    fn scopes_never_exceed_what_is_allowed() {
        let (first, second) = (SCOPES[0], SCOPES[1]);
        assert_eq!(
            choose(&[second, first, second], SCOPES),
            Some(vec![first, second])
        );
        assert_eq!(choose(&[] as &[&str], &[first]), Some(Vec::new()));
        assert_eq!(choose(&[second], &[first]), None);
        assert_eq!(choose(&["admin"], SCOPES), None);
    }

    #[test]
    fn answers_keep_the_registered_address() {
        let pending = Pending {
            client_id: String::new(),
            redirect_uri: "https://app.example.com/cb?tenant=1".to_owned(),
            state: Some("a b&code=x".to_owned()),
            challenge: Vec::new(),
            scopes: Vec::new(),
        };
        assert_eq!(
            pending
                .answer("https://engine.example.com", "error", "access_denied")
                .as_deref(),
            Ok(
                "https://app.example.com/cb?tenant=1&error=access_denied&state=a+b%26code%3Dx\
                 &iss=https%3A%2F%2Fengine.example.com"
            )
        );
    }

    #[test]
    fn repeated_parameters_are_refused() {
        let params = Params::parse(b"state=1&state=2&scope=&code=x");
        assert!(params.get("state").is_err());
        assert!(matches!(params.get("scope"), Ok(None)));
        assert!(matches!(params.get("code"), Ok(Some("x"))));
    }
}
