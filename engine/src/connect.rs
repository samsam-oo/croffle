//! Croffle as an MCP server for outside apps: one endpoint, `POST /mcp`,
//! that an app reaches only with an OAuth grant a paired device approved.
//! It is separate from the MCP servers croffle's own bots call
//! (`mcp.rs`) and from node links.
//!
//! - `POST /mcp` is the Streamable HTTP transport of the protocol versions
//!   in [`VERSIONS`], stateless: every answer is one JSON document, there is
//!   no session and no event stream, so other methods are
//!   `method_not_allowed`. The bot is always the one the user chose at
//!   consent, read from the grant ([`Grant`]); nothing in a request can name
//!   another. A request without a live grant gets `401` with a
//!   `WWW-Authenticate` challenge naming the metadata below. A failed tool
//!   is a tool result with `isError`, never a fault's details. The messages
//!   of a batch run one after another; when the app goes away or the
//!   request runs out of time, those not started never run, while a chat
//!   already sent goes on.
//! - `GET /.well-known/oauth-protected-resource/mcp`, also without `/mcp`,
//!   is the RFC 9728 metadata, `GET /.well-known/oauth-authorization-server`
//!   the RFC 8414 metadata. Neither names a bot.
//! - `POST /oauth/register`, `GET /oauth/authorize`, `POST /oauth/token`,
//!   and `POST /api/connect/consent` are [`oauth`]'s, `POST /api/connect`,
//!   where devices manage the connections and their items, is [`manage`]'s,
//!   and the tools are [`tools`]'.
//!
//! Tokens are bound to the exact origin they were requested from
//! ([`origin`]), which must be HTTPS or a loopback client on a loopback
//! host.

pub(crate) mod manage;
mod oauth;
mod tools;

use axum::extract::{Request, State};
use axum::http::header::{self, HeaderMap, HeaderValue};
use axum::http::{HeaderName, StatusCode};
use axum::response::{IntoResponse as _, Response};
use axum::routing::{MethodRouter, get, post};
use axum::{Extension, Router};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Transaction};
use tokio::time;

use crate::Fault;
use crate::api::{read_json_bytes, respond};
use crate::http::{self, AppState, MAX_CONNECT_BYTES, REQUEST_TIMEOUT, method_not_allowed};
use crate::ingress::ClientAddr;

pub(crate) use tools::ASK_TIMEOUT;

/// Path of the MCP endpoint.
pub(crate) const MCP_PATH: &str = "/mcp";
/// Path of the authorization endpoint, the only one here with a query.
pub(crate) const AUTHORIZE_PATH: &str = "/oauth/authorize";
/// Path of the protected resource metadata; [`MCP_PATH`] may follow.
const RESOURCE_METADATA_PATH: &str = "/.well-known/oauth-protected-resource";

/// Everything a grant may allow besides `get_profile`, which every grant
/// may call.
const SCOPES: &[&str] = &[
    "messages:write",
    "messages:read",
    "questions:ask",
    "information:write",
    "knowledge:read",
    "tasks:create",
    "tasks:read",
];

/// Supported protocol versions, newest first.
const VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", UNVERSIONED];
/// Version of a request without a version header, and the only one with
/// JSON-RPC batches.
const UNVERSIONED: &str = "2025-03-26";
const VERSION_HEADER: HeaderName = HeaderName::from_static("mcp-protocol-version");
/// Most messages in one batch.
const MAX_BATCH: usize = 16;

const INSTRUCTIONS: &str = "Talks to one Croffle bot, chosen by its owner. \
    get_profile names it. When the owner allowed it, ask is a full, \
    ongoing chat with the bot, which knows its projects and may carry out \
    what it is asked, so ask it instead of guessing, and ask only for what \
    should be done. search_knowledge only searches its memory and \
    documents. Messages, information, and task requests sent with the \
    other tools wait for the owner, whose answers arrive later through \
    get_inbox and get_task_status.";

const PARSE_ERROR: i32 = -32700;
const INVALID_REQUEST: i32 = -32600;
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;

/// A live grant as one access token presents it.
struct Grant {
    id: i64,
    /// The bot the user chose at consent.
    bot: i64,
    scopes: Vec<String>,
}

impl Grant {
    fn allows(&self, scope: &str) -> bool {
        self.scopes.iter().any(|held| held == scope)
    }
}

/// Confirms, inside the transaction that acts on it, that `grant` is still
/// live with every scope it had, and keeps it so until `tx` ends.
/// `Unauthorized` when it was disconnected or expired, `Forbidden` when a
/// scope was taken away.
async fn recheck(tx: &mut Transaction<'_, Postgres>, grant: &Grant) -> Result<(), Fault> {
    let unchanged: bool = sqlx::query_scalar(
        "SELECT scopes @> $3 FROM croffle.connect_grants \
         WHERE id = $1 AND bot_id = $2 AND expires_at > now() FOR SHARE",
    )
    .bind(grant.id)
    .bind(grant.bot)
    .bind(&grant.scopes)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Unauthorized)?;
    if unchanged {
        Ok(())
    } else {
        Err(Fault::Forbidden)
    }
}

/// The canonical origin a request was sent to, without a trailing slash:
/// HTTPS as the trusted proxy states it, or plain HTTP from a loopback
/// client to a loopback host. Any other one, and a browser request from
/// another origin, is `Forbidden`.
fn origin(headers: &HeaderMap, client: &ClientAddr) -> Result<String, Fault> {
    let own = http::own_origin(headers, client).ok_or(Fault::Forbidden)?;
    if (client.https() || client.ip().is_loopback()) && http::same_origin(headers, client) {
        Ok(own.origin().ascii_serialization())
    } else {
        Err(Fault::Forbidden)
    }
}

/// The OAuth resource, and URL, of the MCP endpoint at `origin`: the same
/// for every bot.
fn resource(origin: &str) -> String {
    format!("{origin}{MCP_PATH}")
}

/// The routes that take no query string, for the API's request guard.
pub(crate) fn routes() -> Router<AppState> {
    let metadata = || get(resource_metadata).fallback(method_not_allowed);
    Router::new()
        .route(MCP_PATH, post(mcp).fallback(method_not_allowed))
        .route(RESOURCE_METADATA_PATH, metadata())
        .route(&format!("{RESOURCE_METADATA_PATH}{MCP_PATH}"), metadata())
        .route(
            "/.well-known/oauth-authorization-server",
            get(server_metadata).fallback(method_not_allowed),
        )
        .route(
            "/oauth/register",
            post(oauth::register).fallback(method_not_allowed),
        )
        .route(
            "/oauth/token",
            post(oauth::token).fallback(method_not_allowed),
        )
        .route(
            "/api/connect",
            post(http::account(manage::handle)).fallback(method_not_allowed),
        )
        .route(
            "/api/connect/consent",
            post(http::account(oauth::consent)).fallback(method_not_allowed),
        )
}

/// [`AUTHORIZE_PATH`]: `GET` only, since a `HEAD` must not leave a request
/// for consent behind.
pub(crate) fn authorize() -> MethodRouter<AppState> {
    get(oauth::authorize)
        .head(method_not_allowed)
        .fallback(method_not_allowed)
}

#[derive(Serialize)]
struct ResourceMetadata<'a> {
    resource: String,
    authorization_servers: [&'a str; 1],
    scopes_supported: &'a [&'a str],
    bearer_methods_supported: [&'a str; 1],
    resource_name: &'a str,
}

async fn resource_metadata(
    Extension(client): Extension<ClientAddr>,
    headers: HeaderMap,
) -> Response {
    match origin(&headers, &client) {
        Ok(origin) => respond(
            StatusCode::OK,
            &ResourceMetadata {
                resource: resource(&origin),
                authorization_servers: [&origin],
                scopes_supported: SCOPES,
                bearer_methods_supported: ["header"],
                resource_name: "Croffle",
            },
        ),
        Err(fault) => http::fault(fault),
    }
}

#[derive(Serialize)]
struct ServerMetadata<'a> {
    issuer: &'a str,
    authorization_endpoint: String,
    token_endpoint: String,
    registration_endpoint: String,
    scopes_supported: &'a [&'a str],
    response_types_supported: [&'a str; 1],
    response_modes_supported: [&'a str; 1],
    grant_types_supported: [&'a str; 2],
    token_endpoint_auth_methods_supported: [&'a str; 1],
    code_challenge_methods_supported: [&'a str; 1],
    authorization_response_iss_parameter_supported: bool,
}

async fn server_metadata(Extension(client): Extension<ClientAddr>, headers: HeaderMap) -> Response {
    match origin(&headers, &client) {
        Ok(origin) => respond(
            StatusCode::OK,
            &ServerMetadata {
                issuer: &origin,
                authorization_endpoint: format!("{origin}{AUTHORIZE_PATH}"),
                token_endpoint: format!("{origin}/oauth/token"),
                registration_endpoint: format!("{origin}/oauth/register"),
                scopes_supported: SCOPES,
                response_types_supported: ["code"],
                response_modes_supported: ["query"],
                grant_types_supported: ["authorization_code", "refresh_token"],
                token_endpoint_auth_methods_supported: ["none"],
                code_challenge_methods_supported: ["S256"],
                authorization_response_iss_parameter_supported: true,
            },
        ),
        Err(fault) => http::fault(fault),
    }
}

/// One JSON-RPC response.
#[derive(Serialize)]
struct Reply {
    jsonrpc: &'static str,
    /// `null` when the message had no usable ID.
    id: Value,
    #[serde(flatten)]
    outcome: Outcome,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Result(Value),
    Error { code: i32, message: &'static str },
}

impl Reply {
    fn error(id: Value, code: i32, message: &'static str) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            outcome: Outcome::Error { code, message },
        }
    }

    fn invalid() -> Self {
        Self::error(Value::Null, INVALID_REQUEST, "Invalid request")
    }
}

/// `POST /mcp`. The grant is checked before the body is read.
async fn mcp(
    State(mut state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    request: Request,
) -> Response {
    let headers = request.headers();
    let origin = match origin(headers, &client) {
        Ok(origin) => origin,
        Err(fault) => return http::fault(fault),
    };
    let grant = match oauth::authenticate(&mut state, headers, &resource(&origin)).await {
        Ok(grant) => grant,
        Err(fault) => {
            return refused(fault, &origin, headers.contains_key(header::AUTHORIZATION));
        }
    };
    let version = version(headers);
    let body = read_json_bytes(request, MAX_CONNECT_BYTES);
    let bytes = match time::timeout(REQUEST_TIMEOUT, body).await {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(response)) => return response,
        Err(_) => return http::timed_out(),
    };
    let Ok(message) = serde_json::from_slice::<Value>(&bytes) else {
        let reply = Reply::error(Value::Null, PARSE_ERROR, "Parse error");
        return respond(StatusCode::BAD_REQUEST, &reply);
    };
    drop(bytes);
    // An initialize negotiates the version, whatever its header says.
    if version.is_none() && !initializes(&message) {
        let reply = Reply::error(
            Value::Null,
            INVALID_REQUEST,
            "Unsupported MCP-Protocol-Version",
        );
        return respond(StatusCode::BAD_REQUEST, &reply);
    }
    let messages = match message {
        Value::Array(messages) => messages,
        message => {
            return match answer(&state, &grant, message).await {
                Ok(None) => StatusCode::ACCEPTED.into_response(),
                Ok(Some(reply)) if reply.id.is_null() => respond(StatusCode::BAD_REQUEST, &reply),
                Ok(Some(reply)) => respond(StatusCode::OK, &reply),
                Err(fault) => refused(fault, &origin, true),
            };
        }
    };
    if version != Some(UNVERSIONED)
        || !(1..=MAX_BATCH).contains(&messages.len())
        || messages.iter().any(initializes)
    {
        return respond(StatusCode::BAD_REQUEST, &Reply::invalid());
    }
    let mut replies = Vec::with_capacity(messages.len());
    for message in messages {
        match answer(&state, &grant, message).await {
            Ok(reply) => replies.extend(reply),
            Err(fault) => return refused(fault, &origin, true),
        }
    }
    if replies.is_empty() {
        StatusCode::ACCEPTED.into_response()
    } else {
        respond(StatusCode::OK, &replies)
    }
}

/// `fault` as an HTTP answer; `Unauthorized` tells the app where to sign
/// in, and whether the token it `presented` is the reason (RFC 6750).
fn refused(fault: Fault, origin: &str, presented: bool) -> Response {
    let mut response = http::fault(fault);
    if fault == Fault::Unauthorized {
        let error = if presented {
            "error=\"invalid_token\", "
        } else {
            ""
        };
        let challenge = format!(
            "Bearer {error}resource_metadata=\"{origin}{RESOURCE_METADATA_PATH}{MCP_PATH}\", \
             scope=\"{}\"",
            SCOPES.join(" ")
        );
        if let Ok(challenge) = HeaderValue::from_str(&challenge) {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, challenge);
        }
    }
    response
}

/// The protocol version a request states, [`UNVERSIONED`] without one, or
/// `None` for an unsupported or repeated one.
fn version(headers: &HeaderMap) -> Option<&'static str> {
    let mut values = headers.get_all(VERSION_HEADER).iter();
    match (values.next(), values.next()) {
        (None, _) => Some(UNVERSIONED),
        (Some(stated), None) => VERSIONS.into_iter().find(|version| stated == version),
        _ => None,
    }
}

fn initializes(message: &Value) -> bool {
    message.get("method").and_then(Value::as_str) == Some("initialize")
}

/// Handles one message. `None` for one that gets no reply: a notification,
/// or a response, though the engine never asks an app anything. The only
/// fault is `Unauthorized`, when the grant ended meanwhile.
async fn answer(state: &AppState, grant: &Grant, message: Value) -> Result<Option<Reply>, Fault> {
    let Value::Object(mut message) = message else {
        return Ok(Some(Reply::invalid()));
    };
    if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Ok(Some(Reply::invalid()));
    }
    let method = match message.remove("method") {
        Some(Value::String(method)) => method,
        None if message.contains_key("result") || message.contains_key("error") => return Ok(None),
        _ => return Ok(Some(Reply::invalid())),
    };
    let id = match message.remove("id") {
        None => return Ok(None),
        Some(id) if id.is_string() || id.is_i64() || id.is_u64() => id,
        Some(_) => return Ok(Some(Reply::invalid())),
    };
    let params = match message.remove("params") {
        None => Map::new(),
        Some(Value::Object(params)) => params,
        Some(_) => {
            return Ok(Some(Reply::error(id, INVALID_PARAMS, "Invalid params")));
        }
    };
    let result = match method.as_str() {
        "initialize" => initialize(&params),
        "ping" => Some(json!({})),
        // Everything fits one page, so no cursor was ever handed out.
        "tools/list" => params.get("cursor").is_none_or(Value::is_null).then(|| {
            let mut listed = Map::new();
            listed.insert("tools".to_owned(), Value::Array(tools::list(grant)));
            Value::Object(listed)
        }),
        "tools/call" => call(state, grant, params).await?,
        _ => {
            return Ok(Some(Reply::error(id, METHOD_NOT_FOUND, "Method not found")));
        }
    };
    Ok(Some(match result {
        Some(result) => Reply {
            jsonrpc: "2.0",
            id,
            outcome: Outcome::Result(result),
        },
        None => Reply::error(id, INVALID_PARAMS, "Invalid params"),
    }))
}

/// The requested protocol version when supported, else the newest one;
/// `None` when none is requested.
fn initialize(params: &Map<String, Value>) -> Option<Value> {
    let requested = params.get("protocolVersion")?.as_str()?;
    let version = VERSIONS
        .into_iter()
        .find(|version| *version == requested)
        .unwrap_or(VERSIONS[0]);
    Some(json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": {
            "name": "croffle",
            "title": "Croffle",
            "version": env!("CARGO_PKG_VERSION"),
        },
        "instructions": INSTRUCTIONS,
    }))
}

/// Runs one tool; `None` for malformed parameters.
async fn call(
    state: &AppState,
    grant: &Grant,
    mut params: Map<String, Value>,
) -> Result<Option<Value>, Fault> {
    let Some(Value::String(name)) = params.remove("name") else {
        return Ok(None);
    };
    let arguments = match params.remove("arguments") {
        None | Some(Value::Null) => Value::Object(Map::new()),
        Some(arguments @ Value::Object(_)) => arguments,
        Some(_) => return Ok(None),
    };
    state.auth.active().await?;
    let result = tools::call(state, grant, &name, arguments).await;
    state.auth.active().await?;
    let (text, payload) = match result {
        Ok(payload) => (payload.to_string(), Some(payload)),
        Err(fault) => {
            let text = match fault {
                Fault::Unauthorized => return Err(fault),
                Fault::Invalid => {
                    "invalid: unknown tool or ID, or arguments that are malformed, too long, or \
                     look like they contain a credential"
                }
                Fault::Forbidden => "forbidden: the owner has not allowed this",
                Fault::Limited | Fault::Runaway => "limited: too many requests, try again later",
                // A chat may have acted, so repeating it is not suggested.
                Fault::Conflict if name == tools::ASK => {
                    "conflict: stopped by the owner, or the command fits several nodes; part of \
                     the request may already be done"
                }
                Fault::Unavailable if name == tools::ASK => {
                    "unavailable: no answer; part of the request may already be done or still be \
                     running, so check before asking for it again"
                }
                Fault::Conflict => "conflict: not possible right now, try again later",
                Fault::Unavailable => "unavailable: could not be completed, try again later",
            };
            (text.to_owned(), None)
        }
    };
    let mut result = Map::new();
    result.insert("isError".to_owned(), Value::Bool(payload.is_none()));
    let mut content = Map::new();
    content.insert("type".to_owned(), "text".into());
    content.insert("text".to_owned(), Value::String(text));
    result.insert("content".to_owned(), Value::Array(vec![content.into()]));
    if let Some(payload) = payload {
        result.insert("structuredContent".to_owned(), payload);
    }
    Ok(Some(Value::Object(result)))
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use axum::http::{Method, Uri};

    use super::*;
    use crate::ingress::{FORWARDED_FOR_HEADER, IngressPolicy, PROXY_KEY, PROXY_KEY_HEADER};

    /// [`origin`] of a request to `host` from `client`, through the trusted
    /// proxy when `scheme` is given.
    fn origin_of(
        client: [u8; 4],
        scheme: Option<&'static str>,
        host: &'static str,
        browser: Option<&'static str>,
    ) -> Result<String, Fault> {
        let key = "ab".repeat(32);
        let policy = IngressPolicy::from_lookup(|name| {
            (name == PROXY_KEY && scheme.is_some()).then(|| key.clone().into())
        })
        .expect("valid policy");
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static(host));
        if let Some(browser) = browser {
            headers.insert(header::ORIGIN, HeaderValue::from_static(browser));
        }
        let client = IpAddr::from(client);
        let address = client.to_string();
        let mut peer = client;
        if let Some(scheme) = scheme {
            peer = IpAddr::from([172, 18, 0, 2]);
            for (name, value) in [
                (PROXY_KEY_HEADER, key.as_str()),
                (FORWARDED_FOR_HEADER, address.as_str()),
                (HeaderName::from_static("x-forwarded-proto"), scheme),
            ] {
                headers.insert(name, HeaderValue::from_str(value).expect("valid value"));
            }
        }
        let client = policy
            .admit(
                peer,
                &Method::POST,
                &Uri::from_static(MCP_PATH),
                &mut headers,
            )
            .expect("admitted");
        origin(&headers, &client)
    }

    #[test]
    fn origins_need_https_or_loopback_on_both_ends() {
        let lan = [192, 168, 1, 7];
        let local = [127, 0, 0, 1];
        let https = Some("https");
        for (client, scheme, host, expected) in [
            (
                lan,
                https,
                "Engine.Example.com:443",
                "https://engine.example.com",
            ),
            (lan, https, "localhost:8443", "https://localhost:8443"),
            (local, None, "localhost:3000", "http://localhost:3000"),
            (local, None, "[::1]:3000", "http://[::1]:3000"),
        ] {
            assert_eq!(
                origin_of(client, scheme, host, None).as_deref(),
                Ok(expected),
                "{host}"
            );
        }
        for (client, scheme, host) in [
            (lan, None, "localhost:3000"),
            (lan, Some("http"), "localhost:8080"),
            (local, None, "engine.example.com"),
            (lan, Some("http"), "engine.example.com"),
            (lan, https, "engine.example.com/mcp"),
        ] {
            assert_eq!(
                origin_of(client, scheme, host, None),
                Err(Fault::Forbidden),
                "{host}"
            );
        }
        let host = "engine.example.com";
        assert!(origin_of(lan, https, host, Some("https://engine.example.com")).is_ok());
        for browser in ["https://evil.example.com", "null"] {
            assert_eq!(
                origin_of(lan, https, host, Some(browser)),
                Err(Fault::Forbidden),
                "{browser}"
            );
        }
    }
}
